//! Надсилання: одне керівне з'єднання й кілька паралельних потоків даних.
use crate::{guard::FEATS, identity::*, wire::*, CHUNK};
use rustls::{ClientConnection, StreamOwned};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub enum Payload { Files(Vec<PathBuf>), Text(String), Clip(String) }

/// Точка доступу, створена на час передачі. Зникає разом із цим об'єктом.
pub struct Ap { pub ssid: String, pub pass: String, pub keep: Box<dyn Send> }

#[derive(Default)]
pub struct Progress { pub total: AtomicU64, pub done: AtomicU64, pub cancel: AtomicBool, pub waiting: AtomicBool, pub via: Mutex<Option<SocketAddr>>,
    pub pause: AtomicBool,
    /// Паузу зробив отримувач: продовжити може лише він.
    pub held: AtomicBool,
    /// Програма закривається: отримувачу не кажемо «скасовано», щоб потім продовжити.
    pub quit: AtomicBool,
    /// Скільки отримувач мав ще до цього з'єднання. Це не швидкість.
    pub have: AtomicU64,
    /// Чому чекаємо, якщо причина не просто обрив.
    pub why: Mutex<String> }

/// Обмеження швидкості, спільне для всіх передач. 0: без обмеження.
#[derive(Default)]
pub struct Limiter { pub per_sec: AtomicU64, next: Mutex<Option<Instant>> }
impl Limiter {
    pub(crate) fn wait(&self, n: u64, stop: &AtomicBool) {
        let l = self.per_sec.load(Relaxed);
        if l == 0 { return; }
        let until = {
            let mut g = self.next.lock().unwrap();
            let at = g.unwrap_or_else(Instant::now).max(Instant::now());
            *g = Some(at + Duration::from_secs_f64(n as f64 / l as f64));
            at
        };
        while Instant::now() < until && !stop.load(Relaxed) { std::thread::sleep((until - Instant::now()).min(Duration::from_millis(100))); }
    }
}

pub struct SendOpts<'a> {
    pub my_name: &'a str,
    /// Кого чекаємо (з пошуку або списку довірених). Інший пристрій на цій адресі нічого не отримає.
    pub expect: Option<DeviceId>,
    pub streams: usize,
    /// Скільки разів поспіль пробувати знову, якщо зв'язок рветься без жодного поступу.
    pub retries: u32,
    /// Викликається один раз із назвою отримувача, його id та кодом для звіряння.
    pub limit: &'a Limiter,
    /// Створити точку доступу, коли є лише повільний канал (Bluetooth).
    pub ap: Option<&'a (dyn Fn() -> Option<Ap> + Sync)>,
    pub on_code: &'a (dyn Fn(&str, DeviceId, &str) + Sync),
}

#[derive(Debug)]
pub enum SendError { Rejected(String), Cancelled, WrongDevice, Version, Remote(String), Io(io::Error) }
impl From<io::ErrorKind> for SendError { fn from(e: io::ErrorKind) -> Self { Self::Io(e.into()) } }
impl From<io::Error> for SendError { fn from(e: io::Error) -> Self { Self::Io(e) } }
impl std::fmt::Display for SendError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::Rejected(w) if w.is_empty() => write!(f, "отримувач відхилив передачу"),
            Self::Rejected(w) => write!(f, "отримувач не прийняв: {w}"),
            Self::Cancelled => write!(f, "скасовано"),
            Self::WrongDevice => write!(f, "за цією адресою інший пристрій, нічого не надіслано"),
            Self::Version => write!(f, "різні версії khort, оновіть програму на обох пристроях"),
            Self::Remote(e) => write!(f, "помилка в отримувача: {e}"),
            Self::Io(e) => write!(f, "{e}"),
        }
    }
}
type Tls = StreamOwned<ClientConnection, TcpStream>;

/// route: адреси отримувача, найкраща перша. Питаємо знову після кожного обриву: кабель могли витягти.
pub fn send(me: &Identity, route: &(dyn Fn() -> Vec<SocketAddr> + Sync), what: &Payload, o: &SendOpts, p: &Progress) -> Result<(), SendError> {
    let (files, real, text) = match what {
        Payload::Files(v) => { let (f, r) = scan(v)?; (f, r, None) }
        Payload::Text(t) | Payload::Clip(t) => (vec![], vec![], Some(t.clone())),
    };
    let clip = matches!(what, Payload::Clip(_));
    p.total.store(files.iter().map(|f| f.size).sum(), Relaxed);
    let (mut left, mut best, mut expect, mut told) = (o.retries, 0, o.expect, false);
    loop {
        while p.pause.load(Relaxed) && !p.cancel.load(Relaxed) { std::thread::sleep(Duration::from_millis(100)); }
        match attempt(me, route, &files, &real, &text, clip, o, p, &mut expect, &mut told) {
            Err(_) if p.pause.load(Relaxed) && !p.cancel.load(Relaxed) => {}
            // Прочитати свій файл не вийшло: повтор не допоможе.
            Err(SendError::Io(e)) if e.kind() != io::ErrorKind::NotFound && !p.cancel.load(Relaxed) && told => {
                let d = p.done.load(Relaxed);
                if d > best { best = d; left = o.retries; }
                if left == 0 { return Err(e.into()); }
                left -= 1;
                *p.why.lock().unwrap() = if e.kind() == io::ErrorKind::Unsupported { e.to_string() } else { String::new() };
                p.waiting.store(true, Relaxed);
                let end = Instant::now() + Duration::from_secs(if left + 3 > o.retries { 1 } else { 5 });
                while Instant::now() < end && !p.cancel.load(Relaxed) { std::thread::sleep(Duration::from_millis(100)); }
            }
            Err(_) if p.cancel.load(Relaxed) => return Err(SendError::Cancelled),
            r => return r,
        }
    }
}

fn dial(me: &Identity, to: SocketAddr, expect: Option<DeviceId>) -> Result<(Tls, DeviceId), SendError> { dial_with(me.client.clone(), to, expect, key_of(me, expect)) }
fn key_of(me: &Identity, id: Option<DeviceId>) -> Option<[u8; 32]> { me.knocks.lock().unwrap().get(&id?).copied() }
/// Чи відповість за цією адресою саме цей довірений, коли постукати його ключем. Без запасної спроби: стук чужим ключем нічого не розкаже.
pub(crate) fn knock_only(me: &Identity, to: SocketAddr, id: DeviceId) -> Option<DeviceId> {
    let k = key_of(me, Some(id))?;
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(4)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(8))).ok()?;
    s.write_all(&crate::guard::knock(&k, &id)).ok()?;
    let mut c = ClientConnection::new(me.client.clone(), "khort".try_into().unwrap()).ok()?;
    while c.is_handshaking() { c.complete_io(&mut s).ok()?; }
    (DeviceId::of(c.peer_certificates()?.first()?) == id).then_some(id)
}
fn dial_with(client: Arc<rustls::ClientConfig>, to: SocketAddr, expect: Option<DeviceId>, key: Option<[u8; 32]>) -> Result<(Tls, DeviceId), SendError> {
    let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(4))?;
    tune(&s)?;
    s.set_read_timeout(Some(Duration::from_secs(15)))?;
    if let (Some(k), Some(e)) = (key, expect) { s.write_all(&crate::guard::knock(&k, &e))?; }
    let mut c = ClientConnection::new(client.clone(), "khort".try_into().unwrap()).map_err(io::Error::other)?;
    while c.is_handshaking() {
        if let Err(e) = c.complete_io(&mut s) {
            // Там могли повернути стару версію, яка стукоту не розуміє.
            if key.is_some() { return dial_with(client, to, expect, None); }
            return Err(e.into());
        }
    }
    let id = DeviceId::of(c.peer_certificates().and_then(|c| c.first()).ok_or(io::ErrorKind::InvalidData)?);
    if expect.is_some_and(|e| e != id) { return Err(SendError::WrongDevice); }
    Ok((StreamOwned::new(c, s), id))
}
/// Спільний ключ, який знають лише два кінці цього TLS-з'єднання.
fn fresh(c: &Tls) -> io::Result<[u8; 32]> { c.conn.export_keying_material([0; 32], b"khort 2 pair key", None).map_err(io::Error::other) }

/// Понад стільки байтів через Bluetooth не шлемо, якщо можна створити точку доступу.
const SLOW_MAX: u64 = 3_000_000;

/// Пробує всі адреси разом. Перемагає найкраща з тих, що відповіли майже водночас.
pub(crate) fn reach(me: &Identity, addrs: &[SocketAddr], expect: Option<DeviceId>) -> Result<(Tls, DeviceId, SocketAddr), SendError> { reach_key(me, addrs, expect, key_of(me, expect)) }
fn reach_key(me: &Identity, addrs: &[SocketAddr], expect: Option<DeviceId>, key: Option<[u8; 32]>) -> Result<(Tls, DeviceId, SocketAddr), SendError> {
    if addrs.is_empty() { return Err(io::Error::new(io::ErrorKind::HostUnreachable, "пристрій не в мережі").into()); }
    let (tx, rx) = std::sync::mpsc::channel();
    for (i, a) in addrs.iter().copied().enumerate() {
        let (tx, me) = (tx.clone(), me.client.clone());
        std::thread::spawn(move || { let _ = tx.send((i, dial_with(me, a, expect, key))); });
    }
    drop(tx);
    let (mut best, mut err, mut end) = (None::<(usize, Tls, DeviceId)>, None, Instant::now() + Duration::from_secs(20));
    while let Ok((i, r)) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
        match r {
            Ok((c, id)) => {
                if best.as_ref().is_none_or(|b| i < b.0) { best = Some((i, c, id)); }
                if i == 0 { break; }
                end = end.min(Instant::now() + Duration::from_millis(300));
            }
            Err(e) => if !matches!(err, Some(SendError::WrongDevice)) { err = Some(e) },
        }
    }
    best.map(|(i, c, id)| (c, id, addrs[i])).ok_or_else(|| err.unwrap_or(io::ErrorKind::TimedOut.into()))
}

/// Тест швидкості: скільки байтів за секунду проходить до довіреного пристрою.
pub fn speed(me: &Identity, addrs: &[SocketAddr], id: DeviceId, streams: usize) -> Result<u64, SendError> {
    let (_, _, to) = reach(me, addrs, Some(id))?;
    let n = if crate::discovery::is_bluetooth(&to) { 1 } else { streams };
    let total = AtomicU64::new(0);
    let t0 = Instant::now();
    std::thread::scope(|s| {
        let t: Vec<_> = (0..n).map(|_| s.spawn(|| -> Result<(), SendError> {
            let (mut c, _) = dial(me, to, Some(id))?;
            put(&mut c, &First::Speed)?;
            let _: u8 = get_small(&mut c).map_err(|_| SendError::Rejected("тест дозволено лише довіреним пристроям".into()))?;
            let b = vec![0x5a; 1 << 20];
            while t0.elapsed() < Duration::from_secs(3) { c.write_all(&b)?; total.fetch_add(b.len() as u64, Relaxed); }
            c.conn.send_close_notify();
            Ok(c.flush()?)
        })).collect();
        t.into_iter().try_for_each(|t| t.join().unwrap())
    })?;
    Ok((total.load(Relaxed) as f64 / t0.elapsed().as_secs_f64()) as u64)
}

#[allow(clippy::too_many_arguments)]
fn attempt(me: &Identity, route: &(dyn Fn() -> Vec<SocketAddr> + Sync), files: &[Entry], real: &[PathBuf], text: &Option<String>, clip: bool, o: &SendOpts, p: &Progress, expect: &mut Option<DeviceId>, told: &mut bool) -> Result<(), SendError> {
    let (mut c, peer, mut to) = reach(me, &route(), *expect)?;
    *expect = Some(peer);
    *p.via.lock().unwrap() = Some(to);
    let mine = random();
    put(&mut c, &First::Hello { version: VERSION, name: o.my_name.into(), commit: *blake3::hash(&mine).as_bytes() })?;
    let b: HelloBack = get_small(&mut c)?;
    if b.version != VERSION { return Err(SendError::Version); }
    if !*told {
        *told = true;
        (o.on_code)(&b.name, peer, &pair_code(&me.id, &peer, &mine, &b.nonce));
    }
    put(&mut c, &Offer { reveal: mine, files: files.to_vec(), text: text.clone(), clip, hold: true })?;
    // Людина може думати довго; обрив помітить keepalive, скасування — коротке очікування.
    c.sock.set_read_timeout(Some(Duration::from_millis(300)))?;
    let (token, done) = loop {
        match get(&mut Patient(&mut c, p)) {
            Ok(Answer::Hold) => { p.held.store(true, Relaxed); p.waiting.store(false, Relaxed); }
            // Скасували або зупинили, поки отримувач тримає паузу: кажемо йому, інакше він чекав би далі.
            Err(e) => { let was = p.held.swap(false, Relaxed); if was { bye(&mut c, p); } return Err(e.into()); }
            Ok(Answer::No(w)) => { p.held.store(false, Relaxed); return Err(SendError::Rejected(w)); }
            Ok(Answer::Yes { token, done }) => { p.held.store(false, Relaxed); break (token, done); }
        }
    };
    let mut skip = HashSet::new();
    for (f, a, z) in done {
        let n = files.get(f as usize).and_then(|e| chunks(e.size)).unwrap_or(0);
        skip.extend((a..z.min(n)).map(|c| (f, c)));
    }
    let mut q = VecDeque::new();
    let mut have = 0;
    for (i, f) in files.iter().enumerate() {
        for k in 0..chunks(f.size).ok_or(io::ErrorKind::FileTooLarge)? {
            let len = CHUNK.min(f.size - k as u64 * CHUNK) as u32;
            if skip.contains(&(i as u32, k)) { have += len as u64 } else { q.push_back((i as u32, k, len)) }
        }
    }
    p.have.store(have, Relaxed);
    p.done.store(have, Relaxed);
    p.waiting.store(false, Relaxed);
    // Лише Bluetooth: рукостискання вже є, тож великі дані переводимо на власну точку доступу.
    let mut ap = None;
    if crate::discovery::is_bluetooth(&to) && p.total.load(Relaxed) - have > SLOW_MAX {
        if let Some(a) = o.ap.and_then(|f| f()) {
            put(&mut c, &Go::Join { ssid: a.ssid.clone(), pass: a.pass.clone() })?;
            let j: Joined = get(&mut Patient(&mut c, p))?;
            let at: Vec<_> = j.addrs.iter().map(|i| SocketAddr::new(*i, j.port)).collect();
            for _ in 0..5 {
                if at.is_empty() || p.cancel.load(Relaxed) { break; }
                if let Ok((_, _, a2)) = reach(me, &at, Some(peer)) { to = a2; *p.via.lock().unwrap() = Some(to); ap = Some(a); break; }
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    let streams = if crate::discovery::is_bluetooth(&to) { 1 } else { o.streams };
    let n = streams.clamp(1, 16).min(q.len());
    let q = Mutex::new(q);
    let (stop, over, socks) = (AtomicBool::new(false), AtomicBool::new(false), Mutex::new(vec![]));
    std::thread::scope(|s| {
        // Мережу змінили посеред передачі: наша адреса зникла, і старі з'єднання вже мертві. Не чекаємо, поки це помітить система.
        s.spawn(|| {
            let mut miss = 0;
            while !over.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(500));
                let mut g: std::sync::MutexGuard<Vec<TcpStream>> = socks.lock().unwrap();
                let Some(ours) = g.first().and_then(|s| s.local_addr().ok()).map(|a| a.ip()).filter(|i| !i.is_loopback()) else { continue };
                miss = if if_addrs::get_if_addrs().is_ok_and(|v| !v.iter().any(|i| i.ip() == ours)) { miss + 1 } else { 0 };
                if miss >= 3 { for s in g.drain(..) { let _ = s.shutdown(std::net::Shutdown::Both); } }
            }
        });
        let t: Vec<_> = (0..n).map(|_| s.spawn(|| {
            let r = stream(me, to, peer, token, files, real, &q, p, &stop, o.limit, &socks);
            if r.is_err() { stop.store(true, Relaxed); }
            r
        })).collect();
        let mut first = Ok(());
        for t in t { let r = t.join().unwrap(); if first.is_ok() { first = r; } }
        over.store(true, Relaxed);
        first
    }).inspect_err(|_| bye(&mut c, p))?;
    if p.cancel.load(Relaxed) { bye(&mut c, p); return Err(SendError::Cancelled); }
    put(&mut c, &Go::Finish)?;
    let f: Finished = get(&mut Patient(&mut c, p))?;
    drop(ap);
    f.error.map_or(Ok(()), |e| Err(SendError::Remote(e)))
}

/// Попередити отримувача, що це не обрив.
fn bye(c: &mut Tls, p: &Progress) {
    if p.quit.load(Relaxed) { return; }
    let g = if p.cancel.load(Relaxed) { Go::Cancel } else if p.pause.load(Relaxed) { Go::Pause } else { return };
    let _ = put(c, &g);
    c.conn.send_close_notify();
    let _ = c.flush();
}

/// Знайомство: обидва екрани показують код, обидві людини кажуть «збігається».
/// Some: обидва підтвердили; усередині спільний ключ пари та що вміє інший.
pub fn pair(me: &Identity, addrs: &[SocketAddr], id: DeviceId, name: &str, ask: &dyn Fn(&str, &str) -> bool) -> Result<Option<([u8; 32], u32)>, SendError> {
    let (mut c, _, _) = reach(me, addrs, Some(id))?;
    let mine = random();
    put(&mut c, &First::Pair { version: VERSION, name: name.into(), commit: *blake3::hash(&mine).as_bytes(), feats: FEATS })?;
    let b: HelloBack = get_small(&mut c).map_err(|_| SendError::Version)?;
    if b.version != VERSION { return Err(SendError::Version); }
    put(&mut c, &mine)?;
    let ok = ask(&b.name, &pair_code(&me.id, &id, &mine, &b.nonce));
    put(&mut c, &ok)?;
    if !ok { return Ok(None); }
    c.sock.set_read_timeout(Some(Duration::from_secs(180)))?;
    let k = fresh(&c)?;
    Ok(get_small::<bool>(&mut c)?.then_some((k, b.feats)))
}
/// Показати разове слово з QR-коду чи NFC. Some(назва, ключ пари): нас прийняли без звіряння цифр.
/// quiet: той пристрій розуміє стукіт, а в захищеному режимі без нього й не відповість.
#[allow(clippy::type_complexity)]
pub fn touch(me: &Identity, addrs: &[SocketAddr], id: DeviceId, name: &str, word: &str, quiet: bool) -> Result<(Option<(String, [u8; 32])>, SocketAddr), SendError> {
    let (mut c, _, a) = reach_key(me, addrs, Some(id), quiet.then(|| crate::guard::word(word)))?;
    put(&mut c, &First::Touch { version: VERSION, name: name.into(), word: word.into(), feats: FEATS })?;
    let k = fresh(&c)?;
    // Стара версія цього не знає й просто кладе слухавку: тоді звіримо код.
    Ok((get_small::<Option<String>>(&mut c).unwrap_or(None).map(|n| (n, k)), a))
}
/// Назва пристрою, якщо він її не ховає.
pub fn name(me: &Identity, a: SocketAddr, id: DeviceId) -> Option<String> { let mut c = reach(me, &[a], Some(id)).ok()?.0; put(&mut c, &First::Name).ok()?; get_small::<Option<String>>(&mut c).ok()? }
/// Обмін адресами з довіреним. Повертає ще й свіжий ключ, на який можна перейти.
pub fn card(me: &Identity, addrs: &[SocketAddr], id: DeviceId, mine: &Card) -> Result<(Card, [u8; 32]), SendError> {
    let (mut c, _, _) = reach(me, addrs, Some(id))?;
    put(&mut c, &First::Card(mine.clone()))?;
    let k = fresh(&c)?;
    Ok((get_small(&mut c)?, k))
}
/// Повідомлення в чат. false: там чат вимкнено або нам не довіряють.
/// Голе шифроване з'єднання: лише для випробувань зіпсованими запитами.
#[doc(hidden)]
pub fn raw(me: &Identity, to: SocketAddr) -> Result<impl Write, SendError> { dial_with(me.client.clone(), to, None, None).map(|r| r.0) }
/// Просить довіреного подзвонити нам. None: стара версія або не відповів.
pub fn back(me: &Identity, addrs: &[SocketAddr], id: DeviceId, port: u16) -> Result<(Option<bool>, SocketAddr, Duration), SendError> {
    let t = Instant::now();
    let (mut c, _, a) = reach(me, addrs, Some(id))?;
    let took = t.elapsed();
    let r = put(&mut c, &First::Back { port }).ok().and_then(|_| get_small(&mut c).ok());
    Ok((r, a, took))
}
pub fn say(me: &Identity, addrs: &[SocketAddr], id: DeviceId, msg: [u8; 16], text: &str) -> Result<bool, SendError> {
    let (mut c, _, _) = reach(me, addrs, Some(id))?;
    put(&mut c, &First::Say { id: msg })?;
    put(&mut c, &text)?;
    Ok(get_small(&mut c)?)
}

/// Відповідь на повідомлення, виправлення або видалення.
pub fn word(me: &Identity, addrs: &[SocketAddr], id: DeviceId, msg: [u8; 16], act: Act, text: &str) -> Result<bool, SendError> {
    let (mut c, _, _) = reach(me, addrs, Some(id))?;
    put(&mut c, &First::Word { id: msg, act })?;
    put(&mut c, &text)?;
    Ok(get_small(&mut c)?)
}

/// Канал до програми на довіреному ПК. Помилка це слова для людини.
pub fn app(me: &Identity, addrs: &[SocketAddr], id: DeviceId, app: &str) -> Result<crate::recv::AppCall, String> {
    let a: Vec<_> = addrs.iter().copied().filter(|a| !crate::discovery::is_bluetooth(a)).collect();
    let (mut c, _, _) = reach(me, &a, Some(id)).map_err(|e| e.to_string())?;
    put(&mut c, &First::App { app: app.into() }).map_err(|e| e.to_string())?;
    match get_small::<u8>(&mut c) { Ok(0) => {} Ok(1) => return Err("на тому ПК цього ще не дозволили в Хорті".into()), Ok(_) => return Err("на тому ПК програма зараз не працює".into()), Err(_) => return Err("на тому ПК Хорт старіший, оновіть його".into()) }
    // Хеш великого файла рахується хвилинами. Обрив мережі помітить сама система.
    c.sock.set_read_timeout(Some(Duration::from_secs(900))).map_err(|e| e.to_string())?;
    Ok(Box::new(move |q| { crate::wire::put_raw(&mut c, q)?; crate::wire::get_raw(&mut c) }))
}
/// Читання, яке чекає скільки треба, але реагує на «Скасувати».
struct Patient<'a>(&'a mut Tls, &'a Progress);
impl Read for Patient<'_> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.0.read(b) {
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                    if self.1.cancel.load(Relaxed) || self.1.pause.load(Relaxed) { return Err(io::ErrorKind::ConnectionAborted.into()); }
                }
                r => return r,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn stream(me: &Identity, to: SocketAddr, peer: DeviceId, token: [u8; 32], files: &[Entry], real: &[PathBuf], q: &Mutex<VecDeque<(u32, u32, u32)>>, p: &Progress, stop: &AtomicBool, limit: &Limiter, socks: &Mutex<Vec<TcpStream>>) -> Result<(), SendError> {
    let (c, _) = dial(me, to, Some(peer))?;
    c.sock.set_read_timeout(Some(Duration::from_secs(120)))?;
    // Дрібні файли склеюються в один запис, великі шматки йдуть повз буфер.
    socks.lock().unwrap().push(c.sock.try_clone()?);
    let raw = c.sock.try_clone()?;
    let mut c = io::BufWriter::with_capacity(256 * 1024, c);
    let r = pour(&mut c, token, files, real, q, p, stop, limit);
    // Після помилки буфер ще спробував би дописатись у мертве з'єднання.
    if r.is_err() { let _ = raw.shutdown(std::net::Shutdown::Both); }
    r
}
#[allow(clippy::too_many_arguments)]
fn pour(mut c: &mut io::BufWriter<Tls>, token: [u8; 32], files: &[Entry], real: &[PathBuf], q: &Mutex<VecDeque<(u32, u32, u32)>>, p: &Progress, stop: &AtomicBool, limit: &Limiter) -> Result<(), SendError> {
    put(&mut c, &First::Stream { token })?;
    let mut buf = vec![0; CHUNK as usize];
    let mut open: Option<(u32, std::fs::File)> = None;
    loop {
        if p.cancel.load(Relaxed) || p.pause.load(Relaxed) || stop.load(Relaxed) { return Err(io::Error::from(io::ErrorKind::ConnectionAborted).into()); }
        let Some((f, k, len)) = q.lock().unwrap().pop_front() else { break };
        if open.as_ref().is_none_or(|o| o.0 != f) {
            open = Some((f, std::fs::File::open(&real[f as usize]).map_err(|_| gone())?));
        }
        let h = &mut open.as_mut().unwrap().1;
        let b = &mut buf[..len as usize];
        h.seek(SeekFrom::Start(k as u64 * CHUNK))?;
        if let Err(e) = h.read_exact(b) { return Err(if e.kind() == io::ErrorKind::UnexpectedEof { SendError::Remote(format!("файл змінився під час надсилання: {}", files[f as usize].path)) } else { gone().into() }); }
        Head { file: f, chunk: k, len, hash: *blake3::hash(b).as_bytes() }.write(&mut c)?;
        c.write_all(b)?;
        limit.wait(len as u64, &p.cancel);
        p.done.fetch_add(len as u64, Relaxed);
    }
    Head { file: END, chunk: 0, len: 0, hash: [0; 32] }.write(&mut c)?;
    c.flush()?;
    c.get_mut().read_exact(&mut [0])?;
    Ok(())
}

/// Диск могли від'єднати. Чекаємо, поки повернуть.
fn gone() -> io::Error { io::Error::new(io::ErrorKind::Unsupported, "файл недоступний, чекаю на диск") }
/// Обходить файли й теки. Символьні посилання пропускає, щоб не вийти за вибране.
pub(crate) fn scan(v: &[PathBuf]) -> io::Result<(Vec<Entry>, Vec<PathBuf>)> {
    fn walk(p: &Path, rel: String, e: &mut Vec<Entry>, r: &mut Vec<PathBuf>) -> io::Result<()> {
        let m = p.symlink_metadata()?;
        if m.is_symlink() { return Ok(()); }
        let mtime = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos() as u64);
        e.push(Entry { path: rel.clone(), size: if m.is_dir() { 0 } else { m.len() }, mtime: if m.is_dir() { 0 } else { mtime }, dir: m.is_dir() });
        r.push(p.into());
        if m.is_dir() {
            let mut d = std::fs::read_dir(p)?.collect::<Result<Vec<_>, _>>()?;
            d.sort_by_key(|x| x.file_name());
            for x in d { walk(&x.path(), format!("{rel}/{}", x.file_name().to_string_lossy()), e, r)?; }
        }
        Ok(())
    }
    let (mut e, mut r, mut used) = (vec![], vec![], HashMap::<String, u32>::new());
    for p in v {
        let p = p.canonicalize()?;
        let name = p.file_name().ok_or_else(|| io::Error::other("не можна надіслати цілий диск"))?.to_string_lossy().into_owned();
        // Два однакові імені з різних тек.
        let n = used.entry(name.to_lowercase()).or_default();
        *n += 1;
        let name = if *n > 1 { format!("{n}_{name}") } else { name };
        walk(&p, name, &mut e, &mut r)?;
    }
    Ok((e, r))
}
