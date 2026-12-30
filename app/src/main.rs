#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#[cfg(any(windows, desk))]
mod apps;
#[cfg(any(mobile, test))]
#[cfg_attr(not(mobile), allow(dead_code))]
mod droid;
mod lang;
#[cfg_attr(mobile, allow(dead_code))]
mod report;
#[cfg(desk)]
mod nix;
#[cfg(target_os = "android")]
#[path = "nodialog.rs"]
mod rfd;
#[cfg(not(target_os = "android"))]
mod screen;
#[cfg(mobile)]
mod shoot;
#[cfg_attr(any(mobile, not(windows)), allow(dead_code))]
mod sizes;
mod ui;
mod update;
#[cfg(windows)]
mod win;

use khort_core::engine::*;
use khort_core::Payload;
use lang::{tf, tr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg_attr(not(windows), allow(dead_code))]
pub const TRIAL: bool = option_env!("KHORT_TRIAL").is_some();
/// Пробна версія ставиться поруч зі звичайною: своя папка, свої дані й записи в реєстрі.
#[cfg_attr(not(any(windows, desk)), allow(dead_code))]
pub const ID: &str = if TRIAL { "khort-proba" } else { "khort" };
/// Ready: те, що чекає на надсилання, і кому, якщо вже відомо.
pub enum Cmd { Small, Full, Request, #[cfg_attr(not(any(windows, desk)), allow(dead_code))] Chat(khort_core::DeviceId), Ready(Payload, Option<khort_core::DeviceId>), SendClip, #[cfg_attr(not(windows), allow(dead_code))] SendSel, Quit }
/// Спільне для вікна, трею та клавіш.
#[derive(Default)]
pub struct Shared { cmds: Mutex<Vec<Cmd>>, pub ctx: Mutex<Option<egui::Context>>, pub visible: AtomicBool, /// Чи було вікно видно до того, як його показав запит.
    pub was: AtomicBool, pub quit: AtomicBool, /// Вікно значка біля годинника.
    pub tray: std::sync::atomic::AtomicIsize,
    /// Є куди сховати вікно: значок біля годинника працює.
    #[cfg_attr(mobile, allow(dead_code))] pub nook: AtomicBool,
    /// Нова версія, яку знайшла фонова перевірка.
    pub found: Mutex<Option<update::Info>> }
impl Shared {
    pub fn push(&self, c: Cmd) {
        // Вихід зі схованого вікна завершує фоновий потік: показувати нічого.
        let show = !matches!(c, Cmd::SendClip | Cmd::SendSel) && !(cfg!(any(windows, desk)) && matches!(c, Cmd::Quit) && !self.visible.load(SeqCst));
        self.cmds.lock().unwrap().push(c);
        if show { self.show(); }
        self.repaint();
    }
    fn show(&self) {
        #[cfg(windows)]
        win::show();
        self.was.store(self.visible.swap(true, SeqCst), SeqCst);
    }
    pub fn repaint(&self) { if let Some(c) = &*self.ctx.lock().unwrap() { c.request_repaint(); } }
    pub fn take(&self) -> Vec<Cmd> { std::mem::take(&mut *self.cmds.lock().unwrap()) }
}

pub fn data_dir() -> PathBuf {
    // Портативна версія: файл khort.portable поруч із програмою.
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).filter(|d| d.join("khort.portable").exists()) { return d.join("khort-data"); }
    if let Some(d) = std::env::var_os("KHORT_DATA") { return d.into(); }
    std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).unwrap_or_else(std::env::temp_dir).join(if cfg!(any(windows, desk)) { ID } else { "khort" })
}
fn downloads() -> PathBuf {
    #[cfg(windows)]
    if let Some(d) = win::downloads() { return d.join("Khort"); }
    #[cfg(desk)]
    return nix::downloads();
    #[cfg(not(desk))]
    std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default().join("Downloads").join("Khort")
}
fn pc_name() -> String { std::env::var("COMPUTERNAME").or_else(|_| std::fs::read_to_string("/etc/hostname")).map(|s| s.trim().to_string()).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "khort".into()) }

/// «Проєкт, файлів: 214», «Текст» тощо, мовою інтерфейсу.
pub fn what(s: &str) -> String {
    match s {
        "\u{2}text" => tr("Текст або посилання").into(),
        "\u{2}clip" => tr("Буфер обміну").into(),
        _ => match s.split_once('\u{1}') { Some((a, n)) => tf("{}, файлів: {}", &[&a, &n]), None => s.into() },
    }
}
pub fn toast(s: &Settings, title: &str, text: &str, open: Option<&Path>, folder: Option<&Path>) {
    #[cfg(windows)]
    win::toast(title, text, open, folder, !s.toast_hide, s.sound);
    #[cfg(target_os = "android")]
    { let _ = (s, open, folder); droid::notify(title, text); }
    #[cfg(desk)]
    { let _ = open; let f = folder.map(Path::to_path_buf); nix::toast(title, text, !s.toast_hide, f.map(|f| Box::new(move || nix::reveal(&f)) as Box<dyn FnOnce() + Send>)); }
    #[cfg(not(any(windows, desk, target_os = "android")))]
    println!("[{title}] {text} {open:?} {folder:?} {}", s.sound);
}
/// Відкривати одним клацанням можна лише те, що само не запускається.
#[cfg_attr(target_os = "android", allow(dead_code))]
fn harmless(p: &Path) -> bool {
    p.is_dir() || p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "pdf", "txt", "md", "csv", "mp3", "flac", "wav", "ogg", "m4a", "mp4", "mkv", "mov", "avi", "webm", "docx", "xlsx", "pptx", "odt", "ods", "zip", "7z", "rar", "stl", "3mf", "step", "stp", "obj"].contains(&e.to_ascii_lowercase().as_str()))
}
#[cfg(target_os = "android")]
pub fn clipboard(text: &str) { droid::clip_set(text); }
#[cfg(target_os = "android")]
pub fn from_clipboard(_: &Engine) -> Option<Payload> { droid::clip_get().map(Payload::Text) }
#[cfg(not(target_os = "android"))]
pub fn clipboard(text: &str) { if let Ok(mut c) = arboard::Clipboard::new() { let _ = c.set_text(text); } }
#[cfg(not(target_os = "android"))]
pub fn from_clipboard(e: &Engine) -> Option<Payload> {
    let mut c = arboard::Clipboard::new().ok()?;
    if let Some(f) = c.get().file_list().ok().filter(|f| !f.is_empty()) { return Some(Payload::Files(f)); }
    if let Some(t) = c.get_text().ok().filter(|t| !t.is_empty()) { return Some(Payload::Clip(t)); }
    drop(c);
    screen::take(&e.shots()).map(|s| Payload::Files(vec![s.path]))
}
fn send_clip(e: &Arc<Engine>, sh: &Shared) {
    let s = e.settings();
    let Some(p) = from_clipboard(e) else { return toast(&s, "khort", tr("Буфер обміну порожній"), None, None) };
    // Кому саме, вибрано в налаштуваннях. Якщо ні, питаємо у вікні.
    match e.devices().into_iter().find(|d| d.id.to_string() == s.key_to) { Some(d) => { e.send(&[d.id], p); } None => sh.push(Cmd::Ready(p, None)) }
}

/// Чи наказала компанія працювати лише в захищеному режимі.
fn policy() -> bool {
    #[cfg(windows)]
    { win::policy() }
    #[cfg(target_os = "android")]
    { droid::policy() }
    #[cfg(desk)]
    { nix::policy() }
    #[cfg(not(any(windows, desk, target_os = "android")))]
    { std::env::var_os("KHORT_FORCE").is_some() }
}
/// Відбиток, обличчя або PIN самої системи. None: їх не налаштовано.
#[cfg(not(target_os = "android"))]
pub fn its_me(why: &str) -> Option<bool> {
    #[cfg(windows)]
    { win::its_me(why) }
    #[cfg(not(windows))]
    { let _ = why; std::env::var("KHORT_LOCK").ok().map(|v| v == "ok") }
}
fn beep() {
    #[cfg(windows)]
    { #[link(name = "user32")] extern "system" { fn MessageBeep(t: u32) -> i32; } unsafe { MessageBeep(0x40); } }
}
/// Замок єдиної копії. Відпускаємо його до виходу: процес, що завис у драйвері, інакше тримав би його до перезавантаження ПК.
static LOCK: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);
/// Вихід. Сокети, Bluetooth і замок закриваємо самі й по черзі, але довго не чекаємо:
/// незавершений запит до драйвера не має тримати програму.
fn leave(e: &Arc<Engine>, code: i32) -> ! {
    let (tx, rx) = std::sync::mpsc::channel();
    let e = e.clone();
    std::thread::spawn(move || {
        e.shutdown();
        #[cfg(windows)]
        win::rest();
        let _ = tx.send(());
    });
    let _ = rx.recv_timeout(Duration::from_secs(4));
    if let Ok(mut l) = LOCK.lock() { *l = None; }
    // Без прощання з бібліотеками: саме там зависали драйвери.
    #[cfg(windows)]
    win::gone(code);
    std::process::exit(code)
}
/// Стати єдиною копією. None: працює інша, і вона вже забрала наші файли.
/// Замок може тримати й копія, що зависла на виході: вона не відповідає, тож беремо наступний.
fn alone(dir: &Path, files: &[PathBuf], to: Option<&str>) -> Option<std::fs::File> {
    for n in ["lock", "lock2", "lock3"] {
        // Замка немає де створити: краще працювати без нього, ніж не працювати.
        let f = std::fs::File::create(dir.join(n)).ok()?;
        if matches!(fs4::fs_std::FileExt::try_lock_exclusive(&f), Ok(true)) { return Some(f); }
        let Some(p) = hand_over(dir, files, to) else { return None };
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            if !p.exists() { return None; }
            // Попередня саме закрилася: займаємо її місце.
            if matches!(fs4::fs_std::FileExt::try_lock_exclusive(&f), Ok(true)) { let _ = std::fs::remove_file(p); return Some(f); }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = std::fs::remove_file(p);
    }
    None
}
/// Друга копія лише передає файли першій через теку й закривається.
fn hand_over(dir: &Path, files: &[PathBuf], to: Option<&str>) -> Option<PathBuf> {
    let d = dir.join("inbox");
    let _ = std::fs::create_dir_all(&d);
    let n = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    let out = d.join(format!("{n}.json"));
    std::fs::write(d.join(format!("{n}.tmp")), serde_json::to_vec(&(files, to)).ok()?).ok()?;
    std::fs::rename(d.join(format!("{n}.tmp")), &out).ok()?;
    Some(out)
}
type Inbox = std::collections::BTreeMap<Option<String>, Vec<PathBuf>>;
fn take_inbox(dir: &Path) -> Option<Inbox> {
    let mut out: Option<Inbox> = None;
    for f in std::fs::read_dir(dir.join("inbox")).ok()?.flatten().filter(|f| f.path().extension().is_some_and(|e| e == "json")) {
        let b = std::fs::read(f.path()).ok();
        let _ = std::fs::remove_file(f.path());
        if let Some(v) = b.and_then(|b| serde_json::from_slice::<(Vec<PathBuf>, Option<String>)>(&b).ok()) { out.get_or_insert_default().entry(v.1).or_default().extend(v.0); }
    }
    out
}
/// Працює й тоді, коли вікно сховане: події рушія, сповіщення, файли з Провідника.
fn background(e: Arc<Engine>, sh: Arc<Shared>, dir: PathBuf) {
    let mut pending: Option<(Inbox, Instant)> = None;
    let mut tick = 0u32;
    let mut inbox = None;
    #[cfg(windows)]
    #[allow(clippy::type_complexity)]
    let mut menu: Option<(bool, bool, bool, Vec<(bool, String, String)>)> = None;
    while !sh.quit.load(SeqCst) {
        std::thread::sleep(Duration::from_millis(150));
        // Тека змінюється, лише коли хтось щось поклав: решту часу диск не турбуємо.
        let stamp = std::fs::metadata(dir.join("inbox")).and_then(|m| m.modified()).ok();
        let fresh = stamp != inbox || tick.is_multiple_of(40);
        inbox = stamp;
        if fresh && std::fs::remove_file(dir.join("inbox").join("quit")).is_ok() { sh.push(Cmd::Quit); }
        // Сховане вікно не малюється й команд не бачить.
        #[cfg(any(windows, desk))]
        if !sh.visible.load(SeqCst) && sh.cmds.lock().unwrap().iter().any(|c| matches!(c, Cmd::Quit)) {
            sh.quit.store(true, SeqCst);
            #[cfg(windows)]
            win::tray_off(sh.tray.load(SeqCst));
            leave(&e, 0);
        }
        // Провідник запускає khort окремо для кожного файлу: збираємо їх разом.
        if let Some(v) = if fresh { take_inbox(&dir) } else { None } { let p = pending.get_or_insert((Inbox::new(), Instant::now())); for (k, f) in v { p.0.entry(k).or_default().extend(f); } p.1 = Instant::now(); }
        if pending.as_ref().is_some_and(|p| p.1.elapsed() > Duration::from_millis(500)) {
            for (to, v) in pending.take().unwrap().0 { sh.push(if v.is_empty() { Cmd::Small } else { Cmd::Ready(Payload::Files(v), to.and_then(|t| khort_core::DeviceId::parse(&t))) }); }
        }
        // Правило компанії могло з'явитися, поки програма працює.
        if tick % 200 == 0 { e.force(policy()); }
        // Під час входу у Windows звичайна версія могла запуститись пізніше за нас.
        #[cfg(windows)]
        if TRIAL && tick % 70 == 69 && e.trouble.lock().unwrap().is_some() { win::rest_regular(); }
        // Екран погас або вікно сховане: чату ніхто не бачить.
        #[cfg(mobile)]
        if !sh.visible.load(SeqCst) { *e.reading.lock().unwrap() = None; }
        let s = e.settings();
        let quiet = s.dnd || !s.notify;
        tick += 1;
        if tick.is_multiple_of(4) {
            let live: Vec<_> = e.transfers().into_iter().filter(|t| t.live()).collect();
            #[cfg(windows)]
            {
                let (d, t) = live.iter().fold((0, 0), |a, t| (a.0 + t.done, a.1 + t.total));
                let tip = if live.is_empty() { if s.dnd { format!("khort: {}", tr("Не турбувати")) } else { "khort".into() } } else { format!("khort: {}%, {}", d * 100 / t.max(1), what(&live[0].what)) };
                win::show_progress((!live.is_empty()).then_some((d, t)), sh.tray.load(SeqCst), &tip);
                if s.awake && live.iter().any(|t| t.state == State::Active) && tick.is_multiple_of(100) { win::stay_awake(); }
            }
            #[cfg(target_os = "android")]
            droid::busy(!live.is_empty());
            #[cfg(target_os = "android")]
            if tick.is_multiple_of(200) && live.is_empty() && e.queued().is_empty() { tidy_sent(); }
            #[cfg(not(windows))]
            let _ = live;
            // Меню Провідника: довірені, улюблені перші. Переписуємо, лише коли щось змінилося.
            #[cfg(windows)]
            if s.ready {
                let mut v: Vec<_> = e.devices().into_iter().filter(|d| d.trusted && !d.localsend).map(|d| (!d.fav, d.name, d.id.to_string())).collect();
                v.sort();
                let now = Some((s.menu, s.sendto, lang::english(), v));
                if menu != now { let m = now.as_ref().unwrap(); win::menu(m.0, m.1, &m.3.iter().map(|d| (d.1.clone(), d.2.clone())).collect::<Vec<_>>()); menu = now; }
            }
        }
        for ev in e.events() {
            match ev {
                Event::Request if cfg!(target_os = "android") => { if !sh.visible.load(SeqCst) { let n = e.with_request(|r| r.name.clone()).or_else(|| e.meeting().map(|m| m.name)).unwrap_or_default(); toast(&s, &tf("{} хоче з'єднатися", &[&n]), tr("Натисніть, щоб відповісти"), None, None); } sh.push(Cmd::Request) }
                Event::Request => { if s.sound { beep(); } sh.push(Cmd::Request) }
                Event::Text { from, text, copy } => {
                    if copy { clipboard(&text); }
                    if !quiet { toast(&s, &tf("{}: текст уже в буфері", &[&from]), &text, None, None); }
                }
                // Текст на заблокованому екрані бачать усі, тож у захищеному режимі або під замком не показуємо ні його, ні від кого він.
                Event::Chat { id, from, text } => if !quiet && !(cfg!(mobile) && sh.visible.load(SeqCst)) {
                    let (a, b) = if s.safe || s.lock { ("khort".to_string(), tr("Нове повідомлення").to_string()) } else { (from, text.chars().take(200).collect()) };
                    #[cfg(windows)]
                    { let sh = sh.clone(); win::toast_go(&a, &b, !s.toast_hide, s.sound, Some(Box::new(move || sh.push(Cmd::Chat(id))))); }
                    #[cfg(target_os = "android")]
                    droid::notify_chat(&a, &b, id);
                    #[cfg(desk)]
                    { let sh = sh.clone(); nix::toast(&a, &b, !s.toast_hide, Some(Box::new(move || sh.push(Cmd::Chat(id))))); }
                    #[cfg(not(any(windows, desk, target_os = "android")))]
                    { let _ = id; toast(&s, &a, &b, None, None); }
                },
                #[cfg(target_os = "android")]
                Event::Received { from, what: w, paths, .. } => { droid::scan(&paths); if !quiet && !sh.visible.load(SeqCst) { toast(&s, &tf("Отримано від {}", &[&ui::who(&from)]), &what(&w), None, None); } }
                #[cfg(not(target_os = "android"))]
                Event::Received { from, what: w, paths, trusted } => {
                    // Знімок екрана чекають, щоб одразу вставити.
                    let put = s.shot_clip && trusted && paths.len() == 1 && screen::is(&paths[0]) && screen::put(&paths[0]);
                    if quiet { continue; }
                    if put { toast(&s, &tf("Знімок екрана від {}", &[&ui::who(&from)]), tr("Він уже в буфері обміну, можна вставляти"), Some(&paths[0]), paths[0].parent()); continue; }
                    let one = (paths.len() == 1).then(|| paths[0].as_path());
                    toast(&s, &tf("Отримано від {}", &[&ui::who(&from)]), &what(&w), one.filter(|p| trusted && harmless(p)), paths.first().and_then(|p| p.parent()));
                }
                Event::Sent { to, what: w } if !quiet && !sh.visible.load(SeqCst) => toast(&s, &tf("Надіслано на {}", &[&to]), &what(&w), None, None),
                Event::Failed { name, what: w, why, .. } if !quiet && !sh.visible.load(SeqCst) => toast(&s, &tf("{}: не вийшло", &[&name]), &format!("{}. {}", what(&w), lang::msg(&why)), None, None),
                _ => {}
            }
        }
        let (clip, sel) = { let mut g = sh.cmds.lock().unwrap(); let r = (g.iter().any(|c| matches!(c, Cmd::SendClip)), g.iter().any(|c| matches!(c, Cmd::SendSel))); g.retain(|c| !matches!(c, Cmd::SendClip | Cmd::SendSel)); r };
        if clip { send_clip(&e, &sh); }
        #[cfg(windows)]
        if sel { let v = win::selected(); if v.is_empty() { toast(&s, "khort", tr("У Провіднику нічого не виділено"), None, None); } else { sh.push(Cmd::Ready(Payload::Files(v), None)); } }
        #[cfg(not(windows))]
        let _ = sel;
    }
}

/// Копії вже надісланих файлів, які дали інші програми.
#[cfg(target_os = "android")]
fn tidy_sent() {
    let Some(d) = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("send")) else { return };
    for f in std::fs::read_dir(d).into_iter().flatten().flatten() { if f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 900) { let _ = std::fs::remove_dir_all(f.path()); } }
}
/// Портативна версія: дані лежать поруч із програмою.
pub fn portable(dir: &Path) -> bool { dir.ends_with("khort-data") }

/// Перевіряє оновлення через хвилину після запуску й далі раз на добу, навіть коли вікно сховане.
pub fn updater(e: Arc<Engine>, sh: Arc<Shared>, portable: bool) {
    let mut next = Instant::now() + Duration::from_secs(if cfg!(debug_assertions) || option_env!("KHORT_TEST_KEY").is_some() { 5 } else { 60 });
    let mut told = String::new();
    while !sh.quit.load(SeqCst) {
        std::thread::sleep(Duration::from_secs(1));
        let s = e.settings();
        if !s.update || !s.ready || Instant::now() < next { continue; }
        // Немає зв'язку: пробуємо за годину.
        next = Instant::now() + Duration::from_secs(3600);
        let Ok(found) = update::check() else { continue };
        next = Instant::now() + Duration::from_secs(86_400);
        let Some(i) = found else { continue };
        *sh.found.lock().unwrap() = Some(i.clone());
        sh.repaint();
        if s.update_auto && !portable && i.ours() && update::quiet() {
            // Лише коли нікому не заважаємо.
            while (e.busy() || sh.visible.load(SeqCst)) && !sh.quit.load(SeqCst) { std::thread::sleep(Duration::from_secs(20)); }
            if sh.quit.load(SeqCst) { return; }
            if let Ok(p) = update::fetch(&i, |_| {}) { if !e.busy() && update::launch(&p, true) { return sh.push(Cmd::Quit); } }
        }
        if told != i.version { told = i.version.clone(); if s.notify && !s.dnd { toast(&s, &tf("Є версія {}", &[&i.version]), tr("Оновити можна в налаштуваннях khort"), None, None); } }
    }
}

/// Правила брандмауера Windows мають вигляд «v2.30|Action=Allow|Active=TRUE|Dir=In|Profile=Private|App=C:\\…|».
/// Заборона сильніша за дозвіл; дозвіл потрібен для всіх видів мереж, бо домашній Wi-Fi часто вважається публічним.
#[cfg_attr(not(windows), allow(dead_code))]
fn wall_allows(rules: &[String], exe: &str) -> bool {
    let (mut private, mut public) = (false, false);
    for r in rules {
        let v: Vec<&str> = r.trim_matches('"').split('|').collect();
        let get = |k: &str| v.iter().find_map(|x| x.strip_prefix(k));
        if get("Active=") != Some("TRUE") || get("Dir=") != Some("In") || get("App=").is_none_or(|a| { let (a, e) = (a.replace("\\\\", "\\").to_lowercase(), exe.to_lowercase()); a != e && !(a.starts_with('%') && a.splitn(3, '%').nth(2).is_some_and(|t| e.ends_with(t))) }) { continue; }
        if get("Action=") == Some("Block") { return false; }
        let on: Vec<&str> = v.iter().filter_map(|x| x.strip_prefix("Profile=")).collect();
        private |= on.is_empty() || on.contains(&"Private");
        public |= on.is_empty() || on.contains(&"Public");
    }
    private && public
}
/// ПК з акумулятором показуємо як ноутбук.
fn laptop() -> bool {
    #[cfg(windows)]
    { return win::battery(); }
    #[cfg(not(windows))]
    std::path::Path::new("/sys/class/power_supply/BAT0").exists()
}
#[cfg_attr(target_os = "android", allow(dead_code))]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    // У Linux листування й ключ пристрою захищає лише доступ до теки: інші користувачі цього ПК туди не заходять.
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)); }
    #[cfg(windows)]
    if has("--go-back") { return win::go_back_now(&args); }
    #[cfg(not(mobile))]
    sizes::open(dir.join("windows.txt"));
    lang::set(&std::fs::read(dir.join("settings.json")).ok().and_then(|b| serde_json::from_slice::<Settings>(&b).ok()).map(|s| s.lang).unwrap_or_default());
    #[cfg(windows)]
    {
        if has("--quit") { let _ = std::fs::create_dir_all(dir.join("inbox")); let _ = std::fs::write(dir.join("inbox").join("quit"), ""); return; }
        // Вибір, зроблений в інсталяторі. Під час оновлення налаштування лишаються.
        if has("--register") {
            let f = dir.join("settings.json");
            let old = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<Settings>(&b).ok());
            let mut set = old.clone().unwrap_or_default();
            if has("--fresh") { set.menu = !has("--no-menu"); set.autostart = !has("--no-autostart"); }
            if has("--lang-uk") { set.lang = "uk".into(); }
            if has("--lang-en") { set.lang = "en".into(); }
            lang::set(&set.lang);
            if old.as_ref() != Some(&set) { if let Ok(b) = serde_json::to_vec_pretty(&set) { let _ = std::fs::write(&f, b); } }
            win::register(has("--desktop"), has("--fresh"));
            win::autostart(set.autostart);
            // Пристрої до меню додасть сама програма.
            win::menu(set.menu, set.sendto, &[]);
            if has("--firewall") { win::firewall(); }
            return;
        }
        if has("--uninstall") {
            let lock = std::fs::File::create(dir.join("lock"));
            if lock.is_ok_and(|f| !matches!(fs4::fs_std::FileExt::try_lock_exclusive(&f), Ok(true))) { win::message(tr("khort зараз працює. Закрийте його через значок біля годинника й спробуйте ще раз."), false); return; }
            if !has("--quiet") && !win::message(tr("Видалити khort? Отримані файли залишаться."), true) { return; }
            let purge = !has("--quiet") && win::message(tr("Видалити також налаштування, історію та список довірених пристроїв?"), true);
            return win::uninstall(purge, has("--quiet"));
        }
    }
    let to = args.iter().position(|a| a == "--to").and_then(|i| args.get(i + 1)).cloned();
    let files: Vec<PathBuf> = args.iter().filter(|a| !a.starts_with("--") && Some(*a) != to.as_ref()).map(PathBuf::from).filter_map(|p| std::path::absolute(p).ok()).filter(|p| p.exists()).collect();
    let Some(lock) = alone(&dir, &files, to.as_deref()) else { return };
    *LOCK.lock().unwrap() = Some(lock);
    let _ = take_inbox(&dir);
    let _ = std::fs::remove_file(dir.join("inbox").join("quit"));
    report::arm(&dir);
    // Нова версія ще нічого не змінила: саме час для копії.
    if let Some(s) = std::fs::read(dir.join("settings.json")).ok().and_then(|b| serde_json::from_slice::<Settings>(&b).ok()) { report::backup(&dir, &s.seen); }

    // Обидві версії слухають той самий порт, тож звичайну просимо закритись.
    #[cfg(windows)]
    if TRIAL { win::rest_regular(); }
    #[cfg(windows)]
    let os = win::Os::new();
    #[cfg(windows)]
    let platform: Box<dyn Platform> = Box::new(win::Bridge(os.clone()));
    #[cfg(not(windows))]
    let platform: Box<dyn Platform> = Box::new(NoPlatform);
    #[cfg(windows)]
    khort_core::discovery::set_kinds(win::kinds);
    // Портативна версія ходить між ПК на флешці, тож до облікового запису її прив'язувати не можна. Пробна нікуди не ходить.
    #[cfg(windows)]
    if TRIAL || !portable(&dir) { khort_core::vault::set(khort_core::vault::Vault { seal: win::seal, open: win::unseal }); }
    let engine = match Engine::start(&dir, &pc_name(), downloads(), platform) {
        Ok(e) => e,
        Err(e) => {
            #[cfg(windows)]
            win::message(&tf("khort не може запуститися: {}", &[&e]), false);
            #[cfg(not(windows))]
            eprintln!("{e}");
            return;
        }
    };
    let sh = Arc::new(Shared::default());
    #[cfg(windows)]
    {
        win::app_id();
        os.attach(&engine);
        win::watch_nets();
        os.bluetooth_on(engine.settings().bt);
        os.air_on();
    }
    khort_core::discovery::set_me(if cfg!(mobile) { "phone" } else if laptop() { "laptop" } else { "" });
    #[cfg(all(mobile, not(target_os = "android")))]
    { droid::pretend(); let mut s = engine.settings(); if !s.ready { s.ready = true; engine.set(s); } }
    sh.nook.store(cfg!(any(windows, target_os = "macos")), SeqCst); // На Mac уточнить вікно, коли створить значок.
    #[cfg(all(desk, not(target_os = "macos")))]
    sh.nook.store(nix::tray(sh.clone()), SeqCst);
    // Нікуди сховатись: краще показати вікно, ніж працювати непомітно й без виходу.
    let tray = has("--tray") && engine.settings().ready && sh.nook.load(SeqCst);
    if !files.is_empty() { sh.cmds.lock().unwrap().push(Cmd::Ready(Payload::Files(files), to.and_then(|t| khort_core::DeviceId::parse(&t)))); }
    { let (e, s, d) = (engine.clone(), sh.clone(), dir.clone()); std::thread::spawn(move || background(e, s, d)); }
    #[cfg(any(windows, desk))]
    apps::start(&engine);
    if update::enabled() { update::tidy(); let (e, s, p) = (engine.clone(), sh.clone(), portable(&dir)); std::thread::spawn(move || updater(e, s, p)); }

    let icon = egui::IconData { rgba: include_bytes!("../../assets/icon64.rgba").to_vec(), width: 64, height: 64 };
    let opt = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("khort").with_inner_size(if cfg!(mobile) { [411.0, 880.0] } else { [480.0, 500.0] }).with_decorations(false).with_icon(icon).with_visible(!tray).with_app_id("gato.khort"),
        centered: true,
        renderer: eframe::Renderer::Glow, vsync: false,
        ..Default::default()
    };
    sh.visible.store(!tray, SeqCst);
    // Позначку могла лишити нам у спадок схована копія, з якої нас запущено.
    if tray { std::env::set_var("KHORT_HIDDEN", "1"); } else { std::env::remove_var("KHORT_HIDDEN"); }
    let (e, s) = (engine.clone(), sh.clone());
    let r = eframe::run_native("khort", opt, Box::new(move |cc| {
        *s.ctx.lock().unwrap() = Some(cc.egui_ctx.clone());
        #[cfg(mobile)]
        let _ = droid::CTX.set(cc.egui_ctx.clone());
        #[cfg(windows)]
        {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(RawWindowHandle::Win32(h)) = cc.window_handle().map(|h| h.as_raw()) { win::set_window(h.hwnd.get()); }
        }
        let w = s.clone();
        e.on_wake(Box::new(move || w.repaint()));
        #[cfg(windows)]
        return Ok(Box::new(ui::App::new(cc, e, s, tray, os)));
        #[cfg(not(windows))]
        Ok(Box::new(ui::App::new(cc, e, s, tray)))
    }));
    sh.quit.store(true, SeqCst);
    if let Err(x) = &r {
        #[cfg(windows)]
        win::message(&tf("Вікно не відкрилося: {}. Оновіть драйвер відеокарти.", &[x]), false);
        #[cfg(not(windows))]
        eprintln!("{x}");
    }
    // Незавершені потоки мережі не мають тримати програму.
    leave(&engine, r.is_err() as i32)
}

#[cfg(test)]
mod tests {
    #[test]
    fn firewall_rules_are_understood() {
        let exe = r"C:\Apps\khort.exe";
        let rule = |a: &str, p: &str| format!(r"v2.30|Action={a}|Active=TRUE|Dir=In|Protocol=6|{p}App=C:\apps\Khort.exe|Name=khort|");
        assert!(!super::wall_allows(&[], exe));
        assert!(super::wall_allows(&[rule("Allow", "")], exe));
        assert!(!super::wall_allows(&[rule("Allow", "Profile=Private|")], exe));
        assert!(super::wall_allows(&[rule("Allow", "Profile=Private|Profile=Public|")], exe));
        assert!(super::wall_allows(&[r"v2.30|Action=Allow|Active=TRUE|Dir=In|App=%ProgramFiles%\khort\khort.exe|".into()], r"C:\Program Files\khort\khort.exe"));
        assert!(!super::wall_allows(&[rule("Allow", ""), rule("Block", "Profile=Public|")], exe));
    }

    use super::*;
    #[test]
    fn programs_have_no_open_button() {
        for f in ["a.exe", "a.lnk", "a.bat", "a.js", "a.html", "a.scr", "a.docm", "a", "a.pdf.exe"] { assert!(!harmless(Path::new(f)), "{f}"); }
        assert!(harmless(Path::new("a.PDF")));
    }
    #[test]
    fn inbox_collects() {
        let d = std::env::temp_dir().join(format!("khort-in-{}", std::process::id()));
        hand_over(&d, &["/a".into()], None);
        hand_over(&d, &["/b".into()], None);
        hand_over(&d, &["/c".into()], Some("x"));
        let v = take_inbox(&d).unwrap();
        assert_eq!((v[&None].len(), v[&Some("x".to_string())].len()), (2, 1));
        assert!(take_inbox(&d).is_none());
        let _ = std::fs::remove_dir_all(d);
    }
    /// Кожен український рядок у коді має англійський відповідник.
    #[test]
    fn everything_is_translated() {
        let mut missing = vec![];
        for src in [include_str!("report.rs"), include_str!("main.rs"), include_str!("ui.rs"), include_str!("pages.rs"), include_str!("phone.rs"), include_str!("shoot.rs"), include_str!("screen.rs"), include_str!("chat.rs"), include_str!("web.rs"), include_str!("nix.rs"), include_str!("../../android/java/dev/bygato/khort/MainActivity.java"), include_str!("../../android/java/dev/bygato/khort/Camera.java"), include_str!("droid.rs"), include_str!("win.rs"), include_str!("update.rs"), include_str!("../../crates/khort-core/src/recv.rs"), include_str!("../../crates/khort-core/src/send.rs"), include_str!("../../crates/khort-core/src/engine.rs"), include_str!("../../crates/khort-core/src/localsend.rs")] {
            let src = src.split("#[cfg(test)]").next().unwrap();
            for l in src.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for (i, s) in l.split('"').enumerate() {
                    if i % 2 == 1 && s.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c)) {
                        // {w} та {} для перекладу те саме.
                        let mut t = s.replace("\\n", "\n");
                        for v in ["{w}", "{e}", "{x}", "{c}", "{port}"] { t = t.replace(v, "{}"); }
                        if !lang::has(&t) { missing.push(t); }
                    }
                }
            }
        }
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "без перекладу:\n{}", missing.join("\n"));
    }
}
