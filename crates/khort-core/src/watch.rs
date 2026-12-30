//! Папка, що надсилає сама: нове з неї йде вибраному довіреному. Старе, що вже лежало, не чіпаємо.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Що вже бачили: назва, розмір і час зміни.
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Seen { pub dir: PathBuf, pub files: BTreeMap<String, (u64, u64)>, #[serde(skip)] wait: BTreeMap<String, (u64, u64)> }

/// Недописане й службове: браузери й камери спершу пишуть у такі назви.
fn draft(n: &str) -> bool {
    let l = n.to_lowercase();
    n.starts_with(['.', '~']) || ["part", "partial", "crdownload", "download", "tmp", "temp", "pending", "opdownload"].iter().any(|e| l.rsplit('.').next() == Some(e)) || matches!(l.as_str(), "thumbs.db" | "desktop.ini")
}
impl Seen {
    /// Нове й уже дописане: двічі поспіль однакове. Перша зустріч із папкою лише запам'ятовує, що там є.
    pub fn look(&mut self, dir: &Path) -> std::io::Result<Vec<PathBuf>> {
        let mut now = BTreeMap::new();
        let list = match std::fs::read_dir(dir) {
            // Камера ще не зробила жодного знімка: теки немає, тож перше ж фото буде новим.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && self.dir != dir => { *self = Self { dir: dir.into(), ..Default::default() }; return Ok(vec![]); }
            x => x?,
        };
        for e in list.flatten() {
            let (Ok(n), Ok(m)) = (e.file_name().into_string(), e.metadata()) else { continue };
            if !m.is_file() || m.len() == 0 || draft(&n) { continue; }
            now.insert(n, (m.len(), m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())));
            if now.len() >= 50_000 { break; }
        }
        if self.dir != dir { *self = Self { dir: dir.into(), files: now, wait: Default::default() }; return Ok(vec![]); }
        // Зниклого не забуваємо: якщо доступ до папки забрали й повернули, старі фото не мають піти всі разом.
        if self.files.len() > 100_000 { self.files.retain(|n, _| now.contains_key(n)); }
        let fresh: BTreeMap<_, _> = now.into_iter().filter(|(n, v)| self.files.get(n) != Some(v)).collect();
        let ready: Vec<_> = fresh.iter().filter(|(n, v)| self.wait.get(*n) == Some(v)).map(|(n, v)| (n.clone(), *v)).collect();
        self.wait = fresh;
        for (n, v) in &ready { self.files.insert(n.clone(), *v); self.wait.remove(n); }
        Ok(ready.into_iter().map(|(n, _)| dir.join(n)).collect())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_new_and_finished() {
        let d = std::env::temp_dir().join(format!("khort-watch-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let put = |n: &str, t: &str| std::fs::write(d.join(n), t).unwrap();
        put("старе.jpg", "1");
        let mut s = Seen::default();
        assert!(s.look(&d).unwrap().is_empty());
        put("нове.jpg", "12"); put("качається.crdownload", "12"); put("порожнє.txt", "");
        assert!(s.look(&d).unwrap().is_empty(), "ще може дописуватись");
        put("нове.jpg", "1234");
        assert!(s.look(&d).unwrap().is_empty(), "щойно змінилось");
        assert_eq!(s.look(&d).unwrap(), [d.join("нове.jpg")]);
        assert!(s.look(&d).unwrap().is_empty(), "вдруге не шлемо");
        std::fs::rename(d.join("старе.jpg"), d.join("~старе")).unwrap();
        assert!(s.look(&d).unwrap().is_empty());
        std::fs::rename(d.join("~старе"), d.join("старе.jpg")).unwrap();
        assert!(s.look(&d).unwrap().is_empty() && s.look(&d).unwrap().is_empty(), "зникло й повернулось те саме");
        // Після перезапуску пам'ятаємо те саме.
        let mut s: Seen = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert!(s.look(&d).unwrap().is_empty() && s.look(&d).unwrap().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
        assert!(s.look(&d).is_err());
        // Папки ще немає: перший же файл у ній новий.
        let mut s = Seen::default();
        assert!(s.look(&d).unwrap().is_empty());
        std::fs::create_dir_all(&d).unwrap(); put("перше.jpg", "1");
        assert!(s.look(&d).unwrap().is_empty());
        assert_eq!(s.look(&d).unwrap(), [d.join("перше.jpg")]);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
