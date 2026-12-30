//! Пошук у мережі. Працює на кожному адаптері окремо, тож і через кабель напряму (169.254.x.x).
//! Оголошення не захищені: вони лише кажуть «спробуй тут», а справжність перевіряє TLS.
use crate::DeviceId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, UdpSocket};
use std::sync::{atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 53, 18);
/// Те саме для IPv6, лише в межах своєї мережі.
const GROUP6: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0x53, 0x18);
#[derive(Serialize, Deserialize, Clone)]
struct Hey { khort: u32, id: String, name: String, port: u16, ask: bool,
    /// Через що підключено того, хто оголошує: «wifi», «vpn» або порожньо.
    #[serde(default)] net: String,
    /// Замість id, коли видно лише довіреним.
    #[serde(default)] tag: String,
    /// По мітці для кожного знайомого, з ключа пари. Доповнено випадковими, щоб не видно було, скільки їх.
    #[serde(default)] tags: Vec<String>,
    /// Що це за пристрій: «phone», «laptop» або порожньо. Старі версії цього поля не знають.
    #[serde(default)] kind: String }

#[derive(Clone, Debug)]
pub struct Found { pub id: DeviceId, pub kind: String, pub name: String, pub addrs: Vec<(SocketAddr, Instant)> }

/// Яким шляхом іде з'єднання. Порядок = від найкращого.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Channel { Cable, Lan, Wifi, Hotspot, /// Поруч, але ще не з'єднано: khort сам підніме точку доступу.
    Direct, Vpn, Bluetooth }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Lan, Wifi, Vpn }
/// Операційна система каже, який адаптер за якою адресою.
static KINDS: OnceLock<fn() -> Vec<(IpAddr, Kind)>> = OnceLock::new();
pub fn set_kinds(f: fn() -> Vec<(IpAddr, Kind)>) { let _ = KINDS.set(f); }
/// Види мереж живуть рівно стільки, скільки список адаптерів, з якого їх узято.
fn kinds() -> HashMap<IpAddr, Kind> {
    let mut now: Vec<IpAddr> = crate::adapters().iter().map(|i| i.ip()).collect();
    now.sort();
    let mut g = KEPT.lock().unwrap();
    if let Some((a, k)) = g.as_ref() { if *a == now { return k.clone(); } }
    let k: HashMap<_, _> = KINDS.get().map(|f| f().into_iter().collect()).unwrap_or_default();
    *g = Some((now, k.clone()));
    k
}
#[allow(clippy::type_complexity)]
static KEPT: Mutex<Option<(Vec<IpAddr>, HashMap<IpAddr, Kind>)>> = Mutex::new(None);
pub(crate) fn forget_kinds() { *KEPT.lock().unwrap() = None; }
fn is_vpn(i: Ipv4Addr) -> bool { let o = i.octets(); o[0] == 100 && (64..128).contains(&o[1]) }
/// Точка доступу, яку на час передачі підняв khort: у Windows це 137, в Android 49.
pub fn is_spot(i: Ipv4Addr) -> bool { let o = i.octets(); o[..2] == [192, 168] && matches!(o[2], 137 | 49) }
/// Який це пристрій: каже оболонка під час запуску.
static ME: OnceLock<&'static str> = OnceLock::new();
pub fn set_me(k: &'static str) { let _ = ME.set(k); }
/// Що відомо про адреси сусідів: через Wi-Fi вони чи через VPN.
static HINTS: Mutex<Option<HashMap<IpAddr, Kind>>> = Mutex::new(None);
fn hint(ip: IpAddr, k: Kind) { let mut g = HINTS.lock().unwrap(); let m = g.get_or_insert_default(); if m.len() < 4096 || m.contains_key(&ip) { m.insert(ip, k); } }
/// Кому показуватись. 0: усім, 1: лише довіреним, 2: нікому.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct See { pub lan: u8, pub near: u8, pub vpn: u8, pub hide: bool, /// Захищений режим: незнайомцям не відповідаємо зовсім.
    pub quiet: bool }
/// Знайомий і ключ пари, якщо він уже є. Без ключа впізнаємо по-старому, за id.
pub type Friend = (DeviceId, Option<[u8; 32]>);
/// Чия це мітка.
pub fn whose(t: &[u8], f: &[Friend]) -> Option<DeviceId> {
    let keys: Vec<_> = f.iter().filter_map(|f| Some((f.0, f.1?))).collect();
    crate::guard::whose(t, &keys).or_else(|| crate::near::whose(t, &f.iter().filter(|f| f.1.is_none()).map(|f| f.0).collect::<Vec<_>>()))
}
fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
fn unhex(s: &str) -> Vec<u8> { s.as_bytes().chunks_exact(2).filter_map(|x| u8::from_str_radix(std::str::from_utf8(x).ok()?, 16).ok()).collect() }
/// Міст Bluetooth живе на 127.0.0.2, тож його видно за адресою.
pub const BT_BRIDGE: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);
pub fn is_bluetooth(a: &SocketAddr) -> bool { a.ip() == std::net::IpAddr::V4(BT_BRIDGE) }
pub fn channel(a: &SocketAddr) -> Channel {
    let hinted = |i: IpAddr| match HINTS.lock().unwrap().as_ref().and_then(|m| m.get(&i)) { Some(Kind::Wifi) => Channel::Wifi, Some(Kind::Vpn) => Channel::Vpn, _ => Channel::Lan };
    let i = match a.ip().to_canonical() { IpAddr::V4(i) => i, i => return hinted(i) };
    if i == BT_BRIDGE { Channel::Bluetooth }
    else if i.is_link_local() { Channel::Cable }
    else if is_spot(i) { Channel::Hotspot }
    // Tailscale та інші мережі 100.64.0.0/10.
    else if is_vpn(i) { Channel::Vpn }
    else { hinted(IpAddr::V4(i)) }
}
/// Від найкращої до найгіршої, без повторів.
pub fn rank(mut v: Vec<SocketAddr>) -> Vec<SocketAddr> {
    // За однакового шляху звична адреса перша: IPv6 іноді вимкнено посеред дороги.
    v.sort_by_key(|a| (channel(a), a.is_ipv6()));
    v.dedup();
    v
}

/// Власне випадкове число для доповнення міток, поки програма працює.
static PAD: OnceLock<[u8; 32]> = OnceLock::new();
type Hail = Arc<dyn Fn(IpAddr, Kind, bool) -> Option<Vec<u8>> + Send + Sync>;
pub struct Discovery { sock: UdpSocket, hail: Hail, udp: u16, /// Скільки мережі вже обійдено, у відсотках. 100: не шукаємо.
    swept: Arc<AtomicU32>, seen: Arc<Mutex<HashMap<DeviceId, Found>>>, stop: Arc<AtomicBool>, name: Arc<Mutex<String>>, now: Arc<AtomicBool>, see: Arc<Mutex<See>>, known: Arc<Mutex<Vec<Friend>>> }
impl Discovery {
    /// tcp: порт отримання (0: лише шукаємо); udp: порт оголошень (звичайно crate::PORT).
    pub fn start(id: DeviceId, name: &str, tcp: u16, udp: u16) -> io::Result<Self> {
        let s = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
        s.set_reuse_address(true)?;
        s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, udp)).into())?;
        let s: UdpSocket = s.into();
        s.set_read_timeout(Some(Duration::from_millis(500)))?;
        let seen: Arc<Mutex<HashMap<DeviceId, Found>>> = Default::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (nm, now) = (Arc::new(Mutex::new(name.to_string())), Arc::new(AtomicBool::new(false)));
        let (see, known): (Arc<Mutex<See>>, Arc<Mutex<Vec<Friend>>>) = Default::default();
        let (see2, known2, nm2) = (see.clone(), known.clone(), nm.clone());
        let (see3, known3) = (see.clone(), known.clone());
        // None: на цьому адаптері мовчимо.
        let hey: Hail = Arc::new(move |ours: IpAddr, k: Kind, ask: bool| -> Option<Vec<u8>> {
            let s = *see.lock().unwrap();
            let spot = matches!(ours, IpAddr::V4(a) if is_spot(a));
            // У точці доступу khort зібрались саме для цього, там мовчати не можна.
            let mode = if spot { s.near.min(1) } else if k == Kind::Vpn { s.vpn } else { s.lan };
            let name = if s.hide { "khort".into() } else { nm.lock().unwrap().chars().take(60).collect() };
            let net = match k { Kind::Wifi => "wifi", Kind::Vpn => "vpn", Kind::Lan => "" }.into();
            let kind = ME.get().copied().unwrap_or_default().to_string();
            let h = match mode {
                0 => Hey { khort: 1, id: id.to_string(), name, port: tcp, ask, net, tag: String::new(), tags: vec![], kind },
                1 => {
                    let (f, hour) = (known3.lock().unwrap().clone(), crate::near::hour());
                    let mut tags: Vec<String> = f.iter().filter_map(|f| f.1).take(64).map(|k| hex(&crate::guard::tag(&k, &id, hour)[..8])).collect();
                    let pad = |i: usize| hex(&blake3::Hasher::new_derive_key("khort 2 pad").update(&PAD.get_or_init(crate::wire::random)[..]).update(&hour.to_le_bytes()).update(&[i as u8]).finalize().as_bytes()[..8]);
                    for i in 0.. { if tags.len().is_multiple_of(8) && !tags.is_empty() { break; } tags.push(pad(i)); }
                    tags.sort();
                    // Мітку за id чує кожен, хто колись дізнався id, тож лишаємо її тільки для старих версій.
                    let tag = if !s.quiet && f.iter().any(|f| f.1.is_none()) { hex(&crate::near::tag(&id, hour)) } else { String::new() };
                    Hey { khort: 1, id: String::new(), name: String::new(), port: tcp, ask, net, tag, tags, kind: if s.quiet { String::new() } else { kind } }
                }
                _ => return None,
            };
            Some(serde_json::to_vec(&h).unwrap())
        });
        let swept = Arc::new(AtomicU32::new(100));
        six(id, udp, hey.clone(), seen.clone(), known.clone(), see3.clone(), stop.clone(), now.clone());
        let d = Self { sock: s.try_clone()?, hail: hey.clone(), udp, swept: swept.clone(), seen: seen.clone(), stop: stop.clone(), name: nm2, now: now.clone(), see: see2, known: known2 };
        std::thread::spawn(move || {
            let mut next = Instant::now();
            let mut buf = [0; 4096];
            let mut nets: Vec<Net> = vec![];
            // Кого вже чули: питаємо прямо, бо розсилку роутер може й не передати.
            let mut heard: HashMap<SocketAddr, Instant> = HashMap::new();
            let mut alone = Instant::now();
            let mut hid = false;
            while !stop.load(Relaxed) {
                if Instant::now() >= next || now.swap(false, Relaxed) {
                    let was: Vec<_> = nets.iter().map(|n| n.ip).collect();
                    nets = announce(&s, &*hey, udp);
                    // Щойно сховались: тим, хто чув нас відкритими, більше не пишемо.
                    let quiet = see3.lock().unwrap().quiet;
                    if quiet && !hid { heard.clear(); }
                    hid = quiet;
                    heard.retain(|_, t| t.elapsed() < Duration::from_secs(600));
                    for a in heard.keys() {
                        let n = nets.iter().find(|n| n.holds(a.ip()));
                        if let Some(b) = hey(n.map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |n| n.ip.into()), n.map_or(Kind::Lan, |n| n.kind), true) { let _ = s.send_to(&b, a); }
                    }
                    // Нова мережа або довго нікого: обходимо всі адреси. Телефон береже заряд і сам шукає лише в новій мережі.
                    if !seen.lock().unwrap().is_empty() { alone = Instant::now(); }
                    let lost = alone.elapsed() > Duration::from_secs(60) && ME.get().copied() != Some("phone");
                    if lost || nets.iter().any(|n| !was.contains(&n.ip)) { alone = Instant::now(); if let Ok(c) = s.try_clone() { sweep(c, hey.clone(), udp, swept.clone(), stop.clone()); } }
                    next = Instant::now() + Duration::from_secs(3);
                    seen.lock().unwrap().retain(|_, f| {
                        f.addrs.retain(|a| a.1.elapsed() < Duration::from_secs(12));
                        !f.addrs.is_empty()
                    });
                }
                let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
                let Ok(h) = serde_json::from_slice::<Hey>(&buf[..n]) else { continue };
                let net = match from.ip() { IpAddr::V4(a) => nets.iter().find(|n| n.holds(a.into())).copied(), _ => None };
                let back = || if h.ask { if let Some(b) = hey(net.map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |n| n.ip.into()), net.map_or(Kind::Lan, |n| n.kind), false) { let _ = s.send_to(&b, from); } };
                let their = if h.id.is_empty() { let k = known.lock().unwrap().clone(); h.tags.iter().take(64).chain([&h.tag]).find_map(|t| whose(&unhex(t), &k)) } else { DeviceId::parse(&h.id) };
                let Some(their) = their.filter(|x| *x != id) else { continue };
                // Незнайомця самі побачимо, але він про нас не дізнається.
                let mute = see3.lock().unwrap().quiet && !known.lock().unwrap().iter().any(|f| f.0 == their);
                if !mute && (heard.len() < 64 || heard.contains_key(&from)) { heard.insert(from, Instant::now()); }
                // Порт 0: той лише шукає, але не приймає. Відповісти йому треба.
                if h.port == 0 { if !mute { back(); } continue; }
                let ours = net.map_or(Kind::Lan, |n| n.kind);
                hint(from.ip(), if h.net == "vpn" || ours == Kind::Vpn { Kind::Vpn } else if h.net == "wifi" || ours == Kind::Wifi { Kind::Wifi } else { Kind::Lan });
                if !note(&seen, their, &h, SocketAddr::new(from.ip(), h.port)) { continue; }
                if !mute { back(); }
            }
        });
        Ok(d)
    }
    /// Кому показуватись і кого впізнавати за міткою.
    pub fn show(&self, s: See, known: Vec<Friend>) { *self.known.lock().unwrap() = known; let mut g = self.see.lock().unwrap(); if *g != s { *g = s; self.now.store(true, Relaxed); } }
    pub fn rename(&self, n: &str) { *self.name.lock().unwrap() = n.into(); self.now.store(true, Relaxed); }
    /// «Шукати знову»: забути старе й запитати просто зараз.
    pub fn refresh(&self) { self.seen.lock().unwrap().clear(); self.now.store(true, Relaxed); }
    /// Обійти всі адреси мережі й спитати кожну. Працює й там, де роутер не передає розсилки.
    pub fn search(&self) { self.now.store(true, Relaxed); if let Ok(s) = self.sock.try_clone() { sweep(s, self.hail.clone(), self.udp, self.swept.clone(), self.stop.clone()); } }
    /// Частка обійденого, поки шукаємо.
    pub fn searching(&self) -> Option<f32> { let v = self.swept.load(Relaxed); (v < 100).then_some(v as f32 / 100.0) }
    pub fn list(&self) -> Vec<Found> {
        let mut v: Vec<_> = self.seen.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| (&a.name, a.id.0).cmp(&(&b.name, b.id.0)));
        v
    }
}
impl Drop for Discovery { fn drop(&mut self) { self.stop.store(true, Relaxed); } }

/// Записати побаченого. false: список повний.
fn note(seen: &Mutex<HashMap<DeviceId, Found>>, their: DeviceId, h: &Hey, at: SocketAddr) -> bool {
    let mut g = seen.lock().unwrap();
    if g.len() >= 256 && !g.contains_key(&their) { return false; }
    let f = g.entry(their).or_insert_with(|| Found { id: their, kind: String::new(), name: String::new(), addrs: vec![] });
    if !h.kind.is_empty() { f.kind = h.kind.chars().take(12).collect(); }
    if !h.name.is_empty() { f.name = crate::names::plain(&h.name, 60); }
    if let Some(a) = f.addrs.iter_mut().find(|a| a.0 == at) { a.1 = Instant::now() } else if f.addrs.len() < 8 { f.addrs.push((at, Instant::now())) }
    true
}
/// Те саме оголошення через IPv6: деякі роутери й точки доступу між пристроями пускають лише його. Не вийшло: лишається IPv4.
#[allow(clippy::too_many_arguments)]
fn six(id: DeviceId, udp: u16, hey: Hail, seen: Arc<Mutex<HashMap<DeviceId, Found>>>, known: Arc<Mutex<Vec<Friend>>>, see: Arc<Mutex<See>>, stop: Arc<AtomicBool>, now: Arc<AtomicBool>) {
    let open = || -> io::Result<UdpSocket> {
        let s = socket2::Socket::new(socket2::Domain::IPV6, socket2::Type::DGRAM, None)?;
        s.set_only_v6(true)?;
        s.set_reuse_address(true)?;
        s.bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, udp)).into())?;
        let s: UdpSocket = s.into();
        s.set_read_timeout(Some(Duration::from_millis(500)))?;
        Ok(s)
    };
    let Ok(s) = open() else { return };
    std::thread::spawn(move || {
        let (mut next, mut buf, mut nets) = (Instant::now(), [0; 4096], HashMap::<u32, Kind>::new());
        while !stop.load(Relaxed) {
            if Instant::now() >= next || now.load(Relaxed) && next.saturating_duration_since(Instant::now()) < Duration::from_secs(2) {
                next = Instant::now() + Duration::from_secs(3);
                nets.clear();
                let (k, all) = (kinds(), crate::adapters());
                for i in &all {
                    let (IpAddr::V6(a), Some(n)) = (i.ip(), i.index) else { continue };
                    if a.segments()[0] & 0xffc0 != 0xfe80 || nets.contains_key(&n) { continue; }
                    let kind = all.iter().filter(|x| x.name == i.name).find_map(|x| k.get(&x.ip()).copied()).unwrap_or(Kind::Lan);
                    nets.insert(n, kind);
                    let _ = s.join_multicast_v6(&GROUP6, n);
                    if let Some(m) = hey(a.into(), kind, true) { let _ = s.send_to(&m, SocketAddrV6::new(GROUP6, udp, 0, n)); }
                }
            }
            let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
            let (Ok(h), SocketAddr::V6(f)) = (serde_json::from_slice::<Hey>(&buf[..n]), from) else { continue };
            // Лише сусіди: з інтернету сюди писати нікому.
            let Some(ours) = nets.get(&f.scope_id()).copied().filter(|_| f.ip().segments()[0] & 0xffc0 == 0xfe80) else { continue };
            let k = known.lock().unwrap().clone();
            let their = if h.id.is_empty() { h.tags.iter().take(64).chain([&h.tag]).find_map(|t| whose(&unhex(t), &k)) } else { DeviceId::parse(&h.id) };
            let Some(their) = their.filter(|x| *x != id) else { continue };
            let mute = see.lock().unwrap().quiet && !k.iter().any(|f| f.0 == their);
            if h.port != 0 {
                hint(from.ip(), if h.net == "vpn" || ours == Kind::Vpn { Kind::Vpn } else if h.net == "wifi" || ours == Kind::Wifi { Kind::Wifi } else { Kind::Lan });
                if !note(&seen, their, &h, SocketAddrV6::new(*f.ip(), h.port, 0, f.scope_id()).into()) { continue; }
            }
            if h.ask && !mute { if let Some(b) = hey((*f.ip()).into(), ours, false) { let _ = s.send_to(&b, from); } }
        }
    });
}

#[derive(Clone, Copy)]
struct Net { ip: Ipv4Addr, mask: u32, kind: Kind }
impl Net { fn holds(&self, a: IpAddr) -> bool { matches!(a, IpAddr::V4(a) if u32::from(self.ip) & self.mask == u32::from(a) & self.mask) } }
/// Адреси, які варто спитати: вся мережа, а якщо вона велика, то 254 сусідні.
fn hosts(ip: Ipv4Addr, mask: u32) -> Vec<Ipv4Addr> {
    let (a, m) = (u32::from(ip), if mask.count_ones() < 22 { 0xFFFF_FF00 } else { mask });
    let first = a & m;
    let last = first | !m;
    // Спершу найближчі до нас: роутер зазвичай видає адреси поспіль.
    let mut v: Vec<u32> = (first.saturating_add(1)..last).filter(|x| *x != a).collect();
    v.sort_by_key(|x| x.abs_diff(a));
    v.into_iter().map(Ipv4Addr::from).collect()
}
fn sweep(s: UdpSocket, hey: Hail, port: u16, swept: Arc<AtomicU32>, stop: Arc<AtomicBool>) {
    if swept.swap(0, Relaxed) < 100 { return; }
    std::thread::spawn(move || {
        let k = kinds();
        let mut all: Vec<(Vec<u8>, Ipv4Addr)> = vec![];
        for i in crate::adapters() {
            let if_addrs::IfAddr::V4(a) = i.addr else { continue };
            let kind = k.get(&a.ip.into()).copied().unwrap_or(Kind::Lan);
            // Мобільний інтернет і VPN обходити нема сенсу.
            if !a.ip.is_private() || kind == Kind::Vpn || ["rmnet", "ccmni", "pdp"].iter().any(|p| i.name.starts_with(p)) { continue; }
            if let Some(m) = hey(a.ip.into(), kind, true) { all.extend(hosts(a.ip, u32::from(a.netmask)).into_iter().map(|h| (m.clone(), h))); }
        }
        let n = (all.len() * 2).max(1);
        // Двічі: перший запит губиться, поки система дізнається адресу сусіда, а телефон міг дрімати.
        for (i, (m, h)) in all.iter().chain(all.iter()).enumerate() {
            if stop.load(Relaxed) { break; }
            let _ = s.send_to(m, SocketAddrV4::new(*h, port));
            if i % 4 == 3 { std::thread::sleep(Duration::from_millis(20)); }
            swept.store((i * 95 / n) as u32, Relaxed);
        }
        std::thread::sleep(Duration::from_millis(700));
        swept.store(100, Relaxed);
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hosts_cover_the_network_once_without_us() {
        let v = hosts(Ipv4Addr::new(192, 168, 1, 40), 0xFFFF_FF00);
        assert_eq!(v.len(), 253);
        assert!(!v.contains(&Ipv4Addr::new(192, 168, 1, 40)) && !v.contains(&Ipv4Addr::new(192, 168, 1, 255)) && v.contains(&Ipv4Addr::new(192, 168, 1, 254)));
        assert_eq!(hosts(Ipv4Addr::new(10, 5, 6, 7), 0xFF00_0000).len(), 253);
        assert_eq!(hosts(Ipv4Addr::new(192, 168, 0, 9), 0xFFFF_FC00).len(), 1021);
        assert!(hosts(Ipv4Addr::new(10, 0, 0, 1), 0xFFFF_FFFF).is_empty());
    }
}
fn announce(s: &UdpSocket, hey: &dyn Fn(IpAddr, Kind, bool) -> Option<Vec<u8>>, port: u16) -> Vec<Net> {
    let r = socket2::SockRef::from(s);
    let _ = r.set_broadcast(true);
    let (k, mut out) = (kinds(), vec![]);
    for i in crate::adapters() {
        let if_addrs::IfAddr::V4(a) = i.addr else { continue };
        let kind = if is_vpn(a.ip) { Kind::Vpn } else { k.get(&a.ip.into()).copied().unwrap_or(Kind::Lan) };
        out.push(Net { ip: a.ip, mask: u32::from(a.netmask), kind });
        // Адаптери з'являються й зникають (кабель, Wi-Fi), тому приєднуємось щоразу; повтор нешкідливий.
        let _ = s.join_multicast_v4(&GROUP, &a.ip);
        let Some(m) = hey(a.ip.into(), kind, true) else { continue };
        let _ = r.set_multicast_if_v4(&a.ip);
        let _ = s.send_to(&m, SocketAddrV4::new(GROUP, port));
        if let Some(b) = a.broadcast { let _ = s.send_to(&m, SocketAddrV4::new(b, port)); }
    }
    out
}
/// Адреси цього ПК у VPN: ними діляться лише з довіреними.
pub fn far() -> Vec<IpAddr> {
    let k = kinds();
    crate::addresses().into_iter().map(|a| a.1).filter(|a| matches!(a, IpAddr::V4(i) if is_vpn(*i)) || k.get(a) == Some(&Kind::Vpn)).take(4).collect()
}
