//! Те, що у Linux і macOS роблять самі системи: значок, сповіщення, автозапуск, тека в провіднику, брандмауер.
use crate::ID;
#[cfg(not(target_os = "macos"))]
use crate::{Cmd, Shared};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
#[cfg(not(target_os = "macos"))]
use std::sync::Arc;

fn run(c: &str, a: &[&str]) -> bool { Command::new(c).args(a).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) }
fn spawn(c: &str, a: &[&std::ffi::OsStr]) -> bool { Command::new(c).args(a).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|mut p| { std::thread::spawn(move || p.wait()); }).is_ok() }
fn home() -> PathBuf { std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default() }
/// Файл програми. В AppImage справжній шлях лише в змінній: сама програма розпакована тимчасово.
fn exe() -> PathBuf { std::env::var_os("APPIMAGE").map(PathBuf::from).filter(|p| p.is_file()).or_else(|| std::env::current_exe().ok()).unwrap_or_default() }
/// Правило компанії: файл, який може створити лише адміністратор.
pub fn policy() -> bool { Path::new("/etc/khort/safe-mode").exists() || std::env::var_os("KHORT_FORCE").is_some() }

pub fn browse(u: &str) { spawn(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }, &[u.as_ref()]); }
/// Показати файл у провіднику, виділивши його, де це вміють.
pub fn reveal(p: &Path) {
    #[cfg(target_os = "macos")]
    spawn("open", &["-R".as_ref(), p.as_ref()]);
    #[cfg(not(target_os = "macos"))]
    {
        let u = uri(p);
        let p = p.to_path_buf();
        std::thread::spawn(move || {
            let ok = run("dbus-send", &["--session", "--print-reply", "--dest=org.freedesktop.FileManager1", "/org/freedesktop/FileManager1", "org.freedesktop.FileManager1.ShowItems", &format!("array:string:{u}"), "string:"]);
            if !ok { let d = if p.is_dir() { p } else { p.parent().map(Path::to_path_buf).unwrap_or(p) }; spawn("xdg-open", &[d.as_ref()]); }
        });
    }
}
#[cfg(not(target_os = "macos"))]
fn uri(p: &Path) -> String { use std::os::unix::ffi::OsStrExt; let mut o = String::from("file://"); for b in p.as_os_str().as_bytes() { if b.is_ascii_alphanumeric() || b"-._~/".contains(b) { o.push(*b as char) } else { o += &format!("%{b:02X}") } } o }

pub fn downloads() -> PathBuf {
    // Linux: «Завантаження» мають назву мовою системи.
    let f = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join("user-dirs.dirs");
    std::fs::read_to_string(f).ok().and_then(|t| t.lines().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR=")).map(|v| PathBuf::from(v.trim_matches('"').replace("$HOME", &home().to_string_lossy())))).filter(|d| d.is_absolute() && *d != home()).unwrap_or_else(|| home().join("Downloads")).join("Khort")
}

pub fn autostart(on: bool) {
    #[cfg(target_os = "macos")]
    let (f, t) = (home().join(format!("Library/LaunchAgents/dev.bygato.{ID}.plist")), format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>dev.bygato.{ID}</string><key>ProgramArguments</key><array><string>{}</string><string>--tray</string></array><key>RunAtLoad</key><true/></dict></plist>\n", exe().to_string_lossy().replace('&', "&amp;").replace('<', "&lt;")));
    #[cfg(not(target_os = "macos"))]
    let (f, t) = (std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home().join(".config")).join(format!("autostart/{ID}.desktop")), format!("[Desktop Entry]\nType=Application\nName=khort\nIcon=khort\nExec=\"{}\" --tray\nX-GNOME-Autostart-enabled=true\n", exe().to_string_lossy().replace('\\', "\\\\\\\\").replace('"', "\\\\\"").replace('$', "\\\\$").replace('`', "\\\\`").replace('%', "%%")));
    if !on { let _ = std::fs::remove_file(f); return; }
    if std::fs::read_to_string(&f).is_ok_and(|x| x == t) { return; }
    if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = std::fs::write(f, t);
}

/// go: що зробити, коли натиснуть.
pub fn toast(title: &str, text: &str, stay: bool, go: Option<Box<dyn FnOnce() + Send>>) {
    let (title, text) = (title.to_string(), text.to_string());
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            let _ = (stay, go);
            // Текст передаємо окремо від сценарію: так він ніколи не стане командою.
            run("osascript", &["-e", "on run a", "-e", "display notification (item 2 of a) with title (item 1 of a)", "-e", "end run", &title, &text]);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let mut n = notify_rust::Notification::new();
            // Деякі робочі столи читають у тексті розмітку.
            let plain = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            n.appname("khort").icon("khort").summary(&title).body(&plain).hint(notify_rust::Hint::DesktopEntry(ID.into()));
            if stay { n.timeout(notify_rust::Timeout::Never); }
            if go.is_some() { n.action("default", "khort"); }
            if let (Ok(h), Some(go)) = (n.show(), go) { let mut hit = false; h.wait_for_action(|a| hit = a == "default"); if hit { go(); } }
        }
    });
}

/// Який брандмауер працює. Без прав адміністратора видно лише, чи він увімкнений.
#[cfg(not(target_os = "macos"))]
pub fn wall() -> Option<&'static str> {
    if std::fs::read_to_string("/etc/ufw/ufw.conf").is_ok_and(|t| t.lines().any(|l| l.trim().eq_ignore_ascii_case("ENABLED=yes"))) { return Some("ufw"); }
    run("systemctl", &["is-active", "--quiet", "firewalld"]).then_some("firewalld")
}
/// Відкрити порти khort. Система сама спитає пароль адміністратора.
pub fn firewall() -> bool {
    #[cfg(target_os = "macos")]
    { run("open", &["x-apple.systempreferences:com.apple.preference.security?Firewall"]) }
    #[cfg(not(target_os = "macos"))]
    match wall() {
        Some("ufw") => run("pkexec", &["sh", "-c", "ufw allow 53318 comment khort && ufw allow 53319/tcp comment khort"]),
        Some(_) => run("pkexec", &["sh", "-c", "firewall-cmd --permanent --add-port=53318/tcp --add-port=53318/udp --add-port=53319/tcp && firewall-cmd --reload"]),
        None => false,
    }
}

/// Значок біля годинника. false: на цьому робочому столі місця для значків немає, тож ховати вікно не можна.
#[cfg(not(target_os = "macos"))]
pub fn tray(sh: Arc<Shared>) -> bool {
    struct T(Arc<Shared>);
    impl ksni::Tray for T {
        fn id(&self) -> String { ID.into() }
        fn title(&self) -> String { "khort".into() }
        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            // Там порядок ARGB, у нас RGBA.
            let one = |b: &[u8], n: i32| ksni::Icon { width: n, height: n, data: b.chunks_exact(4).flat_map(|p| [p[3], p[0], p[1], p[2]]).collect() };
            vec![one(include_bytes!("../../assets/icon32.rgba"), 32), one(include_bytes!("../../assets/icon64.rgba"), 64)]
        }
        fn activate(&mut self, _: i32, _: i32) { self.0.push(Cmd::Small); }
        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            use ksni::menu::StandardItem;
            vec![
                StandardItem { label: crate::tr("Відкрити khort").into(), activate: Box::new(|t: &mut Self| t.0.push(Cmd::Full)), ..Default::default() }.into(),
                StandardItem { label: crate::tr("Вийти").into(), activate: Box::new(|t: &mut Self| t.0.push(Cmd::Quit)), ..Default::default() }.into(),
            ]
        }
    }
    use ksni::blocking::TrayMethods;
    match T(sh).spawn() { Ok(h) => { std::mem::forget(h); true } Err(_) => false }
}
