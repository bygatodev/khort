//! Телефон без спільної мережі: чує ПК через Bluetooth, під'єднується й тримає спільний канал.
//! Радіо дає Android, а тут лише рішення, тож їх можна перевіряти без телефона.
//! Свою адресу Bluetooth Android ховає, тому дзвонить завжди телефон: ПК кличе його оголошенням «KC».
use crate::{discovery::Channel, engine::*, mux, send::Ap, DeviceId};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

/// Відкритий канал Bluetooth. both: та сторона вміє і сама відкривати з'єднання до нас.
pub struct Pipe { pub r: Box<dyn Read + Send>, pub w: Box<dyn Write + Send>, pub close: Box<dyn Fn() + Send>, pub both: bool }
pub trait Radio: Send + Sync {
    fn ready(&self) -> bool;
    /// None: не слухати; true: швидко, бо людина чекає.
    fn scan(&self, _fast: Option<bool>) {}
    /// Порожнє: мовчати.
    fn say(&self, _d: &[u8]) {}
    fn dial(&self, mac: u64) -> Option<Pipe>;
    fn spot(&self, _ssid: &str, _pass: &str) -> bool { false }
    fn unspot(&self) {}
    fn join(&self, _ssid: &str, _pass: &str) -> Vec<IpAddr> { vec![] }
    fn leave(&self) {}
}
struct Near { mac: u64, seen: Instant, who: Option<(DeviceId, String)>, asked: Option<Instant> }
#[derive(Default)]
struct State { near: HashMap<[u8; 8], Near>, links: HashMap<u64, (SocketAddr, Arc<AtomicBool>)>, /// Останнє, що ми казали: мітка щоразу для іншого знайомого, а ПК повторює ту, яку почув.
    said: std::collections::VecDeque<Vec<u8>>, /// Чули того, хто показується лише знайомим, а ми йому не знайомі.
    shy: Option<Instant> }
pub struct Air { radio: Box<dyn Radio>, eng: OnceLock<Weak<Engine>>, st: Mutex<State>, dialing: Mutex<()>, pub fast: AtomicBool, pub awake: AtomicBool }
pub fn block(p: &DeviceId) -> [u8; 8] { p.0[..8].try_into().unwrap() }
fn mac_of(v: &[u8]) -> u64 { v[2..8].iter().fold(0, |a, b| a << 8 | *b as u64) }

impl Air {
    pub fn new(radio: Box<dyn Radio>) -> Arc<Self> { Arc::new(Self { radio, eng: OnceLock::new(), st: Default::default(), dialing: Mutex::new(()), fast: AtomicBool::new(false), awake: AtomicBool::new(true) }) }
    fn e(&self) -> Option<Arc<Engine>> { self.eng.get().and_then(|e| e.upgrade()) }
    pub fn attach(self: &Arc<Self>, e: &Arc<Engine>) {
        let _ = self.eng.set(Arc::downgrade(e));
        let me = self.clone();
        std::thread::spawn(move || {
            let mut on = false;
            loop {
                {
                    let Some(e) = me.e() else { return };
                    let s = e.settings();
                    if s.near && s.bt && me.radio.ready() { on = true; me.step(&e); }
                    else if on { on = false; me.radio.say(&[]); me.radio.scan(None); *me.st.lock().unwrap() = State::default(); }
                }
                std::thread::sleep(Duration::from_secs(2));
            }
        });
    }
    fn step(&self, e: &Arc<Engine>) {
        let ad = match e.see().near {
            0 => [&b"KH"[..], &[0; 6], &block(&e.me.id)].concat(),
            1 => [&b"KT"[..], &[0; 6], &e.air_tag()[..8]].concat(),
            _ => vec![],
        };
        { let mut g = self.st.lock().unwrap(); g.said.push_front(ad.clone()); g.said.truncate(15); }
        self.radio.say(&ad);
        self.radio.scan(Some(self.fast.load(SeqCst)));
        let known = e.devices();
        let ask = {
            let mut g = self.st.lock().unwrap();
            g.near.retain(|_, n| n.seen.elapsed() < Duration::from_secs(30));
            for (k, n) in g.near.iter_mut().filter(|(_, n)| n.who.is_none()) { n.who = known.iter().find(|d| !d.localsend && block(&d.id) == *k).map(|d| (d.id, d.name.clone())); }
            for n in g.near.values() { if let Some((id, _)) = &n.who { learn(e, *id, n.mac); } }
            // Кого не знаємо, питаємо раз на хвилину й лише поки телефон у руках.
            let x = g.near.iter_mut().find(|(_, n)| n.who.is_none() && n.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(60))).filter(|_| self.awake.load(SeqCst));
            x.map(|(k, n)| { n.asked = Some(Instant::now()); (*k, n.mac) })
        };
        let Some((k, mac)) = ask else { return };
        let Some(a) = self.link(mac) else { return };
        let Some(id) = e.who(a).filter(|i| block(i) == k) else { return };
        let name = e.name_at(a, id).unwrap_or_else(|| "khort".into());
        if let Some(n) = self.st.lock().unwrap().near.get_mut(&k) { n.who = Some((id, name)); }
    }
    /// Почули оголошення: два знаки, адреса Bluetooth, вісім байтів id або мітки.
    pub fn heard(self: &Arc<Self>, v: &[u8]) {
        if v.len() != 16 { return; }
        let Some(e) = self.e() else { return };
        let (mut mac, mut id) = (mac_of(v), <[u8; 8]>::try_from(&v[8..]).unwrap());
        let mut who = None;
        match &v[..2] {
            b"KC" => {
                // ПК кличе саме нас: він повторив те, що ми про себе кажемо.
                let mut g = self.st.lock().unwrap();
                if mac == 0 || !g.said.iter().any(|s| s.len() == 16 && s[8..] == v[8..]) || g.links.get(&mac).is_some_and(|l| !l.1.load(SeqCst)) { return; }
                g.links.remove(&mac);
                drop(g);
                let Ok(g) = self.dialing.try_lock() else { return };
                drop(g);
                let me = self.clone();
                std::thread::spawn(move || { me.link(mac); });
                return;
            }
            b"KT" => {
                let Some((i, k)) = e.whose(&id).and_then(|i| Some((i, e.known(i)?))) else { self.st.lock().unwrap().shy = Some(Instant::now()); return };
                if k.bt == 0 { return; }
                mac = k.bt;
                id = block(&i);
                who = Some((i, k.name));
            }
            b"KH" => {}
            _ => return,
        }
        // Нуль: це інший телефон, до нього звідси не додзвонитись.
        if mac == 0 || id == block(&e.me.id) { return; }
        let mut g = self.st.lock().unwrap();
        if g.near.len() >= 64 && !g.near.contains_key(&id) { return; }
        let n = g.near.entry(id).or_insert(Near { mac, seen: Instant::now(), who: None, asked: None });
        n.mac = mac;
        n.seen = Instant::now();
        if who.is_some() { n.who = who; }
    }
    /// Поруч є khort, який показується лише знайомим.
    pub fn shy(&self) -> bool { self.st.lock().unwrap().shy.is_some_and(|t| t.elapsed() < Duration::from_secs(20)) }
    fn link(&self, mac: u64) -> Option<SocketAddr> {
        // Два дзвінки водночас Bluetooth не витримує, а другий зазвичай туди ж.
        let _one = self.dialing.lock().unwrap();
        if let Some((a, dead)) = self.st.lock().unwrap().links.get(&mac) { if !dead.load(SeqCst) { return Some(*a); } }
        let p = self.radio.dial(mac)?;
        let to = self.e()?.port();
        let l = mux::link(p.r, p.w, 0, p.both.then_some(([127, 0, 0, 1], to).into()), p.close).ok()?;
        self.st.lock().unwrap().links.insert(mac, l.clone());
        Some(l.0)
    }
}
/// Знайомий згодом показуватиметься без адреси, тож запам'ятовуємо її.
pub fn learn(e: &Engine, id: DeviceId, mac: u64) { if mac != 0 && e.known(id).is_some_and(|k| k.trusted && k.bt != mac) { e.edit(id, "", |k| k.bt = mac); } }

pub struct Phone(pub Arc<Air>);
impl Platform for Phone {
    fn bluetooth(&self, id: DeviceId) -> Option<SocketAddr> { let mac = self.0.st.lock().unwrap().near.get(&block(&id)).map(|n| n.mac)?; self.0.link(mac) }
    fn bluetooth_at(&self, mac: u64) -> Option<SocketAddr> { if self.0.radio.ready() { self.0.link(mac) } else { None } }
    fn near(&self) -> Vec<(DeviceId, String, Channel)> { self.0.st.lock().unwrap().near.values().filter_map(|n| n.who.clone()).map(|(i, n)| (i, n, Channel::Bluetooth)).collect() }
    fn hotspot(&self) -> Option<Ap> {
        let r: String = crate::wire::random().iter().map(|b| format!("{b:02x}")).collect();
        let (ssid, pass) = (format!("DIRECT-kh-{}", &r[..6]), r[8..24].to_string());
        if !self.0.radio.spot(&ssid, &pass) { return None; }
        struct Keep(Arc<Air>);
        impl Drop for Keep { fn drop(&mut self) { self.0.radio.unspot(); } }
        Some(Ap { ssid, pass, keep: Box::new(Keep(self.0.clone())) })
    }
    fn join(&self, ssid: &str, pass: &str) -> Vec<IpAddr> { if ours(ssid, pass) { self.0.radio.join(ssid, pass) } else { vec![] } }
    fn leave(&self) { self.0.radio.leave(); }
}
/// Назва й пароль приходять від іншого пристрою, тож пускаємо лише такі, які створює сам khort.
pub fn ours(ssid: &str, pass: &str) -> bool {
    let ok = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric());
    (ssid.strip_prefix("khort-").is_some_and(|s| matches!(s.len(), 6 | 26) && ok(s)) || ssid.strip_prefix("DIRECT-kh-").is_some_and(|s| s.len() == 6 && ok(s))) && (12..=63).contains(&pass.len()) && ok(pass)
}
