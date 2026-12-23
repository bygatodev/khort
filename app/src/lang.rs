//! Мова інтерфейсу. Тексти в коді українські, тут їхні англійські відповідники. Щоб додати мову, досить ще однієї таблиці.
//! Повідомлення рушія приходять уже готовими рядками, тож їх перекладає `msg` під час показу.
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

static EN: AtomicBool = AtomicBool::new(false);
pub fn english() -> bool { EN.load(Ordering::Relaxed) }
/// `uk`, `en` або будь-що інше - мова системи.
pub fn set(code: &str) {
    EN.store(match code { "uk" => false, "en" => true, _ => !system_is_ukrainian() }, Ordering::Relaxed);
}
fn system_is_ukrainian() -> bool {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" { fn GetUserDefaultUILanguage() -> u16; }
        unsafe { GetUserDefaultUILanguage() & 0x3ff == 0x22 }
    }
    #[cfg(not(windows))]
    { ["LC_ALL", "LC_MESSAGES", "LANG"].iter().find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty())).is_some_and(|l| l.starts_with("uk")) }
}

fn table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    T.get_or_init(|| WORDS.iter().copied().collect())
}
pub fn tr(s: &'static str) -> &'static str { if english() { table().get(s).copied().unwrap_or(s) } else { s } }
/// Шаблон із `{}`: підставляє значення по черзі.
pub fn tf(s: &'static str, args: &[&dyn Display]) -> String {
    let mut parts = tr(s).split("{}");
    let mut o = parts.next().unwrap_or_default().to_string();
    for (i, p) in parts.enumerate() {
        if let Some(a) = args.get(i) { o += &a.to_string(); }
        o += p;
    }
    o
}
/// Готовий рядок від рушія: шукаємо цілком, потім за шаблонами з одним `{}`.
pub fn msg(s: &str) -> String {
    if !english() { return s.into(); }
    if let Some(t) = table().get(s) { return (*t).into(); }
    WORDS.iter().filter_map(|(k, v)| {
        let (a, b) = k.split_once("{}").filter(|x| !x.1.contains("{}") && !x.0.is_empty())?;
        let x = s.strip_prefix(a)?.strip_suffix(b)?;
        Some(v.replacen("{}", &msg(x), 1))
    }).next().unwrap_or_else(|| s.into())
}

include!("words.rs");
#[cfg(test)]
pub fn has(s: &str) -> bool { table().contains_key(s) }
