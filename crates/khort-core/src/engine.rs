//! Усе, що стоїть між вікном і мережею: налаштування, пристрої, запити, передачі, історія, черга.
use crate::{discovery::*, localsend::{self, LocalSend}, names::Dup, send::Limiter, *};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    pub name: String, pub dest: PathBuf, pub ask_dir: bool, pub per_device: bool, pub dup: Dup,
    pub files: bool, pub text: bool, pub clip: bool, pub only_trusted: bool, pub dnd: bool,
    /// 0: найкращий, 1: лише локальна мережа, 2: лише кабель.
    pub path: u8,
    pub ap: bool, pub bt: bool, pub localsend: bool, pub limit: bool, pub limit_mb: u32,
    pub autostart: bool, pub menu: bool, pub notify: bool, pub lang: String, pub update: bool,
    pub key_send: String, pub key_open: String, pub ready: bool, pub seen: String,
    /// Кого вибрано у вікні: їм іде буфер за гарячою клавішею.
    pub picked: Vec<String>,
    /// Кому гаряча клавіша шле буфер. Порожньо: спитати.
    pub key_to: String,
    pub key_files: String,
    /// Кому показуватись: 0 усім, 1 довіреним, 2 нікому.
    pub see_lan: u8, pub see_near: u8, pub see_vpn: u8, pub hide_name: bool,
    /// Шукати поза мережею; з'єднуватися з довіреними без запитань; робити це через Wi-Fi, коли Bluetooth немає.
    pub near: bool, pub auto_join: bool, pub near_wifi: bool,
    pub show_progress: bool, pub autoclose: bool, pub close_after: u8, pub close_bad: bool,
    pub toast_hide: bool, pub sound: bool, pub awake: bool, pub metered: bool, pub sendto: bool,
    /// Встановлювати оновлення самому, коли вікно сховане й нічого не передається.
    pub update_auto: bool,
    /// Вигляд. 0: як у системі, 1: світлий, 2: темний.
    pub theme: u8,
    /// Захищений режим: нас бачать і до нас пишуть лише довірені.
    pub safe: bool,
    /// Скільки хвилин світить маячок. Скільки діє довіра: 0 завжди, 1 тиждень, 2 день.
    pub beacon: u8, pub term: u8,
    /// Відбиток або PIN перед чатом і новим пристроєм.
    pub lock: bool,
    /// Листування: 0 зберігати, 1 день, 2 до закриття чату.
    pub vanish: u8,
    /// Папка, з якої нове йде саме, і кому. Порожньо: вимкнено.
    pub auto_dir: PathBuf, pub auto_to: String,
    /// Отриманий знімок екрана одразу лягає в буфер обміну.
    pub shot_clip: bool,
    /// Масштаб вікон у відсотках.
    pub zoom: u16,
}
impl Default for Settings {
    fn default() -> Self {
        Self { name: String::new(), dest: PathBuf::new(), ask_dir: false, per_device: false, dup: Dup::Rename, files: true, text: true, clip: false, only_trusted: false, dnd: false,
            path: 0, ap: true, bt: true, localsend: false, limit: false, limit_mb: 20, autostart: true, menu: true, notify: true, lang: String::new(), update: true,
            key_send: "Ctrl+Alt+V".into(), key_open: "Ctrl+Alt+K".into(), ready: false, seen: String::new(), picked: vec![],
            key_to: String::new(), key_files: "Ctrl+Alt+S".into(), see_lan: 0, see_near: 1, see_vpn: 1, hide_name: false, near: true, auto_join: true, near_wifi: true,
            show_progress: true, autoclose: true, close_after: 5, close_bad: false, toast_hide: true, sound: false, awake: true, metered: true, sendto: true, update_auto: false, theme: 0, safe: false, beacon: 2, term: 0, lock: false, vanish: 0, auto_dir: PathBuf::new(), auto_to: String::new(), shot_clip: true, zoom: 100 }
    }
}
/// Те, що khort пам'ятає про пристрій.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Known { pub id: String, pub name: String, pub trusted: bool, pub fav: bool, pub group: String, pub mac: String, pub addr: Option<SocketAddr>, pub speed: u64,
    /// Як його назвала людина на цьому ПК.
    pub alias: String,
    /// Впізнаємо, але щоразу питаємо дозволу.
    pub ask: bool,
    /// Коли востаннє був у мережі.
    pub last: u64,
    /// Адреси у VPN, адреса Bluetooth і спільний секрет: ними поділився сам довірений пристрій.
    pub far: Vec<SocketAddr>, pub bt: u64, pub secret: Option<[u8; 32]>,
    /// «phone», «laptop» або порожньо.
    pub kind: String,
    /// Попередній ключ пари: відповідь із новим могла не дійти.
    pub old: Option<[u8; 32]>, pub feats: u32,
    /// Доки діє довіра. 0: завжди.
    pub until: u64,
    /// Програми, яким людина дозволила говорити з цим пристроєм («potik»).
    pub apps: Vec<String> }
/// Повідомлення в чаті.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Msg { pub id: String, pub out: bool, pub time: u64, pub text: String, /// Доставлено (своє) або прочитано (чуже).
    pub ok: bool, /// Це файл, а не слова: `text` його назва, тут лежить отримане.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub file: Option<Vec<PathBuf>>,
    /// На яке повідомлення це відповідь.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub re: Option<String>,
    /// Виправлене; видалене в обох (тексту вже немає).
    #[serde(default, skip_serializing_if = "not")] pub edited: bool, #[serde(default, skip_serializing_if = "not")] pub gone: bool,
    /// Виправлення або видалення ще не дійшло.
    #[serde(default, skip_serializing_if = "not")] pub todo: bool,
    /// Уже пробували доставити: інший міг його отримати, навіть якщо відповідь загубилась.
    #[serde(default, skip_serializing_if = "not")] tried: bool,
    /// Чат очищено, але видалення ще має дійти: на екрані цього немає.
    #[serde(default, skip_serializing_if = "not")] hid: bool }
fn not(b: &bool) -> bool { !*b }
impl Msg {
    fn new(id: String, out: bool, text: String, ok: bool) -> Self { Self { id, out, time: now(), text, ok, file: None, re: None, edited: false, gone: false, todo: false, tried: false, hid: false } }
    /// Є що нести на той бік.
    fn waits(&self) -> bool { self.out && (!self.ok || self.todo) }
    /// Виправляти й видаляти в обох можна лише власні слова: у файлів на кожному боці свій номер.
    pub fn mine(&self) -> bool { self.out && self.file.is_none() && !self.gone }
}
/// Пристрій у списку: відомий, видимий зараз або обидва.
/// Наслідок перевірки зв'язку. back None: той не вміє подзвонити назад.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Check { pub seen: bool, pub out: bool, pub back: Option<bool>, pub via: Option<Channel>, pub ms: u64 }
#[derive(Clone, Debug)]
pub struct Device { pub id: DeviceId, pub name: String, pub trusted: bool, pub fav: bool, pub group: String, pub mac: String, pub speed: u64, pub addrs: Vec<SocketAddr>, pub via: Option<Channel>, pub localsend: bool, pub last: u64, pub kind: String, /// Приймаємо від нього без запиту.
    pub auto: bool, pub until: u64, /// Скільки повідомлень не прочитано.
    pub unread: usize }
impl Device { pub fn online(&self) -> bool { self.via.is_some() } }

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum State { Waiting, Active, Broken, Paused, Queued, Done, Rejected, Cancelled, Failed }
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Record { pub time: u64, pub out: bool, pub what: String, pub id: String, pub name: String, pub via: Option<Channel>, pub bytes: u64, pub done: u64, pub state: State, pub why: String, pub paths: Vec<PathBuf>, pub again: Vec<PathBuf>, /// Отриманий текст, щоб скопіювати ще раз, або ненадісланий. Буфер обміну сюди не потрапляє: там бувають паролі.
    #[serde(default)] pub text: Option<String> }

/// Передача, яку видно на екрані.
#[derive(Clone)]
pub struct Transfer { pub uid: u64, pub out: bool, pub what: String, pub id: DeviceId, pub name: String, pub code: String, pub state: State, pub why: String, pub via: Option<Channel>, pub total: u64, pub done: u64, pub speed: f64, pub paths: Vec<PathBuf>, pub ended: Option<Instant>, again: Vec<PathBuf>, text: Option<String>, key: [u8; 32], progress: Option<Arc<Progress>>, mark: (Instant, u64), have: u64, fresh: bool, /// Пауза на боці отримувача. None: не вміємо (LocalSend); true: її зробили ми.
    hold: Option<bool>, /// Коли почалась: щоб потім сказати, скільки тривала.
    pub begun: Instant, /// Паузу зробив інший бік.
    pub theirs: bool }
impl Transfer {
    pub fn live(&self) -> bool { matches!(self.state, State::Waiting | State::Active | State::Broken | State::Paused) }
    pub fn can_pause(&self) -> bool { !self.theirs && (self.progress.is_some() || self.hold.is_some()) && matches!(self.state, State::Active | State::Broken | State::Paused) }
    /// Скільки тривала передача, у секундах.
    pub fn took(&self) -> u64 { self.ended.unwrap_or_else(Instant::now).duration_since(self.begun).as_secs() }
    pub fn left(&self) -> Option<u64> { (self.speed > 1.0 && self.state == State::Active).then(|| ((self.total.saturating_sub(self.done)) as f64 / self.speed).ceil() as u64) }
}
pub struct Request { pub uid: u64, pub from: DeviceId, pub name: String, pub ip: IpAddr, pub via: Channel, pub code: String, /// Файли без тек, із номером у пропозиції.
    pub files: Vec<(u32, wire::Entry)>, pub count: usize, /// Такі назви в теці вже є, і людина просила питати.
    pub exists: bool, pub text: Option<String>, pub clip: bool, pub bytes: u64, pub localsend: bool, pub trusted: bool, reply: mpsc::Sender<Reply> }
/// Відповідь людини. dest: інша тека лише для цього разу.
/// skip: від чого відмовились; dup: що робити з наявними.
pub enum Reply { No, Yes { trust: bool, dest: Option<PathBuf>, dup: Option<Dup>, skip: HashSet<u32> } }
impl Reply { pub fn yes(trust: bool) -> Self { Self::Yes { trust, dest: None, dup: None, skip: HashSet::new() } } }
/// Знайомство з новим пристроєм. Однакове на обох екранах.
#[derive(Clone, PartialEq, Debug)]
pub enum Pair { /// Шукаємо шлях до нього.
    Finding, /// Нас кличуть у чужу точку доступу: чи погоджуємось?
    Called, /// Погодились, під'єднуємось.
    Joining, Code(String), /// Ми підтвердили, чекаємо на іншого.
    Waiting, Done, Failed(String) }
#[derive(Clone, Debug)]
pub struct Meeting { pub uid: u64, pub id: DeviceId, pub name: String, pub state: Pair, answer: Option<bool>, /// Почали ми, а не нас покликали.
    pub ours: bool }

pub enum Event { Request, Chat { id: DeviceId, from: String, text: String }, Text { from: String, text: String, copy: bool }, Received { from: String, what: String, paths: Vec<PathBuf>, trusted: bool }, Sent { to: String, what: String }, Failed { name: String, what: String, why: String, out: bool } }

#[derive(Serialize, Deserialize, Clone)]
struct Queued { uid: u64, id: String, name: String, what: Payload,
    /// Саме зараз іде. Із черги зникає лише після кінця, тож закриття програми нічого не губить.
    #[serde(skip)] fly: bool,
    #[serde(skip)] next: Option<Instant> }

/// Те, що вміє лише операційна система.
pub trait Platform: Send + Sync {
    /// Канал Bluetooth до пристрою: місцева адреса мосту.
    fn bluetooth(&self, _id: DeviceId) -> Option<SocketAddr> { None }
    /// Те саме за адресою з QR-коду: оголошення чути не обов'язково.
    fn bluetooth_at(&self, _mac: u64) -> Option<SocketAddr> { None }
    fn near(&self) -> Vec<(DeviceId, String, Channel)> { vec![] }
    /// Підняти точку доступу й покликати в неї пристрій. false: не вдалося.
    fn call(&self, _id: DeviceId, _secret: Option<[u8; 32]>) -> bool { false }
    /// Точка доступу для виклику більше не потрібна.
    fn hang(&self) {}
    fn bt_mac(&self) -> u64 { 0 }
    fn metered(&self) -> bool { false }
    fn hotspot(&self) -> Option<Ap> { None }
    fn join(&self, _ssid: &str, _pass: &str) -> Vec<IpAddr> { vec![] }
    fn leave(&self) {}
    fn mac(&self, _ip: IpAddr) -> Option<String> { None }
}
pub struct NoPlatform;
impl Platform for NoPlatform {}

/// (хто, назва, програма) → канал до програми на цьому ПК.
pub type AppDoor = Arc<dyn Fn(DeviceId, &str, &str) -> Option<recv::AppCall> + Send + Sync>;
pub struct Engine {
    apps: Mutex<Option<AppDoor>>,
    /// Разове слово з нашого QR-коду або NFC.
    invite: Mutex<String>, port: u16,
    door: guard::Door,
    chats: Mutex<HashMap<String, Vec<Msg>>>,
    /// Кому саме зараз доставляємо повідомлення і коли пробувати знову.
    talks: Mutex<HashMap<DeviceId, Option<Instant>>>,
    /// Який чат відкрито просто зараз: нове в ньому вже прочитане.
    pub reading: Mutex<Option<DeviceId>>,
    /// Захищений режим увімкнула компанія: вимкнути його тут не можна.
    pub forced: AtomicBool,
    /// Чи пускає нас брандмауер: так каже довірений, який подзвонив назад.
    pub inbound: Mutex<Option<bool>>, watch: Mutex<Option<crate::watch::Seen>>, asked: Mutex<Option<Instant>>,
    /// Строк довіри для знайомства, яке зараз триває.
    pub term: std::sync::atomic::AtomicU8,
    pub me: Arc<Identity>,
    dir: PathBuf,
    settings: Mutex<Settings>,
    known: Mutex<Vec<Known>>,
    history: Mutex<Vec<Record>>,
    queue: Mutex<Vec<Queued>>,
    transfers: Mutex<Vec<Transfer>>,
    requests: Mutex<Vec<Request>>,
    events: Mutex<Vec<Event>>,
    manual: Mutex<HashMap<DeviceId, (String, SocketAddr, Instant)>>,
    uid: AtomicU64,
    limit: Limiter,
    wake: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    platform: OnceLock<Box<dyn Platform>>,
    net: Mutex<Net>,
    stop: AtomicBool,
    checking: AtomicBool,
    /// До якої миті відкрито знайомство. true: ще й видно всім (маячок); false: лише тому, хто прочитає код.
    open: Mutex<Option<(Instant, bool)>>,
    meeting: Mutex<Option<Meeting>>,
    /// Коли востаннє мінялися адресами.
    cards: Mutex<HashMap<DeviceId, Instant>>,
    called: Mutex<Option<Instant>>,
    /// Скільки разів людина відмовила незнайомцю з цієї адреси.
    refused: Mutex<HashMap<IpAddr, (u32, Instant)>>,
    /// Чому не працює отримання, якщо не працює.
    pub trouble: Mutex<Option<String>>,
}
#[derive(Default)]
struct Net { recv: Option<Receiver>, disc: Option<Discovery>, ls: Option<Arc<LocalSend>> }

fn load<T: serde::de::DeserializeOwned + Default>(p: &Path) -> T {
    let Ok(b) = std::fs::read(p) else { return T::default() };
    vault::open(b).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| {
        // Зіпсований файл не губимо: раптом у ньому щось потрібне.
        let _ = std::fs::rename(p, p.with_extension("bad"));
        T::default()
    })
}
/// Файли попередніх версій лежали відкрито: шифруємо одразу.
fn load_kept<T: serde::de::DeserializeOwned + Default + Serialize>(p: &Path) -> T {
    let open = vault::active() && std::fs::read(p).is_ok_and(|b| !vault::sealed(&b));
    let v = load(p);
    if open && p.exists() { keep(p, &v); }
    v
}
/// Через тимчасовий файл: вимкнення світла не лишить порожніх налаштувань.
fn save<T: Serialize>(p: &Path, v: &T) { write(p, v, false) }
/// Довірені, історія та черга: шифруються засобами системи.
fn keep<T: Serialize>(p: &Path, v: &T) { write(p, v, true) }
fn write<T: Serialize>(p: &Path, v: &T, secret: bool) {
    static ONE: Mutex<()> = Mutex::new(());
    let _g = ONE.lock().unwrap();
    let t = p.with_extension("tmp");
    let write = || -> io::Result<()> {
        let mut f = std::fs::File::create(&t)?;
        let b = serde_json::to_vec_pretty(v)?;
        io::Write::write_all(&mut f, &if secret { vault::seal(&b) } else { b })?;
        f.sync_all()?;
        std::fs::rename(&t, p)
    };
    let _ = write();
}
fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
fn fresh_id() -> String { hex(&wire::random()[..16]) }
fn bytes(id: &str) -> Option<[u8; 16]> { (0..16).filter_map(|i| u8::from_str_radix(id.get(2 * i..2 * i + 2)?, 16).ok()).collect::<Vec<u8>>().try_into().ok() }
/// Чужий текст: без керівних знаків і не довший за дозволене.
fn clean(text: &str) -> String { text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(10_000).collect() }
pub fn now() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) }
fn title(files: &[wire::Entry]) -> String {
    let tops: Vec<_> = files.iter().filter(|f| !f.path.contains('/')).collect();
    let first = tops.first().map_or("", |f| f.path.as_str());
    let n = files.iter().filter(|f| !f.dir).count();
    if n <= 1 && tops.len() == 1 { first.into() } else { format!("{first}\u{1}{n}") }
}

impl Engine {
    pub fn start(dir: &Path, name: &str, dest: PathBuf, platform: Box<dyn Platform>) -> io::Result<Arc<Self>> { Self::start_on(dir, name, dest, platform, PORT, localsend::PORT) }
    pub fn start_on(dir: &Path, name: &str, dest: PathBuf, platform: Box<dyn Platform>, port: u16, ls_port: u16) -> io::Result<Arc<Self>> {
        std::fs::create_dir_all(dir)?;
        let me = Arc::new(Identity::load_or_create(dir)?);
        let mut s: Settings = load(&dir.join("settings.json"));
        if s.name.trim().is_empty() { s.name = name.into(); }
        if s.dest.as_os_str().is_empty() { s.dest = dest; }
        let queue: Vec<Queued> = load_kept(&dir.join("queue.json"));
        let first = queue.iter().map(|q| q.uid).max().unwrap_or(0) + 1;
        let e = Arc::new(Self { apps: Mutex::new(None), invite: Default::default(), port, me, door: Default::default(), chats: Mutex::new(load_kept(&dir.join("chat.json"))), talks: Default::default(), reading: Default::default(), forced: AtomicBool::new(false), inbound: Default::default(), watch: Default::default(), asked: Default::default(), term: Default::default(), dir: dir.into(), known: Mutex::new(load_kept(&dir.join("devices.json"))), history: Mutex::new(load_kept(&dir.join("history.json"))), queue: Mutex::new(queue), transfers: Default::default(), requests: Default::default(), events: Default::default(), manual: Default::default(), uid: AtomicU64::new(first), limit: Limiter::default(), wake: Mutex::new(None), platform: OnceLock::new(), net: Default::default(), stop: AtomicBool::new(false), checking: AtomicBool::new(false), open: Default::default(), meeting: Default::default(), cards: Default::default(), called: Default::default(), refused: Default::default(), trouble: Mutex::new(None), settings: Mutex::new(s) });
        let _ = e.platform.set(platform);
        e.apply_limit();
        e.visibility();
        recv::sweep(&e.settings().dest);
        let h: Arc<dyn Handler> = Arc::new(Hook(Arc::downgrade(&e)));
        let nm = e.settings().name;
        let r = Receiver::start(e.me.clone(), ([0, 0, 0, 0], port).into(), &nm, h);
        let mut tcp = 0;
        match r {
            Ok(r) => { tcp = r.addr.port(); e.net.lock().unwrap().recv = Some(r); }
            Err(x) => *e.trouble.lock().unwrap() = Some(format!("порт {port} зайнятий: {x}")),
        }
        match Discovery::start(e.me.id, &nm, tcp, PORT) {
            Ok(d) => e.net.lock().unwrap().disc = Some(d),
            Err(x) => { e.trouble.lock().unwrap().get_or_insert(format!("пошук не працює: {x}")); }
        }
        // Вставлений, але так і не надісланий знімок екрана нікому не потрібен.
        { let v: Vec<_> = std::fs::read_dir(e.shots()).into_iter().flatten().flatten().map(|f| f.path()).collect(); e.drop_shots(&v); }
        e.localsend_on(ls_port);
        e.visibility();
        let w = Arc::downgrade(&e);
        std::thread::spawn(move || {
            let mut tick = 0u32;
            let mut seen = None;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let Some(e) = w.upgrade() else { return };
                if e.stop.load(SeqCst) { return; }
                e.tick();
                // Маячок згас: замовкаємо одразу, а не з наступним обходом.
                let now = e.see();
                if seen.replace(now) != Some(now) { e.visibility(); }
                tick += 1;
                if tick.is_multiple_of(20) { e.mend(); }
                if tick.is_multiple_of(10) { e.feed(); }
                if tick.is_multiple_of(4) { e.expire(); e.run_queue(); e.visibility(); e.hang(); e.talk(); }
                if tick.is_multiple_of(7200) { recv::sweep(&e.settings().dest); }
                if tick % 20 == 5 && !e.checking.swap(true, SeqCst) { std::thread::spawn(move || { e.remember(); e.checking.store(false, SeqCst); }); }
            }
        });
        Ok(e)
    }
    pub fn shutdown(&self) {
        self.stop.store(true, SeqCst);
        for t in self.transfers.lock().unwrap().iter() { if let Some(p) = &t.progress { p.quit.store(true, SeqCst); p.cancel.store(true, SeqCst); } }
        *self.net.lock().unwrap() = Net::default();
    }
    pub fn on_wake(&self, f: Box<dyn Fn() + Send + Sync>) { *self.wake.lock().unwrap() = Some(f); }
    fn wake(&self) { if let Some(f) = &*self.wake.lock().unwrap() { f(); } }
    fn os(&self) -> &dyn Platform { self.platform.get().unwrap().as_ref() }
    fn localsend_on(self: &Arc<Self>, port: u16) {
        let s = self.settings();
        let ls = (s.localsend && !s.safe).then(|| LocalSend::start(self.me.clone(), &s.name, port, Arc::new(Hook(Arc::downgrade(self)))).ok()).flatten().map(Arc::new);
        self.net.lock().unwrap().ls = ls;
    }

    // ---- налаштування
    pub fn settings(&self) -> Settings { let mut s = self.settings.lock().unwrap().clone(); s.safe |= self.forced.load(SeqCst); s }
    /// Правило компанії: захищений режим завжди.
    pub fn force(self: &Arc<Self>, on: bool) { if self.forced.swap(on, SeqCst) != on { self.localsend_on(localsend::PORT); self.visibility(); } }
    pub fn set(self: &Arc<Self>, s: Settings) {
        let old = std::mem::replace(&mut *self.settings.lock().unwrap(), s.clone());
        if old == s { return; }
        save(&self.dir.join("settings.json"), &s);
        self.apply_limit();
        self.visibility();
        if old.name != s.name {
            let n = self.net.lock().unwrap();
            if let Some(r) = &n.recv { r.rename(&s.name); }
            if let Some(d) = &n.disc { d.rename(&s.name); }
            if let Some(l) = &n.ls { l.rename(&s.name); }
        }
        if old.safe != s.safe { *self.open.lock().unwrap() = None; self.visibility(); }
        if (old.localsend, old.safe) != (s.localsend, s.safe) { self.localsend_on(localsend::PORT); }
    }
    fn apply_limit(&self) { let s = self.settings(); self.limit.per_sec.store(if s.limit { s.limit_mb.max(1) as u64 * 1_000_000 } else { 0 }, SeqCst); }

    // ---- видимість
    /// Скільки ще секунд нас видно всім.
    pub fn open_left(&self) -> u64 { self.open.lock().unwrap().map_or(0, |t| t.0.saturating_duration_since(Instant::now()).as_secs()) }
    /// Маячок: на цей час нас бачать усі поруч.
    pub fn open_for(&self, d: Duration) { self.open_as(d, true) }
    /// Показуємо код: у захищеному режимі ніхто, крім того, хто його прочитає, нас не помітить.
    pub fn open_code(&self, d: Duration) { let safe = self.settings().safe; self.open_as(d, !safe) }
    fn open_as(&self, d: Duration, all: bool) {
        *self.open.lock().unwrap() = (!d.is_zero()).then(|| (Instant::now() + d, all));
        // Старий код більше не діє: новий показ починається з нового слова.
        if d.is_zero() { self.invite.lock().unwrap().clear(); }
        self.visibility();
    }
    /// Маячок світить: нас видно всім.
    pub fn beacon(&self) -> bool { self.open.lock().unwrap().is_some_and(|t| t.1 && t.0 > Instant::now()) }
    pub fn see(&self) -> See {
        let s = self.settings();
        if self.beacon() { See { lan: 0, near: 0, vpn: s.see_vpn, hide: false, quiet: false } }
        else if s.safe { See { lan: s.see_lan.max(1), near: s.see_near.max(1), vpn: s.see_vpn.max(1), hide: true, quiet: true } }
        else { See { lan: s.see_lan, near: s.see_near, vpn: s.see_vpn, hide: s.hide_name, quiet: false } }
    }
    /// Довірені з ключами пар. Ключ рахуємо, лише якщо і той пристрій уміє ним користуватись.
    fn friends(&self) -> Vec<Friend> { let t = now(); self.known.lock().unwrap().iter().filter(|k| k.good(t)).filter_map(|k| Some((DeviceId::parse(&k.id)?, k.secret.filter(|_| k.feats & guard::KNOCK != 0)))).collect() }
    /// Мітка для ефіру: там місця лише на одну, тож по черзі для кожного знайомого.
    pub fn air_tag(&self) -> [u8; 16] {
        let (f, safe, h) = (self.friends(), self.settings().safe, near::hour());
        let mut v: Vec<_> = f.iter().filter_map(|f| f.1).take(10).map(|k| guard::tag(&k, &self.me.id, h)).collect();
        if !safe && f.iter().any(|f| f.1.is_none()) { v.push(near::tag(&self.me.id, h)); }
        // Нема кому: випадкова, щоб не видати, що знайомих немає.
        if v.is_empty() { return wire::random()[..16].try_into().unwrap(); }
        v[(now() / 2) as usize % v.len()]
    }
    /// Хто з довірених каже цю мітку.
    pub fn whose(&self, t: &[u8]) -> Option<DeviceId> { whose(t, &self.friends()) }
    pub fn trusted_ids(&self) -> Vec<DeviceId> { let t = now(); self.known.lock().unwrap().iter().filter(|k| k.good(t)).filter_map(|k| DeviceId::parse(&k.id)).collect() }
    pub fn known(&self, id: DeviceId) -> Option<Known> { let s = id.to_string(); self.known.lock().unwrap().iter().find(|k| k.id == s).cloned() }
    pub fn metered(&self) -> bool { self.os().metered() }
    fn visibility(&self) {
        let (s, f) = (self.see(), self.friends());
        *self.me.knocks.lock().unwrap() = f.iter().filter_map(|f| Some((f.0, f.1?))).collect();
        if let Some(d) = &self.net.lock().unwrap().disc { d.show(s, f); }
    }

    // ---- знайомство
    pub fn meeting(&self) -> Option<Meeting> { self.meeting.lock().unwrap().clone() }
    fn meet(&self, uid: u64, s: Pair) { if let Some(m) = self.meeting.lock().unwrap().as_mut().filter(|m| m.uid == uid) { m.state = s; } self.wake(); }
    /// Відповідь людини: «збігається», «погоджуюсь» або закрити вікно.
    pub fn meeting_answer(&self, ok: bool) {
        let mut g = self.meeting.lock().unwrap();
        let Some(m) = g.as_mut() else { return };
        m.answer = Some(ok);
        if !ok || matches!(m.state, Pair::Done | Pair::Failed(_)) { *g = None; }
    }
    fn begin_meeting(&self, id: DeviceId, name: &str, state: Pair, ours: bool) -> Option<u64> {
        let mut g = self.meeting.lock().unwrap();
        // Одне знайомство водночас; закінчене поступається новому, а виклик у точку доступу переходить у звіряння коду.
        // Обидва натиснули водночас: веде той, чий id менший, а другий поступається його виклику.
        let yield_ = !ours && g.as_ref().is_some_and(|m| m.ours && m.id == id && self.me.id.0 > id.0);
        if !yield_ && g.as_ref().is_some_and(|m| !matches!(m.state, Pair::Done | Pair::Failed(_)) && !((m.id == id || m.id.0 == [0; 32]) && matches!(m.state, Pair::Joining))) { return None; }
        let uid = self.uid.fetch_add(1, SeqCst);
        *g = Some(Meeting { uid, id, name: name.into(), state, answer: None, ours });
        drop(g);
        self.events.lock().unwrap().push(Event::Request);
        self.wake();
        Some(uid)
    }
    /// Чекає на відповідь людини.
    fn ask_meeting(&self, uid: u64, alive: &dyn Fn() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(150);
        while Instant::now() < end && !self.stop.load(SeqCst) && alive() {
            match self.meeting.lock().unwrap().as_ref().filter(|m| m.uid == uid) { None => return false, Some(m) => if let Some(a) = m.answer { return a; } }
            std::thread::sleep(Duration::from_millis(150));
        }
        false
    }
    /// «З'єднатися»: знайти шлях, показати код, після двох «збігається» довіряти.
    /// false: пристрій уже зник або зараз триває інше знайомство.
    pub fn pair(self: &Arc<Self>, id: DeviceId) -> bool {
        let Some(d) = self.device(id) else { return false };
        let Some(uid) = self.begin_meeting(id, &d.name, Pair::Finding, true) else { return false };
        let e = self.clone();
        std::thread::spawn(move || {
            let ask = |n: &str, c: &str| {
                if let Some(m) = e.meeting.lock().unwrap().as_mut().filter(|m| m.uid == uid) { if n != "khort" { m.name = names::plain(n, 60); } }
                e.meet(uid, Pair::Code(c.into()));
                let ok = e.ask_meeting(uid, &|| true);
                if ok { e.meet(uid, Pair::Waiting); }
                ok
            };
            let r = send::pair(&e.me, &e.route(id), id, &e.settings().name, &ask);
            match r {
                Ok(Some((k, f))) => { let n = e.meeting().map_or(d.name.clone(), |m| m.name); e.befriend(id, &n, k, f); e.meet(uid, Pair::Done); }
                Ok(None) => e.meet(uid, Pair::Failed("на іншому пристрої не підтвердили код".into())),
                Err(SendError::Version) => e.meet(uid, Pair::Failed(SendError::Version.to_string())),
                Err(_) => e.meet(uid, Pair::Failed("не вдалося з'єднатися".into())),
            }
        });
        true
    }
    /// Покликати довіреного, якого не видно, у власну точку доступу. true: він відгукнувся.
    pub fn call(self: &Arc<Self>, id: DeviceId) -> bool { !self.route(id).is_empty() }
    /// Після трьох відмов п'ять хвилин мовчимо: незнайомець не має засипати вікнами чи підбирати код.
    fn pest(&self, ip: IpAddr) -> bool { let mut g = self.refused.lock().unwrap(); g.retain(|_, r| r.1.elapsed() < Duration::from_secs(300)); g.get(&ip).is_some_and(|r| r.0 >= 3) }
    fn refuse(&self, ip: IpAddr) { let mut g = self.refused.lock().unwrap(); if g.len() < 1024 { let r = g.entry(ip).or_insert((0, Instant::now())); r.0 += 1; r.1 = Instant::now(); } }
    /// Довіряємо. Новий пристрій спершу завжди питає: приймати без запиту людина вмикає сама.
    fn trust(&self, id: DeviceId, name: &str) {
        let s = self.settings();
        let until = match (s.safe, self.term.load(SeqCst)) { (true, 1) => now() + 7 * 86400, (true, 2) => now() + 86400, _ => 0 };
        self.edit(id, name, |k| { if !k.trusted { k.ask = true; } k.trusted = true; k.until = until; if name != "khort" || k.name.is_empty() { k.name = name.into(); } });
        self.cards.lock().unwrap().remove(&id);
        self.visibility();
    }
    /// Знайомство завершено на обох: зберігаємо спільний ключ пари.
    fn befriend(&self, id: DeviceId, name: &str, key: [u8; 32], feats: u32) {
        self.edit(id, name, |k| { k.old = k.secret; k.secret = Some(key); k.feats = feats; });
        self.trust(id, name);
        // Познайомились: маячок і код більше не потрібні.
        if self.settings().safe { self.open_for(Duration::ZERO); }
    }
    /// Строк довіри минув: пристрій зникає, наче його забули.
    fn expire(&self) {
        let t = now();
        let v: Vec<_> = self.known.lock().unwrap().iter().filter(|k| k.trusted && !k.good(t)).filter_map(|k| DeviceId::parse(&k.id)).collect();
        for id in v { self.forget(id); }
        if self.settings().vanish == 1 { self.prune(|m| (!m.out || m.ok) && !m.todo && m.time + 86400 <= t); }
    }
    /// Нас кличе точка доступу. true: можна під'єднуватись. Довірений зі спільним секретом заходить без запиту.
    pub fn called(&self, c: &near::Call, name: &str) -> bool {
        let s = self.settings();
        if c.sure && s.auto_join { return true; }
        if !s.near || (!c.sure && self.see().near != 0) { return false; }
        let id = c.from.unwrap_or(DeviceId([0; 32]));
        let Some(uid) = self.begin_meeting(id, name, Pair::Called, false) else { return false };
        let ok = self.ask_meeting(uid, &|| true);
        if ok { self.meet(uid, Pair::Joining); } else { let mut g = self.meeting.lock().unwrap(); if g.as_ref().is_some_and(|m| m.uid == uid) { *g = None; } }
        ok
    }
    pub fn call_failed(&self) { if let Some(u) = self.meeting().filter(|m| m.state == Pair::Joining).map(|m| m.uid) { self.meet(u, Pair::Failed("не вдалося з'єднатися".into())); } }
    fn card(&self) -> wire::Card { wire::Card { far: if self.settings().see_vpn < 2 { far().into_iter().map(|i| SocketAddr::new(i, PORT)).collect() } else { vec![] }, bt: self.os().bt_mac(), half: wire::random(), ok: true, keep: Default::default(), feats: guard::FEATS } }
    fn learn(&self, id: DeviceId, theirs: &wire::Card, secret: [u8; 32]) {
        if !theirs.ok { return; }
        // Лише справжні адреси VPN: чужа підказка не має змусити стукати деінде.
        self.edit(id, "", |k| { k.far = theirs.far.iter().filter(|a| !a.ip().is_loopback() && !a.ip().is_multicast()).take(4).copied().collect(); if theirs.bt != 0 { k.bt = theirs.bt; } if theirs.feats & guard::KNOCK == 0 && k.feats & guard::KNOCK == 0 { k.secret = Some(secret); } });
    }
    /// Відпустити точку доступу, коли нею ніхто не користується.
    fn hang(&self) {
        let mut g = self.called.lock().unwrap();
        if g.is_none() { return; }
        let used = self.transfers.lock().unwrap().iter().any(|t| t.live() && t.state != State::Paused) || self.meeting.lock().unwrap().as_ref().is_some_and(|m| !matches!(m.state, Pair::Done | Pair::Failed(_)));
        if used { *g = Some(Instant::now()); } else if g.unwrap().elapsed() > Duration::from_secs(20) { *g = None; drop(g); self.os().hang(); }
    }

    // ---- пристрої
    pub fn devices(&self) -> Vec<Device> {
        let mut m: HashMap<DeviceId, Device> = HashMap::new();
        for k in self.known.lock().unwrap().iter() {
            let Some(id) = DeviceId::parse(&k.id) else { continue };
            m.insert(id, Device { id, kind: k.kind.clone(), auto: k.trusted && !k.ask, until: k.until, unread: 0, last: k.last, name: if k.alias.is_empty() { k.name.clone() } else { k.alias.clone() }, trusted: k.trusted, fav: k.fav, group: k.group.clone(), mac: k.mac.clone(), speed: k.speed, addrs: vec![], via: None, localsend: false });
        }
        let blank = |id, name: &str| Device { id, kind: String::new(), auto: false, until: 0, unread: 0, last: 0, name: name.into(), trusted: false, fav: false, group: String::new(), mac: String::new(), speed: 0, addrs: vec![], via: None, localsend: false };
        let path = self.settings().path;
        let (found, peers) = { let n = self.net.lock().unwrap(); (n.disc.as_ref().map(|d| d.list()).unwrap_or_default(), n.ls.as_ref().map(|l| l.list()).unwrap_or_default()) };
        for f in found {
            // Щойно забутий довірений: його оголошення ще живе, але без назви він нікому нічого не скаже.
            if f.name.is_empty() && !m.contains_key(&f.id) { continue; }
            let d = m.entry(f.id).or_insert_with(|| blank(f.id, &f.name));
            // Назву довіреного з оголошення не беремо: оголошення може підробити будь-хто.
            if !d.trusted && !f.name.is_empty() && self.known(f.id).is_none_or(|k| k.alias.is_empty()) { d.name = f.name; }
            if !f.kind.is_empty() { d.kind = f.kind; }
            d.addrs.extend(f.addrs.iter().map(|a| a.0));
        }
        for (id, (name, a, _)) in self.manual.lock().unwrap().iter() { m.entry(*id).or_insert_with(|| blank(*id, name)).addrs.push(*a); }
        for d in m.values_mut() {
            d.addrs.retain(|a| match path { 1 => matches!(channel(a), Channel::Lan | Channel::Wifi), 2 => channel(a) == Channel::Cable, _ => true });
            d.addrs = rank(std::mem::take(&mut d.addrs));
            d.via = d.addrs.first().map(channel);
        }
        if path == 0 {
            for (id, name, via) in self.os().near() {
                let d = m.entry(id).or_insert_with(|| blank(id, &name));
                if d.via.is_none() { d.via = Some(via); }
            }
            for p in peers { m.insert(p.id, Device { addrs: vec![p.addr], via: Some(channel(&p.addr)), localsend: true, ..blank(p.id, &p.info.alias) }); }
        }
        { let c = self.chats.lock().unwrap(); for d in m.values_mut() { d.unread = c.get(&d.id.to_string()).map_or(0, |v| v.iter().filter(|m| !m.out && !m.ok).count()); } }
        let mut v: Vec<_> = m.into_values().collect();
        v.sort_by(|a, b| (!a.online(), !a.fav, !a.trusted, a.name.to_lowercase(), a.id.0).cmp(&(!b.online(), !b.fav, !b.trusted, b.name.to_lowercase(), b.id.0)));
        v
    }
    /// Чи доходить: ми до нього і він до нас. Для кожного з довірених.
    pub fn check(&self, id: DeviceId) -> Check {
        let Some(d) = self.device(id) else { return Check::default() };
        let addrs: Vec<_> = d.addrs.iter().filter(|a| !a.ip().is_loopback()).copied().collect();
        if addrs.is_empty() { return Check { seen: d.online(), ..Default::default() }; }
        match send::back(&self.me, &addrs, id, self.port()) {
            Ok((back, a, took)) => { if back.is_some() { *self.inbound.lock().unwrap() = back; } Check { seen: true, out: true, back, via: Some(channel(&a)), ms: took.as_millis() as u64 } }
            Err(_) => Check { seen: true, ..Default::default() },
        }
    }
    /// Обмін через браузер. files порожній: лише прийняти.
    pub fn web(self: &Arc<Self>, files: &[PathBuf], english: bool) -> Result<crate::web::Web, String> {
        let s = self.settings();
        if s.safe { return Err("У захищеному режимі браузер не працює".into()); }
        let w = Arc::downgrade(self);
        crate::web::Web::start(files, s.dest.clone(), &s.name, english, Box::new(move |p| {
            let Some(e) = w.upgrade() else { return };
            let (what, z) = (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), p.metadata().map_or(0, |m| m.len()));
            e.log(Record { time: now(), out: false, what: what.clone(), id: String::new(), name: "\u{2}web".into(), via: None, bytes: z, done: z, state: State::Done, why: String::new(), paths: vec![p.clone()], again: vec![], text: None });
            e.events.lock().unwrap().push(Event::Received { from: "\u{2}web".into(), what, paths: vec![p], trusted: false });
            e.wake();
        })).map_err(|e| format!("не вдалося відкрити сторінку: {e}"))
    }
    /// Нове з папки, що надсилає сама.
    fn feed(self: &Arc<Self>) {
        let s = self.settings();
        let (Some(id), false) = (DeviceId::parse(&s.auto_to), s.auto_dir.as_os_str().is_empty()) else { return };
        // Отримане з тієї самої папки пішло б колом.
        if !self.is_trusted(id) || s.dest.starts_with(&s.auto_dir) && s.dest == s.auto_dir { return; }
        let p = self.dir.join("watch.json");
        let mut g = self.watch.lock().unwrap();
        let w = g.get_or_insert_with(|| load_kept(&p));
        let was = (w.dir.clone(), w.files.len());
        let Ok(v) = w.look(&s.auto_dir) else { return };
        if !v.is_empty() || was != (w.dir.clone(), w.files.len()) { keep(&p, &*w); }
        drop(g);
        if !v.is_empty() { self.send(&[id], Payload::Files(v)); }
    }
    pub fn device(&self, id: DeviceId) -> Option<Device> { self.devices().into_iter().find(|d| d.id == id) }
    /// Обійти всю мережу й спитати кожну адресу.
    pub fn search(&self) { if let Some(d) = &self.net.lock().unwrap().disc { d.search(); } }
    pub fn searching(&self) -> Option<f32> { self.net.lock().unwrap().disc.as_ref().and_then(|d| d.searching()) }
    /// Порт був зайнятий або мережі не було: пробуємо знову, щоб не довелося перезапускати програму.
    fn mend(self: &Arc<Self>) {
        let nm = self.settings().name;
        {
            let mut n = self.net.lock().unwrap();
            if n.recv.is_some() && n.disc.is_some() { return; }
            if n.recv.is_none() {
                let Ok(r) = Receiver::start(self.me.clone(), ([0, 0, 0, 0], self.port).into(), &nm, Arc::new(Hook(Arc::downgrade(self)))) else { return };
                n.recv = Some(r);
                n.disc = None;
            }
            let tcp = n.recv.as_ref().map_or(0, |r| r.addr.port());
            let Ok(d) = Discovery::start(self.me.id, &nm, tcp, PORT) else { return };
            n.disc = Some(d);
        }
        *self.trouble.lock().unwrap() = None;
        self.visibility();
        self.wake();
    }
    /// Змінилася мережа телефона: старий сокет прив'язано до попередньої.
    pub fn renew(&self) {
        let nm = self.settings().name;
        {
            let mut n = self.net.lock().unwrap();
            let tcp = n.recv.as_ref().map_or(0, |r| r.addr.port());
            n.disc = None;
            if let Ok(d) = Discovery::start(self.me.id, &nm, tcp, PORT) { n.disc = Some(d); }
        }
        self.visibility();
    }
    pub fn refresh(&self) {
        let n = self.net.lock().unwrap();
        if let Some(d) = &n.disc { d.refresh(); }
        if let Some(l) = &n.ls { l.refresh(); }
    }
    /// Змінити збережене про пристрій. Створює запис, якщо його немає.
    pub fn edit(&self, id: DeviceId, name: &str, f: impl FnOnce(&mut Known)) {
        let mut g = self.known.lock().unwrap();
        let key = id.to_string();
        let i = g.iter().position(|k| k.id == key).unwrap_or_else(|| { g.push(Known { id: key, name: name.into(), ..Default::default() }); g.len() - 1 });
        f(&mut g[i]);
        keep(&self.dir.join("devices.json"), &*g);
    }
    /// Дозволити чи заборонити програмі говорити з цим ПК. Заборона діє одразу, навіть посеред роботи.
    pub fn allow_app(&self, id: DeviceId, name: &str, app: &str, on: bool) { self.edit(id, name, |k| { k.apps.retain(|a| a != app); if on { k.apps.push(app.into()); } }); }
    pub fn app_ok(&self, id: DeviceId, app: &str) -> bool { let (s, t) = (id.to_string(), now()); self.known.lock().unwrap().iter().any(|k| k.id == s && k.good(t) && k.apps.iter().any(|a| a == app)) }
    /// Канал до програми на іншому ПК. Мережу тут не будуємо: працює лише з тим, кого вже видно.
    pub fn app_open(&self, id: DeviceId, app: &str) -> Result<recv::AppCall, String> {
        if !self.app_ok(id, app) { return Err("у Хорті цій програмі ще не дозволено говорити з цим ПК".into()); }
        let a = self.device(id).map(|d| d.addrs).unwrap_or_default(); if a.is_empty() { return Err("того ПК зараз не видно".into()); }
        send::app(&self.me, &a, id, app)
    }
    /// Хто віддає канал самій програмі на цьому ПК.
    pub fn on_app(&self, f: AppDoor) { *self.apps.lock().unwrap() = Some(f); }
    pub fn forget(&self, id: DeviceId) {
        // Доступ зникає одразу, навіть посеред передачі.
        let live: Vec<_> = self.transfers.lock().unwrap().iter().filter(|t| t.id == id && t.live()).map(|t| t.uid).collect();
        for u in live { self.cancel(u); }
        for q in self.requests.lock().unwrap().iter().filter(|q| q.from == id) { let _ = q.reply.send(Reply::No); }
        { let mut c = self.chats.lock().unwrap(); if c.remove(&id.to_string()).is_some() { self.save_chats(&c); } }
        let mut g = self.known.lock().unwrap();
        g.retain(|k| k.id != id.to_string());
        keep(&self.dir.join("devices.json"), &*g);
        drop(g);
        self.manual.lock().unwrap().remove(&id);
        self.cards.lock().unwrap().remove(&id);
        // Забутому не надсилаємо й того, що чекало в черзі.
        { let mut q = self.queue.lock().unwrap(); q.retain(|x| x.fly || x.id != id.to_string()); self.save_queue(&q); }
        self.visibility();
    }
    fn is_trusted(&self, id: DeviceId) -> bool { let (s, t) = (id.to_string(), now()); self.known.lock().unwrap().iter().any(|k| k.good(t) && k.id == s) }
    /// Додати за IP: під'єднується, дізнається справжній id.
    pub fn add_ip(&self, text: &str) -> Result<DeviceId, String> {
        let t = text.trim();
        let a = t.parse::<SocketAddr>().or_else(|_| t.parse::<IpAddr>().map(|i| SocketAddr::new(i, PORT))).map_err(|_| "Це не схоже на IP-адресу".to_string())?;
        let id = self.who(a).ok_or("За цією адресою khort не відповідає")?;
        if id == self.me.id { return Err("Це адреса цього самого пристрою".into()); }
        self.manual.lock().unwrap().insert(id, (t.into(), a, Instant::now()));
        self.edit(id, t, |k| k.addr = Some(a));
        Ok(id)
    }
    /// Те, що показує QR-код і NFC: хто ми, де нас шукати й разове слово, з яким знайомляться без цифр.
    pub fn link(&self) -> String {
        let port = self.net.lock().unwrap().recv.as_ref().map_or(PORT, |r| r.addr.port());
        // Першою та адреса, через яку йде мережа: на ПК бувають ще віртуальні адаптери. Мобільний інтернет не потрібен.
        let main = std::net::UdpSocket::bind("0.0.0.0:0").and_then(|s| { s.connect("192.0.2.1:9")?; s.local_addr() }).map(|a| a.ip()).ok();
        let mut v: Vec<_> = addresses().into_iter().filter(|a| !["rmnet", "ccmni", "pdp"].iter().any(|p| a.0.starts_with(p))).map(|a| a.1).collect();
        v.sort_by_key(|a| (Some(*a) != main, !matches!(a, IpAddr::V4(i) if i.is_private())));
        let v: Vec<_> = v.into_iter().take(6).map(|a| format!("{a}:{port}")).collect();
        let mut w = self.invite.lock().unwrap();
        if w.is_empty() { *w = wire::random()[..16].iter().map(|b| format!("{b:02x}")).collect(); }
        let bt = match self.os().bt_mac() { 0 => String::new(), m => format!("b={m:012x}&") };
        format!("khort://add?v=2&i={}&k={}&{bt}a={}", self.me.id, *w, v.join(","))
    }
    /// Додати за QR-кодом або NFC. Відповісти має саме той пристрій, чий код показано.
    /// true: уже довіряємо одне одному; false: треба ще звірити цифри.
    pub fn add_link(&self, text: &str) -> Result<(DeviceId, bool), String> {
        let bad = || "Це не код khort".to_string();
        let q = text.trim().strip_prefix("khort://add?").ok_or_else(bad)?;
        let get = |k: &str| q.split('&').find_map(|p| p.strip_prefix(k)).unwrap_or_default();
        let id = DeviceId::parse(get("i=")).ok_or_else(bad)?;
        if id == self.me.id { return Err("Це код цього самого пристрою".into()); }
        let v: Vec<SocketAddr> = get("a=").split(',').filter_map(|a| a.parse().ok()).take(8).collect();
        let bt = u64::from_str_radix(get("b="), 16).unwrap_or(0) & 0xffff_ffff_ffff;
        let my = self.settings().name;
        let go = |v: &[SocketAddr]| if get("k=").is_empty() { send::reach(&self.me, v, Some(id)).map(|r| (None, r.2)) } else { send::touch(&self.me, v, id, &my, get("k="), get("v=") == "2") };
        // Немає спільної мережі: телефон дзвонить ПК через Bluetooth.
        let (got, a) = go(&v).or_else(|x| match (bt != 0).then(|| self.os().bluetooth_at(bt)).flatten() { Some(a) => go(&[a]), None => Err(x) }).map_err(|_| if bt != 0 { "Пристрій не відповідає. Увімкніть Bluetooth на обох або під'єднайте їх до однієї мережі Wi-Fi" } else { "Пристрій не відповідає. Перевірте, що обидва в одній мережі Wi-Fi" }.to_string())?;
        // Міст Bluetooth тимчасовий: його адреса на потім не годиться.
        if discovery::is_bluetooth(&a) { self.edit(id, "khort", |k| k.bt = bt); } else {
            self.manual.lock().unwrap().insert(id, ("khort".into(), a, Instant::now()));
            self.edit(id, "khort", |k| { k.addr = Some(a); if bt != 0 { k.bt = bt; } });
        }
        let Some((n, key)) = got else { return Ok((id, self.is_trusted(id))) };
        let n = names::plain(&n, 60);
        self.befriend(id, &n, key, if get("v=") == "2" { guard::KNOCK | guard::CHAT } else { 0 });
        self.begin_meeting(id, &n, Pair::Done, true);
        Ok((id, true))
    }
    pub fn port(&self) -> u16 { self.net.lock().unwrap().recv.as_ref().map_or(PORT, |r| r.addr.port()) }
    pub fn name_at(&self, a: SocketAddr, id: DeviceId) -> Option<String> { send::name(&self.me, a, id).map(|n| names::plain(&n, 60)).filter(|n| !n.is_empty()) }
    /// Хто відповідає за цією адресою.
    pub fn who(&self, a: SocketAddr) -> Option<DeviceId> {
        if let Ok(r) = send::reach(&self.me, &[a], None) { return Some(r.1); }
        // Захищений пристрій незнайомцю не відповідає. Може, це хтось із довірених: стукаємо ключем кожного.
        let v: Vec<_> = self.friends().into_iter().filter(|f| f.1.is_some()).map(|f| f.0).collect();
        v.chunks(8).find_map(|v| std::thread::scope(|s| {
            let t: Vec<_> = v.iter().map(|id| s.spawn(move || send::knock_only(&self.me, a, *id))).collect();
            t.into_iter().filter_map(|t| t.join().ok().flatten()).next()
        }))
    }
    /// Запам'ятати MAC і адресу довірених, щоб потім розбудити. Заодно перевірити додані за IP.
    fn remember(&self) {
        let asked = *self.asked.lock().unwrap();
        for d in self.devices().into_iter().filter(|d| d.trusted) {
            if d.online() && now().saturating_sub(d.last) > 60 { self.edit(d.id, "", |k| { k.last = now(); if !d.kind.is_empty() { k.kind = d.kind.clone(); } }); }
            // Обмін адресами починає той, чий id менший: інакше секрети могли б розійтись.
            if !d.addrs.is_empty() && self.me.id.0 < d.id.0 && self.cards.lock().unwrap().get(&d.id).is_none_or(|t| t.elapsed() > Duration::from_secs(600)) {
                self.cards.lock().unwrap().insert(d.id, Instant::now());
                let mut mine = self.card();
                let had = self.known(d.id).and_then(|k| k.secret);
                if let Some(k) = &had { mine.keep = guard::print(k); }
                if let Ok((c, fresh)) = send::card(&self.me, &d.addrs, d.id, &mine) {
                    self.learn(d.id, &c, mix(&mine.half, &c.half));
                    // Ключ міняємо, лише коли той бік підтвердив, що взяв саме його.
                    if c.feats & guard::KNOCK != 0 { self.edit(d.id, "", |k| { k.feats = c.feats; if c.keep == guard::print(&fresh) { k.old = k.secret; k.secret = Some(fresh); } }); self.visibility(); }
                }
            }
            // Раз на десять хвилин питаємо когось, чи пускає нас наш брандмауер.
            if d.online() && self.known(d.id).is_some_and(|k| k.feats & guard::BACK != 0) && asked.is_none_or(|t| t.elapsed() > Duration::from_secs(600)) { *self.asked.lock().unwrap() = Some(Instant::now()); self.check(d.id); }
            let Some(a) = d.addrs.iter().find(|a| matches!(channel(a), Channel::Lan | Channel::Wifi | Channel::Cable)) else { continue };
            if let Some(m) = self.os().mac(a.ip()).filter(|m| *m != d.mac) { self.edit(d.id, &d.name, |k| { k.mac = m; k.addr = Some(*a); }); }
        }
        let known: Vec<_> = self.known.lock().unwrap().iter().filter_map(|k| { let id = DeviceId::parse(&k.id)?; let v: Vec<_> = k.addr.into_iter().chain(k.far.iter().copied()).collect(); (!v.is_empty()).then(|| (id, k.name.clone(), v)) }).collect();
        for (id, name, v) in known {
            let seen = self.net.lock().unwrap().disc.as_ref().is_some_and(|d| d.list().iter().any(|f| f.id == id));
            if seen { self.manual.lock().unwrap().remove(&id); continue; }
            let ok = send::reach(&self.me, &v, Some(id)).map(|r| r.2);
            let mut g = self.manual.lock().unwrap();
            if let Ok(a) = ok { g.insert(id, (name, a, Instant::now())); } else { g.remove(&id); }
        }
    }
    pub fn wake_up(&self, id: DeviceId) -> bool {
        let Some(m) = self.device(id).and_then(|d| magic(&d.mac)) else { return false };
        let mut ok = false;
        for i in if_addrs::get_if_addrs().unwrap_or_default() {
            let if_addrs::IfAddr::V4(a) = i.addr else { continue };
            let (Some(b), Ok(s)) = (a.broadcast, std::net::UdpSocket::bind((a.ip, 0))) else { continue };
            let _ = s.set_broadcast(true);
            for p in [9, 7] { ok |= s.send_to(&m, (b, p)).is_ok(); }
        }
        ok
    }
    pub fn speed_test(&self, id: DeviceId) -> Result<u64, String> {
        let d = self.device(id).ok_or("Пристрій не в мережі")?;
        if d.localsend { return Err("Тест працює лише між двома khort".into()); }
        let r = send::speed(&self.me, &self.route(id), id, 4).map_err(|e| e.to_string())?;
        self.edit(id, &d.name, |k| k.speed = r);
        Ok(r)
    }

    // ---- надсилання
    fn route(&self, id: DeviceId) -> Vec<SocketAddr> {
        let v = self.device(id).map(|d| d.addrs).unwrap_or_default();
        let s = self.settings();
        if !v.is_empty() || s.path != 0 { return v; }
        if s.bt { if let Some(a) = self.os().bluetooth(id) { return vec![a]; } }
        // Ні мережі, ні Bluetooth: кличемо у власну точку доступу.
        if !s.near_wifi { return v; }
        let live = |a: &DeviceId| self.device(*a).map(|d| d.addrs).unwrap_or_default();
        let secret = self.known(id).filter(|k| k.trusted).and_then(|k| k.secret);
        if !self.os().call(id, secret) { return v; }
        *self.called.lock().unwrap() = Some(Instant::now());
        let end = Instant::now() + Duration::from_secs(if secret.is_some() { 60 } else { 150 });
        while Instant::now() < end && !self.stop.load(SeqCst) {
            let v = live(&id);
            if !v.is_empty() { return v; }
            std::thread::sleep(Duration::from_millis(400));
        }
        vec![]
    }
    pub fn send(self: &Arc<Self>, to: &[DeviceId], what: Payload) -> Vec<u64> {
        to.iter().filter_map(|id| {
            let d = self.device(*id)?;
            // Захищений режим: незнайомому не йде нічого.
            if self.settings().safe && !d.trusted { return None; }
            let uid = self.uid.fetch_add(1, SeqCst);
            let fly = d.online();
            if !d.localsend {
                let mut q = self.queue.lock().unwrap();
                q.push(Queued { uid, id: id.to_string(), name: d.name.clone(), what: what.clone(), fly, next: None });
                self.save_queue(&q);
            }
            if fly { self.launch(uid, d, what.clone(), false); }
            Some(uid)
        }).collect()
    }
    /// Буфер обміну на диск не пишемо ніколи: там бувають паролі. Він чекає лише в пам'яті.
    fn save_queue(&self, q: &[Queued]) { keep(&self.dir.join("queue.json"), &q.iter().filter(|x| !matches!(x.what, Payload::Clip(_))).collect::<Vec<_>>()); }
    /// Черга для показу: номер, назва пристрою, що саме, id пристрою.
    pub fn queued(&self) -> Vec<(u64, String, String, String)> { self.queue.lock().unwrap().iter().filter(|q| !q.fly).map(|q| (q.uid, q.name.clone(), label(&q.what), q.id.clone())).collect() }
    pub fn unqueue(&self, uid: u64) { let mut q = self.queue.lock().unwrap(); q.retain(|x| x.uid != uid); self.save_queue(&q); }
    fn run_queue(self: &Arc<Self>) {
        if self.queue.lock().unwrap().iter().all(|q| q.fly) { return; }
        let on: Vec<_> = self.devices().into_iter().filter(|d| d.online() && !d.localsend).collect();
        let mut go = vec![];
        {
            let mut q = self.queue.lock().unwrap();
            for x in q.iter_mut().filter(|x| !x.fly && x.next.is_none_or(|t| t < Instant::now())) {
                if let Some(d) = on.iter().find(|d| d.id.to_string() == x.id) { x.fly = true; go.push((x.clone(), d.clone())); }
            }
        }
        for (q, d) in go { self.launch(q.uid, d, q.what, true); }
    }
    /// later: надсилання чекало в черзі, тож невдалий початок не помилка, а привід почекати ще.
    fn launch(self: &Arc<Self>, uid: u64, d: Device, what: Payload, later: bool) {
        let p = Arc::new(Progress::default());
        let again = if let Payload::Files(v) = &what { v.clone() } else { vec![] };
        let text = if let Payload::Text(t) = &what { Some(t.chars().take(10_000).collect()) } else { None };
        self.transfers.lock().unwrap().push(Transfer { uid, out: true, text, have: 0, fresh: false, hold: None, begun: Instant::now(), theirs: false, what: label(&what), id: d.id, name: d.name.clone(), code: String::new(), state: State::Waiting, why: String::new(), via: d.via, total: 0, done: 0, speed: 0.0, paths: vec![], ended: None, again, key: [0; 32], progress: Some(p.clone()), mark: (Instant::now(), 0) });
        self.wake();
        let e = self.clone();
        std::thread::spawn(move || {
            let r = if d.localsend {
                let ls = e.net.lock().unwrap().ls.clone();
                match ls.and_then(|l| l.list().into_iter().find(|p| p.id == d.id).map(|q| (l, q))) {
                    Some((l, q)) => l.send(&q, &what, &p, &e.limit),
                    None => Err(SendError::Io(io::Error::new(io::ErrorKind::HostUnreachable, "пристрій зник із мережі"))),
                }
            } else {
                let s = e.settings();
                let code = |n: &str, id: DeviceId, c: &str| {
                    let trusted = e.is_trusted(id);
                    // З'єднання вже перевірене ключем, тож тепер назві можна вірити.
                    if trusted { e.edit(id, n, |k| k.name = crate::names::plain(&n, 60)); }
                    if let Some(t) = e.transfers.lock().unwrap().iter_mut().find(|t| t.uid == uid) { if !trusted { t.code = c.into(); } }
                    e.wake();
                };
                let ap = || e.os().hotspot();
                send(&e.me, &|| e.route(d.id), &what, &SendOpts { my_name: &s.name, expect: Some(d.id), streams: 4, retries: 360, limit: &e.limit, ap: if s.ap { Some(&ap) } else { None }, on_code: &code }, &p)
            };
            // Програма закривається: передача лишилась у черзі й продовжиться наступного разу.
            if e.stop.load(SeqCst) { return; }
            if later && matches!(&r, Err(SendError::Io(x)) if x.kind() != io::ErrorKind::NotFound) && !p.cancel.load(SeqCst) {
                e.transfers.lock().unwrap().retain(|t| t.uid != uid);
                if let Some(q) = e.queue.lock().unwrap().iter_mut().find(|q| q.uid == uid) { q.fly = false; q.next = Some(Instant::now() + Duration::from_secs(30)); }
                return e.wake();
            }
            let (state, why) = match r {
                Ok(()) => (State::Done, String::new()),
                Err(SendError::Cancelled) => (State::Cancelled, String::new()),
                Err(x @ SendError::Rejected(_)) => (State::Rejected, x.to_string()),
                Err(x) => (State::Failed, x.to_string()),
            };
            e.end(uid, state, why, vec![]);
        });
    }
    /// Тека для знімків екрана з буфера: файл потрібен лише до кінця надсилання.
    pub fn shots(&self) -> PathBuf { self.dir.join("shots") }
    fn drop_shots(&self, v: &[PathBuf]) {
        let d = self.shots();
        for p in v.iter().filter(|p| p.parent() == Some(&d)) {
            let used = self.queue.lock().unwrap().iter().any(|q| matches!(&q.what, Payload::Files(f) if f.contains(p)));
            if !used { let _ = std::fs::remove_file(p); }
        }
    }
    /// «Пауза» й «Продовжити». Діє на обох боках: і коли надсилаємо, і коли отримуємо.
    pub fn pause(self: &Arc<Self>, uid: u64, on: bool) {
        let mut key = None;
        if let Some(t) = self.transfers.lock().unwrap().iter_mut().find(|t| t.uid == uid && t.can_pause()) {
            match &t.progress {
                Some(p) => p.pause.store(on, SeqCst),
                None => if t.hold.replace(on) != Some(on) { key = Some(t.key); t.state = if on { State::Paused } else { State::Broken }; t.speed = 0.0; t.why.clear(); }
            }
        }
        if let Some(k) = key {
            if let Some(r) = &self.net.lock().unwrap().recv { r.pause(k, on); }
            // Відправник за цей час міг зникнути: чекаємо на нього стільки ж, як після обриву.
            if !on { Self::linger(Arc::downgrade(self), uid, k); }
        }
        self.wake();
    }
    /// Обірвана отримана передача чекає на відправника пів години.
    fn linger(w: std::sync::Weak<Self>, u: u64, key: [u8; 32]) {
        std::thread::spawn(move || {
            for _ in 0..1900 {
                std::thread::sleep(Duration::from_secs(1));
                let Some(e) = w.upgrade() else { return };
                if !e.transfers.lock().unwrap().iter().any(|t| t.uid == u && t.state == State::Broken) { return; }
            }
            if let Some(e) = w.upgrade() { if e.find(key) == Some(u) { e.end(u, State::Failed, "зв'язок обірвався".into(), vec![]); } }
        });
    }
    pub fn cancel(&self, uid: u64) {
        let (p, key) = { let g = self.transfers.lock().unwrap(); let Some(t) = g.iter().find(|t| t.uid == uid) else { return }; (t.progress.clone(), t.key) };
        match p {
            Some(p) => p.cancel.store(true, SeqCst),
            None => {
                let ls = { let n = self.net.lock().unwrap(); if let Some(r) = &n.recv { r.cancel(key); } n.ls.clone() };
                if let Some(l) = ls { l.cancel(key); }
                self.end(uid, State::Cancelled, String::new(), vec![]);
            }
        }
    }
    fn end(&self, uid: u64, state: State, why: String, paths: Vec<PathBuf>) {
        let sent;
        let rec = {
            let mut g = self.transfers.lock().unwrap();
            let Some(t) = g.iter_mut().find(|t| t.uid == uid && t.ended.is_none()) else { return };
            sent = t.again.clone();
            t.pull();
            t.state = state;
            t.why = why.clone();
            t.paths = paths.clone();
            t.ended = Some(Instant::now());
            Record { text: t.text.clone().filter(|_| state != State::Done), time: now(), out: t.out, what: t.what.clone(), id: t.id.to_string(), name: t.name.clone(), via: t.via, bytes: t.total, done: t.done, state, why: why.clone(), paths: paths.clone(), again: if state == State::Done { vec![] } else { t.again.clone() } }
        };
        let ev = match state {
            State::Done if rec.out => Some(Event::Sent { to: rec.name.clone(), what: rec.what.clone() }),
            State::Done => Some(Event::Received { from: rec.name.clone(), what: rec.what.clone(), paths, trusted: DeviceId::parse(&rec.id).is_some_and(|i| self.is_trusted(i)) }),
            State::Failed | State::Rejected => Some(Event::Failed { name: rec.name.clone(), what: rec.what.clone(), why, out: rec.out }),
            _ => None,
        };
        if rec.out { self.unqueue(uid); }
        if let (State::Done, Some(id), false) = (state, DeviceId::parse(&rec.id), rec.what.starts_with('\u{2}')) {
            // Файли теж частина розмови.
            if self.is_trusted(id) { self.note(id, Msg { file: Some(if rec.out { sent.clone() } else { rec.paths.clone() }), ..Msg::new(fresh_id(), rec.out, rec.what.clone(), true) }); }
            if rec.out { self.drop_shots(&sent); }
        }
        self.log(rec);
        if let Some(ev) = ev { self.events.lock().unwrap().push(ev); }
        self.wake();
    }
    fn log(&self, r: Record) {
        let mut h = self.history.lock().unwrap();
        h.insert(0, r);
        h.truncate(1000);
        keep(&self.dir.join("history.json"), &*h);
    }
    pub fn history(&self) -> Vec<Record> { self.history.lock().unwrap().clone() }
    pub fn clear_history(&self) { let mut h = self.history.lock().unwrap(); h.clear(); keep(&self.dir.join("history.json"), &*h); }
    /// «Докачати»: та сама передача ще раз, отримувач уже має частину.
    pub fn again(self: &Arc<Self>, r: &Record) -> Vec<u64> {
        let Some(id) = DeviceId::parse(&r.id) else { return vec![] };
        if !r.again.is_empty() { self.send(&[id], Payload::Files(r.again.clone())) } else if let (Some(t), true) = (&r.text, r.out) { self.send(&[id], Payload::Text(t.clone())) } else { vec![] }
    }

    // ---- чат
    pub fn chat(&self, id: DeviceId) -> Vec<Msg> { self.chats.lock().unwrap().get(&id.to_string()).map(|v| v.iter().filter(|m| !m.hid).cloned().collect()).unwrap_or_default() }
    fn save_chats(&self, c: &HashMap<String, Vec<Msg>>) { keep(&self.dir.join("chat.json"), c); }
    fn note(&self, id: DeviceId, m: Msg) { let mut c = self.chats.lock().unwrap(); let v = c.entry(id.to_string()).or_default(); v.push(m); let n = v.len().saturating_sub(500); v.drain(..n); self.save_chats(&c); }
    /// Написати довіреному. Вимкненому дійде, коли ввімкнеться.
    pub fn say(self: &Arc<Self>, id: DeviceId, text: &str) -> bool { self.say_to(id, text, None) }
    /// re: на яке повідомлення відповідаємо.
    pub fn say_to(self: &Arc<Self>, id: DeviceId, text: &str, re: Option<String>) -> bool {
        let t: String = text.trim().chars().take(10_000).collect();
        if t.is_empty() || !self.is_trusted(id) { return false; }
        self.note(id, Msg { re, ..Msg::new(fresh_id(), true, t, false) });
        self.nudge(id);
        true
    }
    /// Не чекати наступної спроби: є нове для цього пристрою.
    fn nudge(self: &Arc<Self>, id: DeviceId) { { let mut g = self.talks.lock().unwrap(); if g.get(&id).is_some_and(Option::is_some) { g.remove(&id); } } self.talk(); }
    /// Чи вміє той пристрій виправлення, видалення й відповіді.
    pub fn amends(&self, id: DeviceId) -> bool { self.known(id).is_some_and(|k| k.feats & guard::AMEND != 0) }
    /// Виправити власне повідомлення. На вимкненому пристрої зміниться, коли він з'явиться.
    pub fn amend(self: &Arc<Self>, id: DeviceId, msg: &str, text: &str) -> bool {
        let t: String = text.trim().chars().take(10_000).collect();
        if t.is_empty() { return false; }
        self.change(id, msg, |m| { if m.text != t { m.text = t; if m.ok || m.tried { m.edited = true; m.todo = true; } } })
    }
    /// Видалити власне повідомлення в обох. Те, що ще нікуди не йшло, просто зникає.
    pub fn erase(self: &Arc<Self>, id: DeviceId, msg: &str) -> bool { self.change(id, msg, |m| { m.text.clear(); m.re = None; m.gone = true; m.edited = false; m.todo = true; }) }
    fn change(self: &Arc<Self>, id: DeviceId, msg: &str, f: impl FnOnce(&mut Msg)) -> bool {
        {
            let mut c = self.chats.lock().unwrap();
            let Some(v) = c.get_mut(&id.to_string()) else { return false };
            let Some(m) = v.iter_mut().find(|m| m.id == msg && m.mine()) else { return false };
            f(m);
            if m.gone && !m.ok && !m.tried { v.retain(|m| m.id != msg); }
            self.save_chats(&c);
        }
        self.wake();
        self.nudge(id);
        true
    }
    /// Прибрати одне повідомлення лише тут. Недоставлене вже не піде.
    pub fn drop_msg(&self, id: DeviceId, msg: &str) {
        let mut c = self.chats.lock().unwrap();
        if let Some(v) = c.get_mut(&id.to_string()) { v.retain_mut(|m| if m.id != msg { true } else { m.hid = m.gone && m.todo; m.hid }); self.save_chats(&c); }
    }
    /// Прочитано все, що прийшло.
    pub fn read(&self, id: DeviceId) {
        let mut c = self.chats.lock().unwrap();
        let Some(v) = c.get_mut(&id.to_string()).filter(|v| v.iter().any(|m| !m.out && !m.ok)) else { return };
        for m in v.iter_mut().filter(|m| !m.out) { m.ok = true; }
        self.save_chats(&c);
    }
    pub fn clear_chat(&self, id: DeviceId) {
        let mut c = self.chats.lock().unwrap();
        // Видалене в обох, що ще не дійшло, пам'ятаємо далі: інакше в іншого воно лишилося б назавжди.
        if let Some(v) = c.get_mut(&id.to_string()) { v.retain_mut(|m| { m.hid = m.gone && m.todo; m.hid }); if v.is_empty() { c.remove(&id.to_string()); } self.save_chats(&c); }
    }
    /// Чат закрито. Якщо людина просила, листування зникає, крім того, що ще не дійшло.
    pub fn close_chat(&self, id: DeviceId) {
        let mut g = self.reading.lock().unwrap();
        if *g == Some(id) { *g = None; }
        drop(g);
        if self.settings().vanish != 2 { return; }
        let mut c = self.chats.lock().unwrap();
        if let Some(v) = c.get_mut(&id.to_string()) { v.retain(|m| !m.ok || m.todo); self.save_chats(&c); }
    }
    fn prune(&self, old: impl Fn(&Msg) -> bool) { let mut c = self.chats.lock().unwrap(); if !c.values().flatten().any(&old) { return; } for v in c.values_mut() { v.retain(|m| !old(m)); } c.retain(|_, v| !v.is_empty()); self.save_chats(&c); }
    /// Доставити те, що чекає. Для кожного пристрою один потік, щоб порядок не збився.
    fn talk(self: &Arc<Self>) {
        let want: Vec<_> = self.chats.lock().unwrap().iter().filter(|c| c.1.iter().any(Msg::waits)).filter_map(|c| DeviceId::parse(c.0)).collect();
        if want.is_empty() { return; }
        for d in self.devices().into_iter().filter(|d| d.online() && d.trusted && !d.localsend && want.contains(&d.id)) {
            { let mut g = self.talks.lock().unwrap(); if g.get(&d.id).is_some_and(|t| t.is_none_or(|t| t > Instant::now())) { continue; } g.insert(d.id, None); }
            let e = self.clone();
            std::thread::spawn(move || {
                let (mut wait, mut later) = (Some(Instant::now() + Duration::from_secs(8)), vec![]);
                loop {
                    let key = d.id.to_string();
                    let m = {
                        let mut c = e.chats.lock().unwrap();
                        let Some(m) = c.get_mut(&key).and_then(|v| v.iter_mut().find(|m| m.waits() && !(m.ok && later.contains(&m.id)))) else { if later.is_empty() { wait = None; } break };
                        let first = !m.tried && !m.ok;
                        m.tried = true;
                        let m = m.clone();
                        if first { e.save_chats(&c); }
                        m
                    };
                    if e.stop.load(SeqCst) || !e.is_trusted(d.id) { break; }
                    // Стара версія на тому боці: зміна чекатиме, доки її оновлять, а решта повідомлень іде далі.
                    if m.ok && !e.amends(d.id) { later.push(m.id); continue; }
                    if !e.deliver(d.id, &m) { break; }
                    let mut c = e.chats.lock().unwrap();
                    if let Some(v) = c.get_mut(&key) {
                        if let Some(x) = v.iter_mut().find(|x| x.id == m.id) {
                            // Поки доставляли, людина могла змінити його ще раз: тоді несемо й це.
                            x.todo = if m.ok { (x.gone, &x.text) != (m.gone, &m.text) } else { x.gone || x.text != m.text };
                            x.ok = true;
                        }
                        v.retain(|x| !x.hid || x.todo);
                    }
                    e.save_chats(&c);
                    drop(c);
                    e.wake();
                }
                let mut g = e.talks.lock().unwrap();
                match wait { Some(_) => { g.insert(d.id, wait); } None => { g.remove(&d.id); } }
            });
        }
    }
    fn deliver(&self, id: DeviceId, m: &Msg) -> bool {
        let (Some(k), route) = (bytes(&m.id), self.route(id)) else { return false };
        if m.ok { return send::word(&self.me, &route, id, k, if m.gone { wire::Act::Erase } else { wire::Act::Edit }, &m.text).unwrap_or(false); }
        let re = m.re.as_deref().and_then(bytes);
        if let (Some(re), true) = (re, self.amends(id)) { return send::word(&self.me, &route, id, k, wire::Act::Reply { re }, &m.text).unwrap_or(false); }
        if self.known(id).is_some_and(|k| k.feats & guard::CHAT != 0) { return send::say(&self.me, &route, id, k, &m.text).unwrap_or(false); }
        // Стара версія чату не знає: піде як звичайний текст.
        let (p, s) = (Progress::default(), self.settings());
        send::send(&self.me, &|| route.clone(), &Payload::Text(m.text.clone()), &SendOpts { my_name: &s.name, expect: Some(id), streams: 1, retries: 0, limit: &self.limit, ap: None, on_code: &|_, _, _| {} }, &p).is_ok()
    }
    /// Інший виправив чи видалив своє повідомлення. Чужих, тобто наших, він змінити не може.
    fn altered(&self, id: DeviceId, msg: &str, text: Option<&str>) -> bool {
        let mut c = self.chats.lock().unwrap();
        // Уже прибрали в себе: змінювати нічого, і хай більше не питає.
        let Some(m) = c.get_mut(&id.to_string()).and_then(|v| v.iter_mut().find(|m| !m.out && m.file.is_none() && !m.gone && m.id == msg)) else { return true };
        match text.map(clean) {
            Some(t) if t.trim().is_empty() => return true,
            Some(t) => { m.text = t; m.edited = true; }
            None => { m.text.clear(); m.re = None; m.gone = true; m.edited = false; m.ok = true; }
        }
        self.save_chats(&c);
        drop(c);
        self.wake();
        true
    }
    fn heard(&self, id: DeviceId, msg: String, text: &str, re: Option<String>) -> bool {
        if !self.settings().text { return false; }
        let t = clean(text);
        if t.trim().is_empty() || self.chat(id).iter().any(|m| m.id == msg) { return true; }
        let open = *self.reading.lock().unwrap() == Some(id);
        self.note(id, Msg { re, ..Msg::new(msg, false, t.clone(), open) });
        if !open { self.events.lock().unwrap().push(Event::Chat { id, from: self.device(id).map(|d| d.name).unwrap_or_default(), text: t }); }
        self.wake();
        true
    }

    // ---- стан для вікна
    pub fn transfers(&self) -> Vec<Transfer> { self.transfers.lock().unwrap().clone() }
    pub fn busy(&self) -> bool { self.transfers.lock().unwrap().iter().any(|t| t.live()) }
    pub fn events(&self) -> Vec<Event> { std::mem::take(&mut *self.events.lock().unwrap()) }
    /// Перший запит, що чекає на людину.
    pub fn with_request<T>(&self, f: impl FnOnce(&Request) -> T) -> Option<T> { self.requests.lock().unwrap().first().map(f) }
    /// Скільки запитів чекає разом із показаним.
    pub fn waiting(&self) -> usize { self.requests.lock().unwrap().len() }
    pub fn answer(&self, uid: u64, r: Reply) {
        let mut g = self.requests.lock().unwrap();
        if let Some(i) = g.iter().position(|q| q.uid == uid) { let _ = g.remove(i).reply.send(r); }
    }
    fn tick(&self) {
        let mut g = self.transfers.lock().unwrap();
        for t in g.iter_mut().filter(|t| t.ended.is_none()) {
            t.pull();
            // Докачане раніше не рахуємо як швидкість.
            if let Some(h) = t.progress.as_ref().map(|p| p.have.load(SeqCst)).filter(|h| *h != t.have) { t.have = h; t.mark = (Instant::now(), t.done); t.speed = 0.0; continue; }
            let (at, was) = t.mark;
            let dt = at.elapsed().as_secs_f64();
            // Щойно почали відлік: один шматок за мить дав би вигадану швидкість.
            if dt < 0.3 { continue; }
            let v = t.done.saturating_sub(was) as f64 / dt.max(0.001);
            // Згладжуємо, щоб цифра не стрибала.
            t.speed = if matches!(t.state, State::Broken | State::Paused) { 0.0 } else if t.speed == 0.0 || v == 0.0 { v } else { t.speed * 0.6 + v * 0.4 };
            t.mark = (Instant::now(), t.done);
        }
        let live = g.iter().any(|t| t.live());
        g.retain(|t| t.ended.is_none_or(|e| e.elapsed() < Duration::from_secs(600)));
        drop(g);
        if live { self.wake(); }
    }
}
impl Known { /// Довіра є і ще діє.
    fn good(&self, t: u64) -> bool { self.trusted && (self.until == 0 || self.until > t) } }
impl Transfer {
    fn pull(&mut self) {
        let Some(p) = &self.progress else { return };
        self.total = p.total.load(SeqCst);
        self.done = p.done.load(SeqCst);
        if let Some(a) = *p.via.lock().unwrap() { self.via = Some(channel(&a)); }
        if self.ended.is_none() { self.why = p.why.lock().unwrap().clone(); self.theirs = !p.pause.load(SeqCst) && p.held.load(SeqCst); self.state = if self.theirs || p.pause.load(SeqCst) { State::Paused } else if p.waiting.load(SeqCst) { State::Broken } else if self.done > 0 { State::Active } else { State::Waiting }; }
    }
}
/// Назва й кількість файлів розділені \u{1}, щоб вікно саме підставило слово потрібною мовою.
fn label(p: &Payload) -> String {
    match p {
        Payload::Text(_) => "\u{2}text".into(),
        Payload::Clip(_) => "\u{2}clip".into(),
        Payload::Files(v) => {
            let f = v.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if v.len() > 1 { format!("{f}\u{1}{}", v.len()) } else { f }
        }
    }
}
pub fn magic(mac: &str) -> Option<Vec<u8>> {
    let m: Vec<u8> = mac.split([':', '-']).map(|x| u8::from_str_radix(x, 16).ok()).collect::<Option<_>>()?;
    (m.len() == 6 && m.iter().any(|b| *b != 0)).then(|| [vec![0xff; 6], m.repeat(16)].concat())
}

/// Зв'язок від мережі до рушія. Слабке посилання: інакше рушій тримав би сам себе.
struct Hook(std::sync::Weak<Engine>);
impl Handler for Hook {
    fn trusted(&self, id: DeviceId) -> bool { self.0.upgrade().is_some_and(|e| e.is_trusted(id)) }
    fn decide(&self, o: &Offered) -> Choice {
        let Some(e) = self.0.upgrade() else { return Choice::Reject("khort закривається".into()) };
        let s = e.settings();
        // LocalSend не доводить, хто відправник, тому довіри не буває.
        let trusted = !o.localsend && e.is_trusted(o.from);
        let no = |w: &str| Choice::Reject(w.into());
        if o.clip && !s.clip { return no("спільний буфер обміну вимкнено"); }
        if o.text.is_some() && !o.clip && !s.text { return no("текст вимкнено в налаштуваннях"); }
        if o.text.is_none() && !s.files { return no("файли вимкнено в налаштуваннях"); }
        if !trusted && (s.only_trusted || s.safe) { return no("приймає лише від довірених"); }
        if !trusted && s.dnd { return no("увімкнено «Не турбувати»"); }
        // Від довіреного текст іде в чат, а не в буфер обміну.
        if let (Some(t), true, false) = (&o.text, trusted, o.clip) {
            e.heard(o.from, fresh_id(), t, None);
            return Choice::Accept { dest: s.dest.clone(), dup: s.dup, mark: false, skip: HashSet::new() };
        }
        let folder = |base: PathBuf| if s.per_device { base.join(names::safe(&o.name.replace(['/', '\\'], "_")).unwrap_or_else(|| o.from.to_string()[..8].into())) } else { base };
        if trusted { let n = o.name.clone(); e.edit(o.from, &n, |k| k.name = n.clone()); }
        let yes = |dest: Option<PathBuf>, dup: Option<Dup>, skip: HashSet<u32>| {
            if let Some(t) = &o.text { e.events.lock().unwrap().push(Event::Text { from: o.name.clone(), text: t.clone(), copy: true }); e.log(Record { time: now(), out: false, what: if o.clip { "\u{2}clip" } else { "\u{2}text" }.into(), id: o.from.to_string(), name: o.name.clone(), via: Some(via(&o.addr)), bytes: t.len() as u64, done: t.len() as u64, state: State::Done, why: String::new(), paths: vec![], again: vec![], text: (!o.clip).then(|| t.chars().take(10_000).collect()) }); e.wake(); }
            Choice::Accept { dest: dest.unwrap_or_else(|| folder(s.dest.clone())), dup: dup.unwrap_or(s.dup), mark: !trusted, skip }
        };
        let silent = trusted && !e.known(o.from).is_some_and(|k| k.ask);
        if !trusted && e.pest(o.addr.ip()) { return no("зайнятий іншим запитом"); }
        let there = |d: PathBuf| o.files.iter().filter(|f| !f.path.contains('/')).filter_map(|f| names::safe(&f.path)).any(|p| d.join(p).symlink_metadata().is_ok());
        let exists = s.dup == Dup::Ask && o.text.is_none() && !s.ask_dir && there(folder(s.dest.clone()));
        if silent && ((!s.ask_dir && !exists) || o.text.is_some()) { return yes(None, None, HashSet::new()); }
        let (tx, rx) = mpsc::channel();
        let uid = e.uid.fetch_add(1, SeqCst);
        {
            let mut g = e.requests.lock().unwrap();
            // Незнайомець не засипле екран вікнами.
            if g.len() >= 5 || g.iter().any(|q| q.ip == o.addr.ip() && !trusted) { return no("зайнятий іншим запитом"); }
            g.push(Request { uid, from: o.from, name: o.name.clone(), ip: o.addr.ip(), via: via(&o.addr), code: o.code.clone(), count: o.files.iter().filter(|f| !f.dir).count(), files: o.files.iter().enumerate().filter(|f| !f.1.dir).take(2000).map(|(n, f)| (n as u32, wire::Entry { path: names::plain(&f.path, 300), ..f.clone() })).collect(), exists, text: o.text.clone(), clip: o.clip, bytes: o.bytes, localsend: o.localsend, trusted, reply: tx });
        }
        e.events.lock().unwrap().push(Event::Request);
        e.wake();
        let end = Instant::now() + Duration::from_secs(300);
        let mut missed = false;
        let r = loop {
            match rx.recv_timeout(Duration::from_millis(400)) {
                Ok(r) => break r,
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now() < end && !e.stop.load(SeqCst) && (o.alive)() => {}
                Err(_) => { missed = true; break Reply::No }
            }
        };
        e.requests.lock().unwrap().retain(|q| q.uid != uid);
        e.wake();
        match r {
            Reply::No => {
                if !missed && !trusted { e.refuse(o.addr.ip()); }
                e.log(Record { time: now(), out: false, what: if o.text.is_some() { "\u{2}text".into() } else { title(&o.files) }, id: o.from.to_string(), name: o.name.clone(), via: Some(via(&o.addr)), bytes: o.bytes, done: 0, state: if missed { State::Failed } else { State::Rejected }, why: if missed { "ніхто не відповів на запит".into() } else { String::new() }, paths: vec![], again: vec![], text: None });
                Choice::Reject(if missed { "ніхто не відповів на запит".into() } else { String::new() })
            }
            Reply::Yes { trust, dest, dup, skip } => {
                if trust && !o.localsend { e.trust(o.from, &o.name); e.edit(o.from, "", |k| k.ask = false); }
                yes(dest, dup, skip)
            }
        }
    }
    fn started(&self, key: [u8; 32], o: &Offered) {
        let Some(e) = self.0.upgrade() else { return };
        // Продовження після обриву, яке ще видно на екрані.
        if let Some(u) = e.find(key) { if let Some(t) = e.transfers.lock().unwrap().iter_mut().find(|t| t.uid == u) { t.fresh = true; } return; }
        let uid = e.uid.fetch_add(1, SeqCst);
        e.transfers.lock().unwrap().push(Transfer { uid, out: false, text: None, have: 0, fresh: true, hold: (!o.localsend).then_some(false), begun: Instant::now(), theirs: false, what: title(&o.files), id: o.from, name: o.name.clone(), code: String::new(), state: State::Active, why: String::new(), via: Some(via(&o.addr)), total: o.bytes, done: 0, speed: 0.0, paths: vec![], ended: None, again: vec![], key, progress: None, mark: (Instant::now(), 0) });
        e.wake();
    }
    fn progress(&self, key: [u8; 32], done: u64) {
        let Some(e) = self.0.upgrade() else { return };
        let mut g = e.transfers.lock().unwrap();
        if let Some(t) = g.iter_mut().find(|t| t.key == key && !t.out && t.ended.is_none()) { t.done = t.done.max(done); if t.hold == Some(true) { return; } t.state = State::Active; t.theirs = false; t.why.clear(); if t.fresh { t.fresh = false; t.speed = 0.0; t.mark = (Instant::now(), t.done); } }
    }
    fn finished(&self, key: [u8; 32], paths: &[PathBuf]) {
        let Some(e) = self.0.upgrade() else { return };
        if let Some(u) = e.find(key) { e.end(u, State::Done, String::new(), paths.to_vec()); }
    }
    fn failed(&self, key: [u8; 32], why: &str) {
        let Some(e) = self.0.upgrade() else { return };
        let Some(u) = e.find(key) else { return };
        // Обрив ще не кінець: відправник пробує сам. Решта помилок остаточна.
        if why == "пауза" {
            if let Some(t) = e.transfers.lock().unwrap().iter_mut().find(|t| t.uid == u) { t.state = State::Paused; t.speed = 0.0; t.theirs = t.hold != Some(true); }
            e.wake();
        } else if why == "зв'язок обірвався" || why == recv::FULL || why == recv::NO_DISK {
            if let Some(t) = e.transfers.lock().unwrap().iter_mut().find(|t| t.uid == u) { t.state = State::Broken; t.speed = 0.0; if why != "зв'язок обірвався" { t.why = why.into(); } }
            Engine::linger(self.0.clone(), u, key);
        } else if why == "скасовано" || why == "відправник скасував" { e.end(u, State::Cancelled, String::new(), vec![]); }
        else { e.end(u, State::Failed, why.into(), vec![]); }
    }
    fn join(&self, ssid: &str, pass: &str) -> Vec<IpAddr> { self.0.upgrade().filter(|e| e.settings().ap).map(|e| e.os().join(ssid, pass)).unwrap_or_default() }
    fn leave(&self) { if let Some(e) = self.0.upgrade() { e.os().leave(); } }
    fn allowed(&self, id: DeviceId, a: &SocketAddr) -> bool {
        let Some(e) = self.0.upgrade() else { return false };
        if e.is_trusted(id) { return true; }
        let s = e.see();
        match via(a) { Channel::Vpn => s.vpn == 0, Channel::Bluetooth => s.near == 0 || e.os().bt_mac() == 0, Channel::Hotspot | Channel::Direct => true, _ => s.lan < 2 }
    }
    fn locked(&self) -> bool { self.0.upgrade().is_some_and(|e| e.see().quiet) }
    fn knocked(&self, f: &[u8; guard::LEN]) -> Option<recv::Caller> {
        let e = self.0.upgrade()?;
        let t = now();
        let mut keys: Vec<_> = e.known.lock().unwrap().iter().filter(|k| k.good(t)).filter_map(|k| Some((recv::Caller::Friend(DeviceId::parse(&k.id)?), [k.secret, k.old]))).flat_map(|k| k.1.into_iter().flatten().map(move |x| (k.0, x))).collect();
        if e.open_left() > 0 { let w = e.invite.lock().unwrap(); if !w.is_empty() { keys.push((recv::Caller::Guest, guard::word(&w))); } }
        e.door.open(f, &e.me.id, &keys)
    }
    fn said(&self, id: DeviceId, msg: [u8; 16], text: &str) -> bool { self.0.upgrade().is_some_and(|e| e.heard(id, hex(&msg), text, None)) }
    fn word(&self, id: DeviceId, msg: [u8; 16], act: wire::Act, text: &str) -> bool {
        let Some(e) = self.0.upgrade() else { return false };
        match act { wire::Act::Reply { re } => e.heard(id, hex(&msg), text, Some(hex(&re))), wire::Act::Edit => e.altered(id, &hex(&msg), Some(text)), wire::Act::Erase => e.altered(id, &hex(&msg), None) }
    }
    fn app_ok(&self, id: DeviceId, app: &str) -> bool { self.0.upgrade().is_some_and(|e| e.app_ok(id, app)) }
    fn app(&self, id: DeviceId, app: &str) -> Option<recv::AppCall> { let e = self.0.upgrade()?; let f = e.apps.lock().unwrap().clone()?; let k = e.known(id)?; f(id, if k.alias.is_empty() { &k.name } else { &k.alias }, app) }
    fn hidden(&self, id: DeviceId) -> bool { self.0.upgrade().is_some_and(|e| e.see().hide && !e.is_trusted(id)) }
    fn pair(&self, id: DeviceId, name: &str, code: &str, a: &SocketAddr, alive: &dyn Fn() -> bool) -> bool {
        let Some(e) = self.0.upgrade() else { return false };
        // Незнайомець не має діставати вікнами, коли людина просила не турбувати.
        if !self.allowed(id, a) || e.settings().dnd || e.pest(a.ip()) { return false; }
        let Some(uid) = e.begin_meeting(id, name, Pair::Code(code.into()), false) else { return false };
        let ok = e.ask_meeting(uid, alive);
        if !ok && alive() { e.refuse(a.ip()); }
        if ok { e.meet(uid, Pair::Waiting); } else if e.meeting().is_some_and(|m| m.uid == uid) { e.meet(uid, Pair::Failed("на іншому пристрої не підтвердили код".into())); }
        ok
    }
    fn paired(&self, id: DeviceId, name: &str, both: bool, key: [u8; 32], feats: u32) {
        let Some(e) = self.0.upgrade() else { return };
        if both { e.befriend(id, name, key, feats); }
        if let Some(m) = e.meeting().filter(|m| m.id == id) { e.meet(m.uid, if both { Pair::Done } else { Pair::Failed("на іншому пристрої не підтвердили код".into()) }); }
    }
    fn touched(&self, id: DeviceId, name: &str, word: &str, key: [u8; 32], feats: u32) -> bool {
        let Some(e) = self.0.upgrade() else { return false };
        // Слово діє один раз і лише поки людина тримає відкритим екран із кодом.
        let mut g = e.invite.lock().unwrap();
        if e.open_left() == 0 || g.is_empty() || *g != word { return false; }
        if e.begin_meeting(id, name, Pair::Done, false).is_none() { return false; }
        g.clear();
        drop(g);
        e.befriend(id, name, key, feats);
        true
    }
    fn card(&self, id: DeviceId, c: &wire::Card, fresh: [u8; 32]) -> wire::Card {
        let Some(e) = self.0.upgrade() else { return Default::default() };
        let mut mine = e.card();
        e.learn(id, c, mix(&c.half, &mine.half));
        if c.feats & guard::KNOCK != 0 {
            e.edit(id, "", |k| {
                k.feats = c.feats;
                let same = |x: &Option<[u8; 32]>| x.as_ref().is_some_and(|x| guard::print(x) == c.keep);
                // Ключ у нас однаковий: лишаємо. Інакше беремо свіжий, але пам'ятаємо той, який має інший: наша відповідь може не дійти.
                if !same(&k.secret) { if !same(&k.old) { k.old = k.secret; } k.secret = Some(fresh); }
                mine.keep = guard::print(&k.secret.unwrap());
            });
            e.visibility();
        }
        mine
    }
}
/// Спільний секрет із двох половин: спершу того, хто почав.
fn mix(a: &[u8; 32], b: &[u8; 32]) -> [u8; 32] { *blake3::Hasher::new_derive_key("khort 1 pair secret").update(a).update(b).finalize().as_bytes() }
impl Engine { fn find(&self, key: [u8; 32]) -> Option<u64> { self.transfers.lock().unwrap().iter().find(|t| t.key == key && !t.out && t.ended.is_none()).map(|t| t.uid) } }
/// Міст Bluetooth приходить із самого цього ПК.
fn via(a: &SocketAddr) -> Channel { if a.ip().is_loopback() { Channel::Bluetooth } else { channel(a) } }
