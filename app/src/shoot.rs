//! «Зняти для ПК»: відкриваємо звичайну камеру телефона, а все нове, що вона зняла, одразу йде на вибраний ПК.
//! Після повернення питаємо, чи лишати зняте в телефоні. Стираємо лише те, що ПК отримав повністю.
use crate::*;
use khort_core::engine::State;
use khort_core::{DeviceId, Payload};
use std::time::Instant;

pub struct Shot { pub id: i64, pub path: PathBuf, size: u64, uid: Option<u64>, /// true: вже на ПК; false: не вийшло.
    pub ok: Option<bool> }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum At { /// Людина знімає.
    Camera, /// Повернулась: питаємо, де лишити.
    Ask, /// Лишаємо в телефоні, досилаємо останнє.
    Keep, /// «Лише на ПК»: чекаємо, поки все дійде.
    Only, /// Android питає, чи справді видалити.
    Erase }
pub struct Shoot { pub to: DeviceId, pub name: String, pub at: At, pub shots: Vec<Shot>, pub hidden: bool, left: bool, fresh: Instant }
pub static NOW: Mutex<Option<Shoot>> = Mutex::new(None);
/// Забули повернутись: далі знімають уже не для ПК.
const IDLE: Duration = Duration::from_secs(15 * 60);
/// Камера дописує відео вже після того, як її закрили.
const LATE: Duration = Duration::from_secs(12);

impl Shoot {
    pub fn new(to: DeviceId, name: &str) -> Self { Self { to, name: name.into(), at: At::Camera, shots: vec![], hidden: false, left: false, fresh: Instant::now() } }
    /// Один крок. Повертає файли, які пора надіслати, і чи варто дивитися далі.
    fn step(&mut self, seen: bool, now: Instant, list: Vec<(i64, PathBuf, u64)>) -> Vec<(i64, PathBuf)> {
        if self.at == At::Camera {
            if !seen { self.left = true; }
            else if self.left { self.at = At::Ask; self.fresh = now; }
            else if now.duration_since(self.fresh) > IDLE { self.at = At::Ask; }
            if !seen && now.duration_since(self.fresh) > IDLE { self.at = At::Ask; }
        }
        let mut go = vec![];
        for (id, path, size) in list {
            match self.shots.iter_mut().find(|s| s.id == id) {
                None => { if self.looks(now) { self.fresh = if self.at == At::Camera { now } else { self.fresh }; self.shots.push(Shot { id, path, size, uid: None, ok: None }); } }
                // Файл росте, поки камера його пише: чекаємо, доки двічі поспіль буде однаковий.
                Some(s) if s.uid.is_none() && s.ok.is_none() => if s.size == size && size > 0 { go.push((id, s.path.clone())); } else { s.size = size; },
                _ => {}
            }
        }
        go
    }
    fn looks(&self, now: Instant) -> bool { self.at == At::Camera || now.duration_since(self.fresh) < LATE }
    pub fn settled(&self) -> bool { !self.looks(Instant::now()) && self.shots.iter().all(|s| s.ok.is_some()) }
    pub fn late(&self) -> bool { self.looks(Instant::now()) }
    pub fn count(&self) -> (usize, usize, usize) { (self.shots.len(), self.shots.iter().filter(|s| s.ok == Some(true)).count(), self.shots.iter().filter(|s| s.ok == Some(false)).count()) }
}

pub fn start(e: &Arc<Engine>, sh: &Arc<Shared>, to: DeviceId, name: &str) {
    *NOW.lock().unwrap() = Some(Shoot::new(to, name));
    static ON: AtomicBool = AtomicBool::new(false);
    if !ON.swap(true, SeqCst) {
        let (e, sh) = (e.clone(), sh.clone());
        std::thread::spawn(move || {
            loop {
                let Some(look) = NOW.lock().unwrap().as_ref().map(|s| s.late() || s.shots.iter().any(|x| x.uid.is_none() && x.ok.is_none())) else { break };
                let list = if look { droid::shots().into_iter().map(|(i, p)| { let z = std::fs::metadata(&p).map_or(0, |m| m.len()); (i, p, z) }).collect() } else { vec![] };
                let mut g = NOW.lock().unwrap();
                let Some(s) = g.as_mut() else { break };
                // Кожен файл окремо: тоді «надіслано» завжди означає саме цей файл.
                for (id, p) in s.step(sh.visible.load(SeqCst), Instant::now(), list) {
                    let u = e.send(&[s.to], Payload::Files(vec![p]));
                    if let Some(x) = s.shots.iter_mut().find(|x| x.id == id) { x.uid = u.first().copied(); if x.uid.is_none() { x.ok = Some(false); } }
                }
                let all = e.transfers();
                for x in s.shots.iter_mut().filter(|x| x.ok.is_none()) {
                    if let Some(t) = x.uid.and_then(|u| all.iter().find(|t| t.uid == u)) { x.ok = match t.state { State::Done => Some(true), _ if t.live() => None, _ => Some(false) }; }
                }
                drop(g);
                sh.repaint();
                std::thread::sleep(Duration::from_millis(1000));
            }
            ON.store(false, SeqCst);
        });
    }
    droid::shoot();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_finished_shots_go_and_only_during_the_session() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let f = |i: i64, z| (i, PathBuf::from(format!("{i}.jpg")), z);
        let mut s = Shoot::new(DeviceId([1; 32]), "ПК");
        assert!(s.step(true, at(0), vec![]).is_empty());
        assert_eq!(s.at, At::Camera, "ще не відкрилась камера");
        assert!(s.step(false, at(1), vec![f(1, 0)]).is_empty());
        assert!(s.step(false, at(2), vec![f(1, 10)]).is_empty());
        assert!(s.step(false, at(3), vec![f(1, 20)]).is_empty(), "ще росте");
        assert_eq!(s.step(false, at(4), vec![f(1, 20)]).len(), 1);
        s.shots[0].uid = Some(7);
        assert!(s.step(false, at(5), vec![f(1, 20)]).is_empty(), "двічі не шлемо");
        // Повернулись, а відео з'явилось трохи пізніше.
        s.step(true, at(6), vec![f(1, 20)]);
        assert_eq!(s.at, At::Ask);
        s.step(true, at(8), vec![f(2, 5)]);
        assert_eq!(s.step(true, at(9), vec![f(2, 5)]).len(), 1);
        s.shots[1].uid = Some(8);
        // А зняте потім уже не для ПК.
        s.step(true, at(60), vec![f(3, 5)]);
        assert_eq!(s.shots.len(), 2);
        // Не повернулись за 15 хвилин: теж кінець.
        let mut s = Shoot::new(DeviceId([1; 32]), "ПК");
        s.step(false, at(1), vec![]);
        s.step(false, at(1000), vec![f(9, 5)]);
        assert!(s.at == At::Ask && s.shots.is_empty());
    }
}
