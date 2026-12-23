//! Імена файлів від чужого пристрою: нічого не може вийти за межі теки отримання.
use std::path::{Path, PathBuf};

/// Повертає шлях, безпечний на Windows, або None, якщо він намагається вийти з теки.
pub fn safe(path: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    if path.len() > 4096 { return None; }
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains('\\') { return None; }
        out.push(clean(part));
    }
    Some(out)
}
/// Невидимі знаки напрямку тексту: з ними «фотоgpj.exe» виглядає як «фотоexe.jpg».
fn tricky(c: char) -> bool { c.is_control() || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}') }
/// Назва від чужого пристрою, безпечна для показу.
pub fn plain(s: &str, max: usize) -> String { s.chars().map(|c| if tricky(c) { '_' } else { c }).take(max).collect() }
fn clean(p: &str) -> String {
    let mut s: String = p.chars().map(|c| if tricky(c) || r#"<>:"|?*"#.contains(c) { '_' } else { c }).collect();
    while s.ends_with(['.', ' ']) { s.pop(); }
    if s.is_empty() { s.push('_'); }
    let stem = s.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let dev = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4
            && stem.chars().last().is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c)));
    if dev { s.insert(0, '_'); }
    s
}
/// «фото.jpg» → «фото (2).jpg», якщо таке ім'я вже зайняте.
pub fn free(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    if p.symlink_metadata().is_err() { return p; }
    let (stem, ext) = match name.rfind('.') { Some(i) if i > 0 => name.split_at(i), _ => (name, "") };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| p.symlink_metadata().is_err()).unwrap()
}
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Dup { Rename, Replace, Skip, /// Питає людину перед отриманням. Якщо спитати не вийшло, перейменовує.
    Ask }
/// Переносить один готовий файл або теку з тимчасового місця. None: пропущено, бо вже є.
pub fn place(from: &Path, dir: &Path, name: &str, dup: Dup) -> std::io::Result<Option<PathBuf>> {
    let to = dir.join(name);
    let there = to.symlink_metadata();
    if there.is_err() || matches!(dup, Dup::Rename | Dup::Ask) {
        let to = free(dir, name);
        std::fs::rename(from, &to)?;
        return Ok(Some(to));
    }
    let (new, old) = (from.symlink_metadata()?, there?);
    if new.is_dir() && old.is_dir() {
        for e in std::fs::read_dir(from)? { let e = e?; place(&e.path(), &to, &e.file_name().to_string_lossy(), dup)?; }
        return Ok(Some(to));
    }
    if dup == Dup::Skip { return Ok(None); }
    // Файл замість теки чи навпаки: чуже не видаляємо, кладемо поруч.
    let to = if new.is_file() && old.is_file() { to } else { free(dir, name) };
    std::fs::rename(from, &to)?;
    Ok(Some(to))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn escape_is_refused() {
        for p in ["../a", "a/../../b", "/etc/x", "a\\..\\b", "", "a//b", "./a"] { assert!(safe(p).is_none(), "{p}"); }
        assert_eq!(safe("тека/фото.jpg").unwrap(), Path::new("тека").join("фото.jpg"));
    }
    #[test]
    fn windows_names() {
        assert_eq!(safe("C:evil").unwrap(), Path::new("C_evil"));
        assert_eq!(safe("a.txt:stream").unwrap(), Path::new("a.txt_stream"));
        assert_eq!(safe("nul.txt").unwrap(), Path::new("_nul.txt"));
        assert_eq!(safe("com1").unwrap(), Path::new("_com1"));
        assert_eq!(safe("фото\u{202e}gpj.exe").unwrap(), Path::new("фото_gpj.exe"));
        assert_eq!(safe("x. .").unwrap(), Path::new("x"));
    }
}
