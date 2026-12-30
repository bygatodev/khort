//! Звіт про помилку: що зламалось і як налаштовано програму. Без назв, адрес, шляхів, паролів і ключів. Нікуди сам не йде.
use khort_core::engine::*;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static FILE: OnceLock<PathBuf> = OnceLock::new();
/// Помилка в програмі лишає короткий запис поруч із налаштуваннями. Звичайне завершення не лишає нічого.
pub fn arm(dir: &Path) {
    let _ = FILE.set(dir.join("crash.txt"));
    let was = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        let what = i.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| i.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
        let at = i.location().map(|l| format!("{}:{}", l.file().rsplit(['/', '\\']).next().unwrap_or(""), l.line())).unwrap_or_default();
        // Перша помилка найважливіша: наступні часто лише її наслідок.
        if let Some(f) = FILE.get().filter(|f| !f.exists()) { let _ = std::fs::write(f, format!("khort {}, {}, thread {}\n{}\n", env!("CARGO_PKG_VERSION"), at, std::thread::current().name().unwrap_or("-"), scrub(&what))); }
        was(i);
    }));
}
/// Чи впала програма минулого разу.
pub fn crashed() -> Option<String> { std::fs::read_to_string(FILE.get()?).ok().filter(|s| !s.trim().is_empty()) }
pub fn forget() { if let Some(f) = FILE.get() { let _ = std::fs::remove_file(f); } }

/// Прибирає з тексту шляхи, адреси, пошту й довгі ключі. Краще зайве, ніж чуже ім'я у звіті.
fn scrub(s: &str) -> String {
    let word = |w: &str| -> String {
        let core = w.trim_matches(|c: char| "\"'`()[]{}<>,;«»".contains(c)).trim_end_matches(['.', ':']);
        if core.is_empty() { return w.into(); }
        if w.parse::<std::net::SocketAddr>().is_ok() { return "<address>".into(); }
        let host = core.rsplit_once(':').map_or(core, |x| x.0);
        let hex = core.len() >= 12 && core.chars().all(|c| c.is_ascii_hexdigit() || c == ':' || c == '-');
        let n = if core.contains(['\\', '/']) { "<path>" } else if core.parse::<std::net::IpAddr>().is_ok() || host.parse::<std::net::IpAddr>().is_ok() { "<address>" } else if hex { "<id>" } else if core.contains('@') { "<mail>" } else { return w.into() };
        w.replace(core, n)
    };
    let mut o: String = s.chars().take(2000).collect::<String>().split('\n').map(|l| {
        // У шляху можуть бути пробіли: після «C:\» чужим вважаємо все до кінця рядка.
        let l = match l.char_indices().find(|(i, c)| *c == ':' && l[i + 1..].starts_with(['\\', '/'])) { Some((i, _)) if i > 0 => format!("{}<path>", l[..i].trim_end_matches(|c: char| c.is_ascii_alphabetic())), _ => l.into() };
        l.split(' ').map(word).collect::<Vec<_>>().join(" ")
    }).collect::<Vec<_>>().join("\n");
    for v in ["USERNAME", "USER", "COMPUTERNAME", "HOSTNAME"] { if let Some(n) = std::env::var(v).ok().filter(|n| n.chars().count() > 2) { o = o.replace(&n, "<name>"); } }
    o
}
/// more: те, що знає лише вікно (масштаб, розміри, брандмауер).
pub fn text(e: &Engine, more: &str) -> String {
    let (s, d, h) = (e.settings(), e.devices(), e.history());
    let mut o = format!("khort {}{}, {} {}\n", env!("CARGO_PKG_VERSION"), if crate::TRIAL { " trial" } else { "" }, system(), std::env::consts::ARCH);
    if let Some(c) = crashed() { o += &format!("\n[crash]\n{}\n", c.trim()); }
    o += &format!("\n[window]\n{more}\n");
    let on: Vec<_> = [("files", s.files), ("text", s.text), ("clip", s.clip), ("trusted-only", s.only_trusted), ("dnd", s.dnd), ("hotspot", s.ap), ("bluetooth", s.bt), ("near", s.near), ("near-wifi", s.near_wifi), ("localsend", s.localsend), ("safe", s.safe), ("limit", s.limit), ("autostart", s.autostart), ("update", s.update), ("update-auto", s.update_auto), ("lock", s.lock)].iter().filter(|x| x.1).map(|x| x.0).collect();
    o += &format!("\n[settings]\non: {}\npath {}, see {}/{}/{}, dup {:?}, theme {}, lang {}, vanish {}\n", on.join(" "), s.path, s.see_lan, s.see_near, s.see_vpn, s.dup, s.theme, if crate::lang::english() { "en" } else { "uk" }, s.vanish);
    o += &format!("\n[devices]\ntrusted {}, online {}, localsend {}, queue {}\n", d.iter().filter(|d| d.trusted).count(), d.iter().filter(|d| d.online()).count(), d.iter().filter(|d| d.localsend).count(), e.queued().len());
    let c: Vec<_> = d.iter().filter(|d| d.online()).filter_map(|d| d.via).map(|v| format!("{v:?}")).collect();
    if !c.is_empty() { o += &format!("channels: {}\n", c.join(" ")); }
    if let Some(t) = &*e.trouble.lock().unwrap() { o += &format!("receiving: {}\n", scrub(t)); }
    if let Some(t) = *e.inbound.lock().unwrap() { o += &format!("inbound: {t}\n"); }
    let bad: Vec<_> = h.iter().filter(|r| r.state != State::Done).take(8).collect();
    o += &format!("\n[transfers]\ntotal {}, not finished {}\n", h.len(), h.iter().filter(|r| r.state != State::Done).count());
    for r in bad { o += &format!("{} {:?} {:?} {}/{} {}\n", if r.out { "out" } else { "in" }, r.state, r.via, r.done, r.bytes, scrub(&r.why)); }
    o
}
fn system() -> String {
    #[cfg(windows)]
    { crate::win::version() }
    #[cfg(not(windows))]
    { std::fs::read_to_string("/etc/os-release").ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))).unwrap_or_else(|| std::env::consts::OS.into()) }
}

/// Перед першим запуском нової версії: копія налаштувань, довірених і ключа пристрою. Лишаємо дві останні.
/// Листування, історії й черги тут немає: очищене людиною не має лишатися в копії.
pub fn backup(dir: &Path, seen: &str) {
    if seen.is_empty() || seen == env!("CARGO_PKG_VERSION") || !seen.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') { return; }
    let all = dir.join("backup");
    let to = all.join(seen);
    if to.exists() { return; }
    // Обірвана копія не має виглядати як повна.
    let part = all.join("part");
    let _ = std::fs::remove_dir_all(&part);
    if std::fs::create_dir_all(&part).is_err() { return; }
    let ok = ["settings.json", "devices.json", "device.key", "device.crt", "windows.txt"].iter().all(|n| !dir.join(n).exists() || std::fs::copy(dir.join(n), part.join(n)).is_ok());
    if !ok || std::fs::rename(&part, &to).is_err() { let _ = std::fs::remove_dir_all(&part); return; }
    let mut v: Vec<_> = std::fs::read_dir(&all).into_iter().flatten().flatten().filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    v.sort();
    let n = v.len().saturating_sub(2);
    for (_, p) in v.into_iter().take(n) { let _ = std::fs::remove_dir_all(p); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn report_tells_no_names() {
        for (a, b) in [("не вийшло: C:\\Users\\Олена Петрівна\\звіт.docx", "не вийшло: <path>"), ("адреса 192.168.1.7:53318 мовчить", "адреса <address> мовчить"), ("open /home/olena/x failed", "open <path> failed"), ("[fe80::1]:53318", "<address>"), ("ключ b84c3eb9b84c3eb9 і 00:11:22:33:44:55", "ключ <id> і <id>"), ("лист a@b.ua", "лист <mail>"), ("called `Option::unwrap()` on a `None` value", "called `Option::unwrap()` on a `None` value")] { assert_eq!(scrub(a), b); }
    }
    #[test]
    fn old_settings_are_kept_twice() {
        let d = std::env::temp_dir().join(format!("khort-bk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("settings.json"), "1").unwrap();
        std::fs::write(d.join("chat.json"), "таємне").unwrap();
        for v in ["0.9.1", "0.10.0", "0.11.0", "../zlo", ""] { backup(&d, v); std::thread::sleep(std::time::Duration::from_millis(20)); }
        std::fs::write(d.join("settings.json"), "2").unwrap();
        backup(&d, "0.11.0");
        let mut n: Vec<_> = std::fs::read_dir(d.join("backup")).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).collect();
        n.sort();
        assert_eq!(n, ["0.10.0", "0.11.0"]);
        assert!(!d.join("backup/0.11.0/chat.json").exists(), "очищене листування не має ожити з копії");
        assert_eq!(std::fs::read_to_string(d.join("backup/0.11.0/settings.json")).unwrap(), "1", "копію до оновлення не перезаписуємо");
        let _ = std::fs::remove_dir_all(d);
    }
}
