//! Отримання. Файли збираються в «.khort-…» поруч і лише цілими переходять на своє місце.
use crate::{guard::FEATS, identity::*, names, wire::*, CHUNK};
use rustls::{ServerConnection, StreamOwned};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub enum Choice {
    Reject(String),
    /// mark: позначити файли як отримані з мережі, щоб Windows перевіряла програми перед запуском.
    /// skip: номери файлів, від яких людина відмовилась.
    Accept { dest: PathBuf, dup: names::Dup, mark: bool, skip: HashSet<u32> },
}
pub struct Offered {
    pub from: DeviceId,
    /// Назву пристрій вигадує сам. Довіряти можна лише `from`.
    pub name: String,
    pub addr: SocketAddr,
    pub code: String,
    pub files: Vec<Entry>,
    pub text: Option<String>,
    /// Текст прийшов як спільний буфер обміну.
    pub clip: bool,
    pub bytes: u64,
    /// Через LocalSend: справжність відправника перевірити неможливо.
    pub localsend: bool,
    /// Чи відправник ще чекає на відповідь.
    pub alive: Box<dyn Fn() -> bool + Send + Sync>,
}
/// Хто постукав: знайомий чи той, хто щойно прочитав наш код.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Caller { Friend(DeviceId), Guest }
pub trait Handler: Send + Sync + 'static {
    /// Показує запит людині або сам приймає від довіреного.
    fn decide(&self, o: &Offered) -> Choice;
    fn trusted(&self, _id: DeviceId) -> bool { false }
    /// key однаковий для всіх подій однієї передачі.
    fn progress(&self, _key: [u8; 32], _done: u64) {}
    fn started(&self, _key: [u8; 32], _o: &Offered) {}
    fn finished(&self, _key: [u8; 32], _paths: &[PathBuf]) {}
    fn failed(&self, _key: [u8; 32], _why: &str) {}
    /// Під'єднатись до точки доступу відправника. Повертає свої адреси в ній.
    fn join(&self, _ssid: &str, _pass: &str) -> Vec<std::net::IpAddr> { vec![] }
    fn leave(&self) {}
    /// Чи розмовляти з цим пристроєм узагалі (видимість).
    fn allowed(&self, _id: DeviceId, _a: &SocketAddr) -> bool { true }
    /// Не казати незнайомцю свою назву.
    fn hidden(&self, _id: DeviceId) -> bool { false }
    /// Новий пристрій хоче познайомитись. Блокує, доки людина не звірить код.
    fn pair(&self, _id: DeviceId, _name: &str, _code: &str, _a: &SocketAddr, _alive: &dyn Fn() -> bool) -> bool { false }
    /// Ми підтвердили; both: чи підтвердив інший.
    /// key: спільний ключ пари, feats: що вміє інший.
    fn paired(&self, _id: DeviceId, _name: &str, _both: bool, _key: [u8; 32], _feats: u32) {}
    /// Нам показали разове слово з нашого коду. true: довіряємо.
    fn touched(&self, _id: DeviceId, _name: &str, _word: &str, _key: [u8; 32], _feats: u32) -> bool { false }
    fn card(&self, _id: DeviceId, _c: &Card, _fresh: [u8; 32]) -> Card { Card::default() }
    /// Захищений режим: без стукоту знайомого не відповідаємо взагалі.
    fn locked(&self) -> bool { false }
    fn knocked(&self, _f: &[u8; crate::guard::LEN]) -> Option<Caller> { None }
    /// Повідомлення в чат від довіреного. false: чат вимкнено.
    fn said(&self, _id: DeviceId, _msg: [u8; 16], _text: &str) -> bool { false }
    /// Відповідь, виправлення або видалення. false: чат вимкнено.
    fn word(&self, _id: DeviceId, _msg: [u8; 16], _act: Act, _text: &str) -> bool { false }
    /// Чи дозволено цьому ПК говорити з програмою. Питаємо перед кожним пакетом.
    fn app_ok(&self, _id: DeviceId, _app: &str) -> bool { false }
    /// Під'єднати канал до самої програми. None: вона зараз не працює.
    fn app(&self, _id: DeviceId, _app: &str) -> Option<AppCall> { None }
}
/// Прохання й відповідь програми.
pub type AppCall = Box<dyn FnMut(&[u8]) -> io::Result<Vec<u8>> + Send>;

struct Job {
    key: [u8; 32], dest: PathBuf, dup: names::Dup, mark: bool, from: DeviceId, files: Vec<Entry>, rel: Vec<PathBuf>, stage: PathBuf, skip: HashSet<u32>,
    have: Mutex<(HashSet<(u32, u32)>, File)>,
    done: AtomicU64, live: AtomicUsize, socks: Mutex<Vec<TcpStream>>, cancelled: AtomicBool, /// Людина на цьому боці натиснула «Пауза».
    paused: AtomicBool, /// Номер останнього з'єднання, яке тримаємо на паузі: старіші закриваються.
    held: AtomicU64,
    error: Mutex<Option<String>>,
}
type Tls = StreamOwned<ServerConnection, TcpStream>;
struct Inner {
    me: Arc<Identity>, name: Mutex<String>, port: u16, h: Arc<dyn Handler>,
    jobs: Mutex<HashMap<[u8; 32], Arc<Job>>>,
    tokens: Mutex<HashMap<[u8; 32], Arc<Job>>>,
    conns: AtomicUsize, stop: AtomicBool,
}
pub struct Receiver { inner: Arc<Inner>, pub addr: SocketAddr }

fn six(port: u16) -> io::Result<TcpListener> {
    let s = socket2::Socket::new(socket2::Domain::IPV6, socket2::Type::STREAM, None)?;
    s.set_only_v6(true)?;
    // Як і звичайний слухач: на Unix порт після перезапуску вільний одразу, у Windows чужа програма його не перехопить.
    #[cfg(unix)]
    s.set_reuse_address(true)?;
    s.bind(&SocketAddr::from((std::net::Ipv6Addr::UNSPECIFIED, port)).into())?;
    s.listen(128)?;
    Ok(s.into())
}
impl Receiver {
    pub fn start(me: Arc<Identity>, bind: SocketAddr, name: &str, h: Arc<dyn Handler>) -> io::Result<Self> {
        let l = TcpListener::bind(bind)?;
        let addr = l.local_addr()?;
        // Окремо IPv6 на тому самому порту. Немає його в системі: обійдемось.
        let six = bind.ip().is_unspecified().then(|| six(addr.port()).ok()).flatten();
        let i = Arc::new(Inner { me, name: Mutex::new(name.into()), port: addr.port(), h, jobs: Default::default(), tokens: Default::default(), conns: AtomicUsize::new(0), stop: AtomicBool::new(false) });
        let inner = i.clone();
        for l in std::iter::once(l).chain(six) { let i = i.clone(); std::thread::spawn(move || for s in l.incoming() {
            if i.stop.load(SeqCst) { break; }
            let Ok(s) = s else { std::thread::sleep(Duration::from_millis(50)); continue };
            if i.conns.fetch_add(1, SeqCst) >= 128 { i.conns.fetch_sub(1, SeqCst); continue; }
            let i = i.clone();
            std::thread::spawn(move || {
                let _g = Count(&i.conns);
                let _ = connection(&i, s);
            });
        }); }
        Ok(Self { inner, addr })
    }
    /// «Скасувати» на боці отримувача.
    pub fn cancel(&self, key: [u8; 32]) {
        if let Some(j) = self.inner.jobs.lock().unwrap().get(&key) {
            j.cancelled.store(true, SeqCst);
            j.hang_up();
            j.clone().discard();
        }
    }
    /// «Пауза» й «Продовжити» на боці отримувача. Працює і зі старим відправником: він просто чекає на відповідь.
    /// false: такої передачі вже немає.
    pub fn pause(&self, key: [u8; 32], on: bool) -> bool {
        let g = self.inner.jobs.lock().unwrap();
        let Some(j) = g.get(&key) else { return false };
        if j.paused.swap(on, SeqCst) != on && on { j.hang_up(); }
        true
    }
    pub fn rename(&self, name: &str) { *self.inner.name.lock().unwrap() = name.into(); }
}
impl Drop for Receiver {
    fn drop(&mut self) {
        self.inner.stop.store(true, SeqCst);
        let mut a = self.addr;
        if a.ip().is_unspecified() { a.set_ip([127, 0, 0, 1].into()); }
        let _ = TcpStream::connect_timeout(&a, Duration::from_millis(300));
        if self.addr.ip().is_unspecified() { let _ = TcpStream::connect_timeout(&(std::net::Ipv6Addr::LOCALHOST, self.addr.port()).into(), Duration::from_millis(300)); }
    }
}
struct Count<'a>(&'a AtomicUsize);
impl Drop for Count<'_> { fn drop(&mut self) { self.0.fetch_sub(1, SeqCst); } }
impl Job {
    /// Прибрати недокачане, щойно потоки відпустять файли.
    fn discard(self: Arc<Self>) { std::thread::spawn(move || { quiet(&self); let _ = fs::remove_dir_all(&self.stage); }); }
    fn hang_up(&self) { for s in self.socks.lock().unwrap().drain(..) { let _ = s.shutdown(Shutdown::Both); } }
}

fn fresh(t: &Tls) -> io::Result<[u8; 32]> { t.conn.export_keying_material([0; 32], b"khort 2 pair key", None).map_err(io::Error::other) }
fn connection(i: &Inner, mut s: TcpStream) -> io::Result<()> {
    tune(&s)?;
    // Хто підключився й мовчить, довго не тримає місце.
    s.set_read_timeout(Some(Duration::from_secs(10)))?;
    let addr = s.peer_addr()?;
    let mut b = [0];
    if s.peek(&mut b)? == 0 { return Ok(()); }
    let who = if b[0] == crate::guard::TLS { None } else {
        let mut f = [0; crate::guard::LEN];
        s.read_exact(&mut f)?;
        i.h.knocked(&f)
    };
    // Сторонньому не кажемо нічого: ні сертифіката, ні помилки.
    if who.is_none() && i.h.locked() { return Ok(()); }
    let mut c = ServerConnection::new(i.me.server.clone()).map_err(io::Error::other)?;
    while c.is_handshaking() { c.complete_io(&mut s)?; }
    let from = DeviceId::of(c.peer_certificates().and_then(|c| c.first()).ok_or(io::ErrorKind::InvalidData)?);
    if matches!(who, Some(Caller::Friend(f)) if f != from) { return Err(io::ErrorKind::PermissionDenied.into()); }
    let guest = who == Some(Caller::Guest);
    let mut t = StreamOwned::new(c, s);
    if !guest && !i.h.allowed(from, &addr) { return Err(io::ErrorKind::PermissionDenied.into()); }
    let first = get_small(&mut t)?;
    // Код з екрана дає лише познайомитись.
    if guest && !matches!(first, First::Touch { .. }) { return Err(io::ErrorKind::PermissionDenied.into()); }
    match first {
        First::Card(c) => {
            if !i.h.trusted(from) { return Err(io::ErrorKind::PermissionDenied.into()); }
            let k = fresh(&t)?;
            put(&mut t, &i.h.card(from, &c, k))
        }
        First::Pair { version, name, commit, feats } => {
            let nonce = random();
            put(&mut t, &HelloBack { version: VERSION, name: i.name.lock().unwrap().clone(), nonce, feats: FEATS })?;
            if version != VERSION { return Ok(()); }
            let r: [u8; 32] = get_small(&mut t)?;
            if *blake3::hash(&r).as_bytes() != commit { return Err(io::ErrorKind::InvalidData.into()); }
            let name = names::plain(&name, 60);
            let sock = t.sock.try_clone()?;
            // Дані в сокеті теж означають, що та сторона на місці: вона вже відповіла.
            let alive = move || { let _ = sock.set_read_timeout(Some(Duration::from_millis(20))); !matches!(sock.peek(&mut [0]), Ok(0)) };
            let ok = i.h.pair(from, &name, &pair_code(&from, &i.me.id, &r, &nonce), &addr, &alive);
            t.sock.set_read_timeout(Some(Duration::from_secs(180)))?;
            put(&mut t, &ok)?;
            let k = fresh(&t)?;
            if ok { i.h.paired(from, &name, get_small::<bool>(&mut t).unwrap_or(false), k, feats); }
            Ok(())
        }
        First::Name => put(&mut t, &(!i.h.hidden(from)).then(|| i.name.lock().unwrap().clone())),
        First::Say { id } => {
            if !i.h.trusted(from) { return Err(io::ErrorKind::PermissionDenied.into()); }
            let text: String = get_max(&mut t, MAX_TEXT)?;
            put(&mut t, &i.h.said(from, id, &text))
        }
        First::Word { id, act } => {
            if !i.h.trusted(from) { return Err(io::ErrorKind::PermissionDenied.into()); }
            let text: String = get_max(&mut t, MAX_TEXT)?;
            put(&mut t, &i.h.word(from, id, act, &text))
        }
        First::App { app } => {
            // Bluetooth для папок надто повільний, а незнайомим і недозволеним кажемо лише «ні».
            let ok = |i: &Inner| i.h.trusted(from) && i.h.app_ok(from, &app);
            if !ok(i) || crate::discovery::is_bluetooth(&addr) { return put(&mut t, &1u8); }
            let Some(mut f) = i.h.app(from, &app) else { return put(&mut t, &2u8) };
            put(&mut t, &0u8)?;
            // Мовчазний канал відпускаємо: той бік відкриє новий, коли треба.
            t.sock.set_read_timeout(Some(Duration::from_secs(120)))?;
            loop { let b = crate::wire::get_raw(&mut t)?; if !ok(i) || i.stop.load(SeqCst) { return Err(io::ErrorKind::PermissionDenied.into()); } let a = f(&b)?; if !ok(i) { return Err(io::ErrorKind::PermissionDenied.into()); } crate::wire::put_raw(&mut t, &a)?; }
        }
        First::Back { port } => {
            if !i.h.trusted(from) || port < 1024 { return Err(io::ErrorKind::PermissionDenied.into()); }
            let mut to = addr;
            to.set_port(port);
            put(&mut t, &TcpStream::connect_timeout(&to, Duration::from_secs(4)).is_ok())
        }
        First::Touch { version, name, word, feats } => {
            let k = fresh(&t)?;
            let ok = version == VERSION && i.h.touched(from, &names::plain(&name, 60), &word, k, feats);
            put(&mut t, &ok.then(|| i.name.lock().unwrap().clone()))
        }
        First::Speed => {
            if !i.h.trusted(from) { return Err(io::ErrorKind::PermissionDenied.into()); }
            put(&mut t, &0u8)?;
            let mut b = vec![0; 1 << 20];
            let end = Instant::now() + Duration::from_secs(8);
            while Instant::now() < end && t.read(&mut b)? > 0 {}
            Ok(())
        }
        First::Hello { version, name, commit } => control(i, t, from, addr, version, name, commit),
        First::Stream { token } => {
            let j = i.tokens.lock().unwrap().get(&token).cloned().filter(|j| j.from == from).ok_or(io::ErrorKind::PermissionDenied)?;
            j.live.fetch_add(1, SeqCst);
            let _g = Count(&j.live);
            j.socks.lock().unwrap().push(t.sock.try_clone()?);
            // Токен могли відкликати, поки ми додавались до списку.
            if !i.tokens.lock().unwrap().contains_key(&token) { return Err(io::ErrorKind::PermissionDenied.into()); }
            t.sock.set_read_timeout(Some(Duration::from_secs(120)))?;
            let r = data(i, &mut t, &j);
            if let Err(e) = &r {
                if !matches!(e.kind(), io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted | io::ErrorKind::BrokenPipe | io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) {
                    j.error.lock().unwrap().get_or_insert(e.to_string());
                }
            }
            r
        }
    }
}

fn control(i: &Inner, mut t: Tls, from: DeviceId, addr: SocketAddr, version: u32, name: String, commit: [u8; 32]) -> io::Result<()> {
    let nonce = random();
    let my = if i.h.hidden(from) { "khort".into() } else { i.name.lock().unwrap().clone() };
    put(&mut t, &HelloBack { version: VERSION, name: my, nonce, feats: FEATS })?;
    if version != VERSION { return Ok(()); }
    let known = i.h.trusted(from);
    let o: Offer = get_max(&mut t, if known { MAX_MSG } else { MAX_STRANGER })?;
    if *blake3::hash(&o.reveal).as_bytes() != commit { return Err(io::ErrorKind::InvalidData.into()); }
    let mut rel = vec![];
    let mut seen = HashSet::new();
    let mut total = 0u64;
    for f in &o.files {
        let p = names::safe(&f.path).ok_or(io::ErrorKind::InvalidData)?;
        if !seen.insert(p.to_string_lossy().to_lowercase()) { return reject(&mut t, "однакові імена файлів"); }
        chunks(f.size).ok_or(io::ErrorKind::InvalidData)?;
        total = total.checked_add(f.size).ok_or(io::ErrorKind::InvalidData)?;
        rel.push(p);
    }
    let o_hold = o.hold;
    let key = *blake3::Hasher::new().update(&from.0).update(&serde_json::to_vec(&(&o.files, &o.text))?).finalize().as_bytes();
    let old = if o.text.is_none() { i.jobs.lock().unwrap().get(&key).cloned() } else { None };
    if old.as_ref().is_some_and(|j| j.cancelled.load(SeqCst)) {
        i.jobs.lock().unwrap().remove(&key);
        return reject(&mut t, "скасовано");
    }
    let j = match old {
        // Та сама передача після обриву: вже дозволена, вдруге не питаємо.
        Some(j) => {
            // Людина могла вже бачити «не завершено»: показуємо знову.
            let bytes = total - j.skip.iter().map(|f| j.files[*f as usize].size).sum::<u64>();
            i.h.started(key, &Offered { from, name: crate::names::plain(&name, 60), addr, code: String::new(), files: o.files, text: None, clip: false, bytes, localsend: false, alive: Box::new(|| true) });
            j
        }
        None => {
            let name = crate::names::plain(&name, 60);
            let sock = t.sock.try_clone()?;
            let alive = Box::new(move || {
                let _ = sock.set_read_timeout(Some(Duration::from_millis(20)));
                matches!(sock.peek(&mut [0]), Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut))
            });
            let mut of = Offered { from, name, addr, code: pair_code(&from, &i.me.id, &o.reveal, &nonce), files: o.files, text: o.text, clip: o.clip, bytes: total, localsend: false, alive };
            let (dest, dup, mark, skip) = match i.h.decide(&of) {
                Choice::Reject(why) => return reject(&mut t, &why),
                Choice::Accept { dest, dup, mark, skip } => (dest, dup, mark, skip),
            };
            if of.text.is_some() {
                put(&mut t, &Answer::Yes { token: [0; 32], done: vec![] })?;
                t.sock.set_read_timeout(Some(Duration::from_secs(30)))?;
                let _: Go = get(&mut t)?;
                i.h.finished(key, &[]);
                return put(&mut t, &Finished { error: None });
            }
            of.bytes -= skip.iter().filter_map(|f| of.files.get(*f as usize)).map(|f| f.size).sum::<u64>();
            let mut g = i.jobs.lock().unwrap();
            // Та сама передача вже йде з іншого з'єднання.
            if let Some(j) = g.get(&key) { j.clone() } else {
                match open_job(from, of.files.clone(), rel, &key, dest, dup, mark, skip) {
                    Ok(j) => {
                        let j = Arc::new(j);
                        g.insert(key, j.clone());
                        drop(g);
                        i.h.started(key, &of);
                        j
                    }
                    Err(e) => { drop(g); return reject(&mut t, &e.to_string()); }
                }
            }
        }
    };
    if j.paused.load(SeqCst) && !hold(i, &mut t, &j, key, o_hold)? { return Ok(()); }
    i.tokens.lock().unwrap().retain(|_, x| !Arc::ptr_eq(x, &j));
    j.hang_up();
    j.error.lock().unwrap().take();
    if !quiet(&j) { return reject(&mut t, "попереднє з'єднання ще не закрилось"); }
    let token = random();
    i.tokens.lock().unwrap().insert(token, j.clone());
    j.socks.lock().unwrap().push(t.sock.try_clone()?);
    t.sock.set_read_timeout(None)?;
    let mut done = ranges(&j.have.lock().unwrap().0);
    // Непотрібні файли відправник вважає вже отриманими й не шле.
    done.extend(j.skip.iter().filter_map(|f| Some((*f, 0, chunks(j.files.get(*f as usize)?.size)?))));
    i.h.progress(key, j.done.load(SeqCst));
    let (mut joined, mut end) = (false, "");
    let wait = || -> io::Result<()> {
        put(&mut t, &Answer::Yes { token, done })?;
        loop {
            match get_small(&mut t)? {
                Go::Finish => return Ok(()),
                Go::Pause => { end = "пауза"; return Err(io::ErrorKind::ConnectionAborted.into()); }
                Go::Cancel => { end = "відправник скасував"; return Err(io::ErrorKind::ConnectionAborted.into()); }
                Go::Join { ssid, pass } if !joined => {
                    joined = true;
                    put(&mut t, &Joined { addrs: i.h.join(&ssid, &pass), port: i.port })?;
                }
                Go::Join { .. } => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    };
    let r = wait();
    if joined { i.h.leave(); }
    i.tokens.lock().unwrap().remove(&token);
    if let Err(e) = r {
        // Коли передачу вже підхопило нове з'єднання, старе мовчить.
        if !i.tokens.lock().unwrap().values().any(|x| Arc::ptr_eq(x, &j)) {
            if end == "відправник скасував" { i.jobs.lock().unwrap().remove(&key); j.hang_up(); j.clone().discard(); }
            let why = if j.cancelled.load(SeqCst) { "скасовано".into() } else if j.paused.load(SeqCst) && end.is_empty() { "пауза".into() } else if !end.is_empty() { end.into() } else { j.error.lock().unwrap().clone().unwrap_or_else(|| "зв'язок обірвався".into()) };
            i.h.failed(key, &why);
        }
        return Err(e);
    }
    // Відправник сказав «усе»: перевіряємо самі, що справді є кожен шматок.
    let need: u64 = j.files.iter().enumerate().filter(|f| !j.skip.contains(&(f.0 as u32))).map(|f| chunks(f.1.size).unwrap() as u64).sum();
    let res = if !quiet(&j) { Err(io::Error::other("потоки не завершились")) }
        else if j.have.lock().unwrap().0.len() as u64 != need { Err(io::Error::other("не всі частини дійшли")) }
        else { place(&j) };
    let error = match res {
        Ok(p) => { i.jobs.lock().unwrap().remove(&key); i.h.finished(key, &p); None }
        Err(e) => { i.h.failed(key, &e.to_string()); Some(e.to_string()) }
    };
    put(&mut t, &Finished { error })
}
/// Тримає відправника на паузі. true: продовжуємо, false: він пішов або все скасовано.
fn hold(i: &Inner, t: &mut Tls, j: &Arc<Job>, key: [u8; 32], tell: bool) -> io::Result<bool> {
    // Стара версія слова «пауза» від отримувача не знає: вона мовчки чекає на відповідь.
    if tell { put(t, &Answer::Hold)?; }
    let no = j.held.fetch_add(1, SeqCst) + 1;
    let mut buf = [0];
    let r = loop {
        if j.cancelled.load(SeqCst) { i.jobs.lock().unwrap().remove(&key); let _ = reject(t, "скасовано"); break Ok(false); }
        if !j.paused.load(SeqCst) { break Ok(true); }
        if i.stop.load(SeqCst) || j.held.load(SeqCst) != no { break Ok(false); }
        t.sock.set_read_timeout(Some(Duration::from_millis(200)))?;
        match t.sock.peek(&mut buf) {
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {}
            Ok(n) if n > 0 => {
                t.sock.set_read_timeout(Some(Duration::from_secs(5)))?;
                if let Ok(Go::Cancel) = get_small(t) { i.jobs.lock().unwrap().remove(&key); j.clone().discard(); i.h.failed(key, "відправник скасував"); }
                break Ok(false);
            }
            _ => break Ok(false),
        }
    };
    t.sock.set_read_timeout(Some(Duration::from_secs(30)))?;
    r
}
fn reject(t: &mut Tls, why: &str) -> io::Result<()> {
    put(t, &Answer::No(why.into()))?;
    t.conn.send_close_notify();
    t.flush()
}
fn quiet(j: &Job) -> bool {
    let end = Instant::now() + Duration::from_secs(10);
    while j.live.load(SeqCst) > 0 { if Instant::now() > end { return false; } std::thread::sleep(Duration::from_millis(5)); }
    true
}

/// Тимчасові теки кинутих передач, які ніхто не чіпав тиждень.
pub fn sweep(dest: &Path) { sweep_in(dest, true) }
fn sweep_in(dest: &Path, deep: bool) {
    let Ok(d) = fs::read_dir(dest) else { return };
    for e in d.flatten() {
        // Окремі теки пристроїв.
        if deep && !e.file_name().to_string_lossy().starts_with('.') && e.file_type().is_ok_and(|t| t.is_dir()) { sweep_in(&e.path(), false); }
        let old = e.path().join("journal").metadata().or_else(|_| e.metadata()).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(7 * 86400)));
        if old && e.file_name().to_string_lossy().starts_with(".khort-") && e.file_type().is_ok_and(|t| t.is_dir()) { let _ = fs::remove_dir_all(e.path()); }
    }
}
#[allow(clippy::too_many_arguments)]
fn open_job(from: DeviceId, files: Vec<Entry>, rel: Vec<PathBuf>, key: &[u8; 32], dest: PathBuf, dup: names::Dup, mark: bool, skip: HashSet<u32>) -> io::Result<Job> {
    fs::create_dir_all(&dest)?;
    let hex = blake3::Hash::from_bytes(*key).to_hex();
    let stage = dest.join(format!(".khort-{}", &hex[..24]));
    let data = stage.join("data");
    fs::create_dir_all(&data)?;
    // Журнал отриманих шматків: по 8 байтів. Завдяки йому докачування переживає й перезапуск програми.
    let mut log = OpenOptions::new().read(true).append(true).create(true).open(stage.join("journal"))?;
    let mut b = vec![];
    log.read_to_end(&mut b)?;
    if b.len() % 8 != 0 { log.set_len(b.len() as u64 / 8 * 8)?; }
    let mut have = HashSet::new();
    for r in b.chunks_exact(8) {
        let (f, c) = (u32::from_le_bytes(r[..4].try_into().unwrap()), u32::from_le_bytes(r[4..].try_into().unwrap()));
        let Some(e) = files.get(f as usize) else { continue };
        let end = (c as u64 + 1).saturating_mul(CHUNK).min(e.size);
        if c < chunks(e.size).unwrap() && fs::metadata(data.join(&rel[f as usize])).is_ok_and(|m| m.len() >= end) { have.insert((f, c)); }
    }
    let left: u64 = files.iter().enumerate().filter(|f| !skip.contains(&(f.0 as u32))).map(|f| f.1.size).sum::<u64>().saturating_sub(have.len() as u64 * CHUNK);
    if fs4::available_space(&dest).is_ok_and(|a| a < left.saturating_add(64 << 20)) { let _ = have.is_empty().then(|| fs::remove_dir_all(&stage)); return Err(io::Error::other("в отримувача мало місця на диску")); }
    for (n, (f, r)) in files.iter().zip(&rel).enumerate() {
        if skip.contains(&(n as u32)) { continue; }
        let p = data.join(r);
        if f.dir { fs::create_dir_all(p)?; } else {
            fs::create_dir_all(p.parent().unwrap())?;
            if f.size == 0 { File::create(p)?; }
        }
    }
    let done = have.iter().filter(|h| !skip.contains(&h.0)).map(|&(f, c)| CHUNK.min(files[f as usize].size - c as u64 * CHUNK)).sum();
    // Уривки файлів, від яких тепер відмовились, не рахуємо.
    have.retain(|h| !skip.contains(&h.0));
    Ok(Job { key: *key, dest, dup, mark, from, files, rel, stage, skip, have: Mutex::new((have, log)), done: AtomicU64::new(done), live: AtomicUsize::new(0), socks: Default::default(), cancelled: AtomicBool::new(false), paused: AtomicBool::new(false), held: AtomicU64::new(0), error: Mutex::new(None) })
}
fn ranges(h: &HashSet<(u32, u32)>) -> Vec<(u32, u32, u32)> {
    let mut v: Vec<_> = h.iter().copied().collect();
    v.sort_unstable();
    let mut o: Vec<(u32, u32, u32)> = vec![];
    for (f, c) in v {
        match o.last_mut() { Some(l) if l.0 == f && l.2 == c => l.2 += 1, _ => o.push((f, c, c + 1)) }
    }
    o
}

fn data(i: &Inner, t: &mut Tls, j: &Job) -> io::Result<()> {
    let mut buf = vec![0; CHUNK as usize];
    let mut open: Option<(u32, File)> = None;
    loop {
        let h = Head::read(t)?;
        if h.file == END { break; }
        let f = j.files.get(h.file as usize).filter(|f| !f.dir && !j.skip.contains(&h.file)).ok_or(io::ErrorKind::InvalidData)?;
        if h.chunk >= chunks(f.size).unwrap() { return Err(io::ErrorKind::InvalidData.into()); }
        let at = h.chunk as u64 * CHUNK;
        if h.len as u64 != CHUNK.min(f.size - at) { return Err(io::ErrorKind::InvalidData.into()); }
        let b = &mut buf[..h.len as usize];
        t.read_exact(b)?;
        if *blake3::hash(b).as_bytes() != h.hash { return Err(io::Error::other("пошкоджені дані")); }
        if j.cancelled.load(SeqCst) { return Err(io::ErrorKind::ConnectionAborted.into()); }
        if open.as_ref().is_none_or(|o| o.0 != h.file) {
            open = Some((h.file, OpenOptions::new().write(true).create(true).truncate(false).open(j.stage.join("data").join(&j.rel[h.file as usize])).map_err(disk)?));
        }
        let w = &mut open.as_mut().unwrap().1;
        w.seek(SeekFrom::Start(at)).map_err(disk)?;
        w.write_all(b).map_err(disk)?;
        let mut g = j.have.lock().unwrap();
        if g.0.insert((h.file, h.chunk)) {
            let mut r = [0; 8];
            r[..4].copy_from_slice(&h.file.to_le_bytes());
            r[4..].copy_from_slice(&h.chunk.to_le_bytes());
            g.1.write_all(&r).map_err(disk)?;
            drop(g);
            let d = j.done.fetch_add(h.len as u64, SeqCst) + h.len as u64;
            i.h.progress(j.key, d);
        }
    }
    drop(open);
    t.write_all(&[1])?;
    t.flush()
}

pub const FULL: &str = "мало місця на диску, продовжу, щойно звільните";
pub const NO_DISK: &str = "диск недоступний, продовжу, щойно повернете";
fn disk(e: io::Error) -> io::Error {
    // 112 і 39 на Windows, 28 на Linux: місце скінчилось.
    io::Error::other(if e.kind() == io::ErrorKind::StorageFull || matches!(e.raw_os_error(), Some(112 | 39 | 28)) { FULL } else { NO_DISK })
}
/// Переносить готове в теку отримання.
fn place(j: &Job) -> io::Result<Vec<PathBuf>> {
    let data = j.stage.join("data");
    for (n, (f, r)) in j.files.iter().zip(&j.rel).enumerate() {
        if f.dir || j.skip.contains(&(n as u32)) { continue; }
        let h = OpenOptions::new().write(true).open(data.join(r))?;
        if h.metadata()?.len() != f.size { return Err(io::Error::other("розмір файлу не збігся")); }
        if j.mark { mark(&data.join(r)); }
        if f.mtime > 0 { let _ = h.set_modified(std::time::UNIX_EPOCH + Duration::from_nanos(f.mtime)); }
    }
    let out = settle(&data, &j.dest, j.dup)?;
    let _ = fs::remove_dir_all(&j.stage);
    Ok(out)
}
pub(crate) fn settle(data: &Path, dest: &Path, dup: names::Dup) -> io::Result<Vec<PathBuf>> {
    // Дві передачі водночас не мають вибрати одне вільне ім'я.
    static ONE: Mutex<()> = Mutex::new(());
    let _g = ONE.lock().unwrap();
    let mut out = vec![];
    for e in fs::read_dir(data)? {
        let e = e?;
        out.extend(names::place(&e.path(), dest, &e.file_name().to_string_lossy(), dup)?);
    }
    out.sort();
    Ok(out)
}
/// Позначка «з мережі»: Windows SmartScreen перевірить програму перед запуском.
pub(crate) fn mark(p: &Path) {
    #[cfg(windows)]
    { let mut s = p.as_os_str().to_owned(); s.push(":Zone.Identifier"); let _ = fs::write(s, "[ZoneTransfer]\r\nZoneId=3\r\n"); }
    let _ = p;
}
