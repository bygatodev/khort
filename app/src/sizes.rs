//! Розмір, місце й розгорнутість вікон, які людина вибрала сама. Окремо для кожного виду, у файлі поруч із налаштуваннями.
//! Розмір лежить у точках (не залежить від масштабу екрана), місце в пікселях (спільне для всіх моніторів).
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex};

type Two = [f32; 2];
#[derive(Default)]
struct Kept { file: PathBuf, all: BTreeMap<String, Two>, still: BTreeMap<String, (Two, f64)> }
static KEPT: Mutex<Option<Kept>> = Mutex::new(None);
/// «full 900 700» це розмір, «@full -1200 40» місце, «!full 1 0» розгорнуто.
fn parse(t: &str) -> BTreeMap<String, Two> {
    // Зіпсований рядок пропускаємо: гірше за звичайний розмір не буде.
    t.lines().take(40).filter_map(|l| {
        let mut p = l.split_whitespace();
        let n = p.next()?.to_string();
        let v = [p.next()?.parse::<f32>().ok()?, p.next()?.parse::<f32>().ok()?];
        let ok = |x: &f32| x.is_finite() && match n.as_bytes()[0] { b'@' => x.abs() < 30_000.0, b'!' => (0.0..=1.0).contains(x), _ => (100.0..=10_000.0).contains(x) };
        v.iter().all(ok).then_some((n, v))
    }).collect()
}
pub fn open(file: PathBuf) { let all = parse(&std::fs::read_to_string(&file).unwrap_or_default()); *KEPT.lock().unwrap() = Some(Kept { file, all, ..Default::default() }); }
pub fn get(id: &str) -> Option<Two> { KEPT.lock().unwrap().as_ref()?.all.get(id).copied() }
pub fn place(id: &str) -> Option<Two> { get(&format!("@{id}")) }
pub fn full(id: &str) -> bool { get(&format!("!{id}")).is_some_and(|v| v[0] > 0.5) }
pub fn any() -> bool { KEPT.lock().unwrap().as_ref().is_some_and(|k| !k.all.is_empty()) }
pub fn reset() { if let Some(k) = KEPT.lock().unwrap().as_mut() { k.all.clear(); k.still.clear(); let _ = std::fs::remove_file(&k.file); } }
/// Викликати щокадру. true: нове значення простояло пів секунди (людина відпустила край) і записане.
fn note(id: String, usual: Two, now: Two, time: f64) -> bool {
    let mut g = KEPT.lock().unwrap();
    let Some(k) = g.as_mut() else { return false };
    let near = if id.starts_with('!') { 0.5 } else { 2.0 };
    let far = |a: Two, b: Two| (a[0] - b[0]).abs() > near || (a[1] - b[1]).abs() > near;
    let s = k.still.entry(id.clone()).or_insert((now, time));
    if far(s.0, now) { *s = (now, time); return false; }
    if time - s.1 < 0.6 || !far(k.all.get(&id).copied().unwrap_or(usual), now) { return false; }
    k.all.insert(id, now);
    let t: String = k.all.iter().map(|(n, v)| format!("{n} {:.0} {:.0}\n", v[0], v[1])).collect();
    let _ = std::fs::write(&k.file, t);
    true
}
pub fn see(id: &str, usual: Two, size: Two, time: f64) -> bool { size.iter().all(|v| *v >= 100.0) && note(id.into(), usual, size, time) }
pub fn see_place(id: &str, usual: Two, at: Two, time: f64) -> bool { at.iter().all(|v| v.abs() < 30_000.0) && note(format!("@{id}"), usual, at, time) }
pub fn see_full(id: &str, on: bool, time: f64) -> bool { note(format!("!{id}"), [0.0, 0.0], [on as u8 as f32, 0.0], time) }
/// Вікно щойно з'явилося: попередні спостереження вже не про нього.
pub fn anew(id: &str) { if let Some(k) = KEPT.lock().unwrap().as_mut() { for p in ["", "@", "!"] { k.still.remove(&format!("{p}{id}")); } } }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_what_was_dragged() {
        assert_eq!(parse("full 900 700\nмотлох\nchat NaN 3\nsmall 380 99999\nchat 400 600\n@full -1200 40\n@chat 99999 0\n!full 1 0\n!x 7 0"), BTreeMap::from([("full".to_string(), [900.0, 700.0]), ("chat".to_string(), [400.0, 600.0]), ("@full".to_string(), [-1200.0, 40.0]), ("!full".to_string(), [1.0, 0.0])]));
        let f = std::env::temp_dir().join(format!("khort-sizes-{}", std::process::id())); open(f.clone()); let u = [960.0, 640.0];
        assert!(!see("full", u, u, 0.0) && !see("full", u, u, 5.0) && !any(), "звичайний розмір не записуємо");
        assert!(!see("full", u, [700.0, 500.0], 6.0) && !see("full", u, [700.0, 500.0], 6.2), "ще тягне"); assert!(see("full", u, [700.0, 500.0], 7.0));
        assert!(!see_place("full", [10.0, 10.0], [-900.0, 30.0], 8.0) && see_place("full", [10.0, 10.0], [-900.0, 30.0], 9.0));
        assert!(!see_place("full", [10.0, 10.0], [-32000.0, -32000.0], 10.0) && !see_place("full", [10.0, 10.0], [-32000.0, -32000.0], 12.0), "згорнуте вікно Windows тримає далеко за екраном");
        assert!(!see_full("full", true, 13.0) && see_full("full", true, 14.0));
        open(f.clone()); assert_eq!((get("full"), place("full"), full("full"), full("chat")), (Some([700.0, 500.0]), Some([-900.0, 30.0]), true, false)); reset(); assert!(!any() && !f.exists());
    }
}
