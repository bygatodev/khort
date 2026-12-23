#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod lang;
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

/// Ready: те, що чекає на надсилання, і кому, якщо вже відомо.
pub enum Cmd { Small, Full, Request, Ready(Payload, Option<khort_core::DeviceId>), SendClip, #[cfg_attr(not(windows), allow(dead_code))] SendSel, Quit }
/// Спільне для вікна, трею та клавіш.
#[derive(Default)]
pub struct Shared { cmds: Mutex<Vec<Cmd>>, ctx: Mutex<Option<egui::Context>>, pub visible: AtomicBool, pub quit: AtomicBool, /// Вікно значка біля годинника.
    pub tray: std::sync::atomic::AtomicIsize,
    /// Нова версія, яку знайшла фонова перевірка.
    pub found: Mutex<Option<update::Info>> }
impl Shared {
    pub fn push(&self, c: Cmd) {
        // Вихід зі схованого вікна завершує фоновий потік: показувати нічого.
        let show = !matches!(c, Cmd::SendClip | Cmd::SendSel) && !(cfg!(windows) && matches!(c, Cmd::Quit) && !self.visible.load(SeqCst));
        self.cmds.lock().unwrap().push(c);
        if show { self.show(); }
        self.repaint();
    }
    fn show(&self) {
        #[cfg(windows)]
        win::show();
        self.visible.store(true, SeqCst);
    }
    pub fn repaint(&self) { if let Some(c) = &*self.ctx.lock().unwrap() { c.request_repaint(); } }
    pub fn take(&self) -> Vec<Cmd> { std::mem::take(&mut *self.cmds.lock().unwrap()) }
}

pub fn data_dir() -> PathBuf {
    // Портативна версія: файл khort.portable поруч із програмою.
    if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).filter(|d| d.join("khort.portable").exists()) { return d.join("khort-data"); }
    if let Some(d) = std::env::var_os("KHORT_DATA") { return d.into(); }
    std::env::var_os("APPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))).unwrap_or_else(std::env::temp_dir).join("khort")
}
fn downloads() -> PathBuf {
    #[cfg(windows)]
    if let Some(d) = win::downloads() { return d.join("Khort"); }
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
    #[cfg(not(windows))]
    println!("[{title}] {text} {open:?} {folder:?} {}", s.sound);
}
/// Відкривати одним клацанням можна лише те, що само не запускається.
fn harmless(p: &Path) -> bool {
    p.is_dir() || p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "pdf", "txt", "md", "csv", "mp3", "flac", "wav", "ogg", "m4a", "mp4", "mkv", "mov", "avi", "webm", "docx", "xlsx", "pptx", "odt", "ods", "zip", "7z", "rar", "stl", "3mf", "step", "stp", "obj"].contains(&e.to_ascii_lowercase().as_str()))
}
pub fn clipboard(text: &str) { if let Ok(mut c) = arboard::Clipboard::new() { let _ = c.set_text(text); } }
pub fn from_clipboard() -> Option<Payload> {
    let mut c = arboard::Clipboard::new().ok()?;
    if let Some(f) = c.get().file_list().ok().filter(|f| !f.is_empty()) { return Some(Payload::Files(f)); }
    c.get_text().ok().filter(|t| !t.is_empty()).map(Payload::Clip)
}
fn send_clip(e: &Arc<Engine>, sh: &Shared) {
    let s = e.settings();
    let Some(p) = from_clipboard() else { return toast(&s, "khort", tr("Буфер обміну порожній"), None, None) };
    // Кому саме, вибрано в налаштуваннях. Якщо ні, питаємо у вікні.
    match e.devices().into_iter().find(|d| d.id.to_string() == s.key_to) { Some(d) => { e.send(&[d.id], p); } None => sh.push(Cmd::Ready(p, None)) }
}

fn beep() {
    #[cfg(windows)]
    { #[link(name = "user32")] extern "system" { fn MessageBeep(t: u32) -> i32; } unsafe { MessageBeep(0x40); } }
}
/// Друга копія лише передає файли першій через теку й закривається.
fn hand_over(dir: &Path, files: &[PathBuf], to: Option<&str>) {
    let d = dir.join("inbox");
    let _ = std::fs::create_dir_all(&d);
    let n = format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    if let Ok(b) = serde_json::to_vec(&(files, to)) { if std::fs::write(d.join(format!("{n}.tmp")), b).is_ok() { let _ = std::fs::rename(d.join(format!("{n}.tmp")), d.join(format!("{n}.json"))); } }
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
    #[cfg(windows)]
    #[allow(clippy::type_complexity)]
    let mut menu: Option<(bool, bool, bool, Vec<(bool, String, String)>)> = None;
    while !sh.quit.load(SeqCst) {
        std::thread::sleep(Duration::from_millis(150));
        if std::fs::remove_file(dir.join("inbox").join("quit")).is_ok() { sh.push(Cmd::Quit); }
        // Сховане вікно не малюється й команд не бачить.
        #[cfg(windows)]
        if !sh.visible.load(SeqCst) && sh.cmds.lock().unwrap().iter().any(|c| matches!(c, Cmd::Quit)) {
            sh.quit.store(true, SeqCst);
            win::tray_off(sh.tray.load(SeqCst));
            e.shutdown();
            std::process::exit(0);
        }
        // Провідник запускає khort окремо для кожного файлу: збираємо їх разом.
        if let Some(v) = take_inbox(&dir) { let p = pending.get_or_insert((Inbox::new(), Instant::now())); for (k, f) in v { p.0.entry(k).or_default().extend(f); } p.1 = Instant::now(); }
        if pending.as_ref().is_some_and(|p| p.1.elapsed() > Duration::from_millis(500)) {
            for (to, v) in pending.take().unwrap().0 { sh.push(if v.is_empty() { Cmd::Small } else { Cmd::Ready(Payload::Files(v), to.and_then(|t| khort_core::DeviceId::parse(&t))) }); }
        }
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
                Event::Request => { if s.sound { beep(); } sh.push(Cmd::Request) }
                Event::Text { from, text, copy } => {
                    if copy { clipboard(&text); }
                    if !quiet { toast(&s, &tf("{}: текст уже в буфері", &[&from]), &text, None, None); }
                }
                Event::Received { from, what: w, paths, trusted } if !quiet => {
                    let one = (paths.len() == 1).then(|| paths[0].as_path());
                    toast(&s, &tf("Отримано від {}", &[&from]), &what(&w), one.filter(|p| trusted && harmless(p)), paths.first().and_then(|p| p.parent()));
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

/// Портативна версія: дані лежать поруч із програмою.
pub fn portable(dir: &Path) -> bool { dir.ends_with("khort-data") }

/// Перевіряє оновлення через хвилину після запуску й далі раз на добу, навіть коли вікно сховане.
fn updater(e: Arc<Engine>, sh: Arc<Shared>, portable: bool) {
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
        if s.update_auto && !portable {
            // Лише коли нікому не заважаємо.
            while (e.busy() || sh.visible.load(SeqCst)) && !sh.quit.load(SeqCst) { std::thread::sleep(Duration::from_secs(20)); }
            if sh.quit.load(SeqCst) { return; }
            if let Ok(p) = update::fetch(&i, |_| {}) { if !e.busy() && update::launch(&p, true) { return sh.push(Cmd::Quit); } }
        }
        if told != i.version { told = i.version.clone(); if s.notify && !s.dnd { toast(&s, &tf("Є версія {}", &[&i.version]), tr("Оновити можна в налаштуваннях khort"), None, None); } }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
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
            return win::uninstall(purge);
        }
    }
    let to = args.iter().position(|a| a == "--to").and_then(|i| args.get(i + 1)).cloned();
    let files: Vec<PathBuf> = args.iter().filter(|a| !a.starts_with("--") && Some(*a) != to.as_ref()).map(PathBuf::from).filter_map(|p| std::path::absolute(p).ok()).filter(|p| p.exists()).collect();
    let lock = std::fs::File::create(dir.join("lock"));
    if let Ok(f) = &lock { if !matches!(fs4::fs_std::FileExt::try_lock_exclusive(f), Ok(true)) { return hand_over(&dir, &files, to.as_deref()); } }
    let _ = take_inbox(&dir);
    let _ = std::fs::remove_file(dir.join("inbox").join("quit"));

    #[cfg(windows)]
    let os = win::Os::new();
    #[cfg(windows)]
    let platform: Box<dyn Platform> = Box::new(win::Bridge(os.clone()));
    #[cfg(not(windows))]
    let platform: Box<dyn Platform> = Box::new(NoPlatform);
    #[cfg(windows)]
    khort_core::discovery::set_kinds(win::kinds);
    // Портативна версія ходить між ПК на флешці, тож до облікового запису її прив'язувати не можна.
    #[cfg(windows)]
    if !portable(&dir) { khort_core::vault::set(khort_core::vault::Vault { seal: win::seal, open: win::unseal }); }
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
        os.bluetooth_on(engine.settings().bt);
        os.air_on();
    }
    let tray = has("--tray") && engine.settings().ready;
    if !files.is_empty() { sh.cmds.lock().unwrap().push(Cmd::Ready(Payload::Files(files), to.and_then(|t| khort_core::DeviceId::parse(&t)))); }
    { let (e, s, d) = (engine.clone(), sh.clone(), dir.clone()); std::thread::spawn(move || background(e, s, d)); }
    if update::enabled() { update::tidy(); let (e, s, p) = (engine.clone(), sh.clone(), portable(&dir)); std::thread::spawn(move || updater(e, s, p)); }

    let icon = egui::IconData { rgba: include_bytes!("../../assets/icon64.rgba").to_vec(), width: 64, height: 64 };
    let opt = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("khort").with_inner_size([480.0, 500.0]).with_decorations(false).with_icon(icon).with_visible(!tray).with_app_id("gato.khort"),
        centered: true,
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    sh.visible.store(!tray, SeqCst);
    if tray { std::env::set_var("KHORT_HIDDEN", "1"); }
    let (e, s) = (engine.clone(), sh.clone());
    let r = eframe::run_native("khort", opt, Box::new(move |cc| {
        *s.ctx.lock().unwrap() = Some(cc.egui_ctx.clone());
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
    engine.shutdown();
    // Незавершені потоки мережі не мають тримати програму.
    std::process::exit(r.is_err() as i32);
}

#[cfg(test)]
mod tests {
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
        for src in [include_str!("main.rs"), include_str!("ui.rs"), include_str!("win.rs"), include_str!("update.rs"), include_str!("../../crates/khort-core/src/recv.rs"), include_str!("../../crates/khort-core/src/send.rs"), include_str!("../../crates/khort-core/src/engine.rs"), include_str!("../../crates/khort-core/src/localsend.rs")] {
            let src = src.split("#[cfg(test)]").next().unwrap();
            for l in src.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for (i, s) in l.split('"').enumerate() {
                    if i % 2 == 1 && s.chars().any(|c| ('а'..='я').contains(&c)) {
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
