//! Пошук у мережі. Працює на кожному адаптері окремо, тож і через кабель напряму (169.254.x.x).
//! Оголошення не захищені: вони лише кажуть «спробуй тут», а справжність перевіряє TLS.
use crate::DeviceId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::sync::{atomic::{AtomicBool, Ordering::Relaxed}, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 53, 18);
#[derive(Serialize, Deserialize, Clone)]
struct Hey { khort: u32, id: String, name: String, port: u16, ask: bool,
    /// Через що підключено того, хто оголошує: «wifi», «vpn» або порожньо.
    #[serde(default)] net: String,
    /// Замість id, коли видно лише довіреним.
    #[serde(default)] tag: String }

#[derive(Clone, Debug)]
pub struct Found { pub id: DeviceId, pub name: String, pub addrs: Vec<(SocketAddr, Instant)> }

/// Яким шляхом іде з'єднання. Порядок = від найкращого.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Channel { Cable, Lan, Wifi, Hotspot, /// Поруч, але ще не з'єднано: khort сам підніме точку доступу.
    Direct, Vpn, Bluetooth }
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind { Lan, Wifi, Vpn }
/// Операційна система каже, який адаптер за якою адресою.
static KINDS: OnceLock<fn() -> Vec<(IpAddr, Kind)>> = OnceLock::new();
pub fn set_kinds(f: fn() -> Vec<(IpAddr, Kind)>) { let _ = KINDS.set(f); }
fn kinds() -> HashMap<IpAddr, Kind> { KINDS.get().map(|f| f().into_iter().collect()).unwrap_or_default() }
fn is_vpn(i: Ipv4Addr) -> bool { let o = i.octets(); o[0] == 100 && (64..128).contains(&o[1]) }
/// Що відомо про адреси сусідів: через Wi-Fi вони чи через VPN.
static HINTS: Mutex<Option<HashMap<IpAddr, Kind>>> = Mutex::new(None);
fn hint(ip: IpAddr, k: Kind) { let mut g = HINTS.lock().unwrap(); let m = g.get_or_insert_default(); if m.len() < 4096 || m.contains_key(&ip) { m.insert(ip, k); } }
/// Кому показуватись. 0: усім, 1: лише довіреним, 2: нікому.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct See { pub lan: u8, pub near: u8, pub vpn: u8, pub hide: bool }
/// Міст Bluetooth живе на 127.0.0.2, тож його видно за адресою.
pub const BT_BRIDGE: Ipv4Addr = Ipv4Addr::new(127, 0, 0, 2);
pub fn is_bluetooth(a: &SocketAddr) -> bool { a.ip() == std::net::IpAddr::V4(BT_BRIDGE) }
pub fn channel(a: &SocketAddr) -> Channel {
    let std::net::IpAddr::V4(i) = a.ip().to_canonical() else { return Channel::Lan };
    let o = i.octets();
    if i == BT_BRIDGE { Channel::Bluetooth }
    else if i.is_link_local() { Channel::Cable }
    else if o[..3] == [192, 168, 137] { Channel::Hotspot }
    // Tailscale та інші мережі 100.64.0.0/10.
    else if is_vpn(i) { Channel::Vpn }
    else { match HINTS.lock().unwrap().as_ref().and_then(|m| m.get(&std::net::IpAddr::V4(i))) { Some(Kind::Wifi) => Channel::Wifi, Some(Kind::Vpn) => Channel::Vpn, _ => Channel::Lan } }
}
/// Від найкращої до найгіршої, без повторів.
pub fn rank(mut v: Vec<SocketAddr>) -> Vec<SocketAddr> {
    v.sort_by_key(channel);
    v.dedup();
    v
}

pub struct Discovery { seen: Arc<Mutex<HashMap<DeviceId, Found>>>, stop: Arc<AtomicBool>, name: Arc<Mutex<String>>, now: Arc<AtomicBool>, see: Arc<Mutex<See>>, known: Arc<Mutex<Vec<DeviceId>>> }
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
        let (see, known): (Arc<Mutex<See>>, Arc<Mutex<Vec<DeviceId>>>) = Default::default();
        let d = Self { seen: seen.clone(), stop: stop.clone(), name: nm.clone(), now: now.clone(), see: see.clone(), known: known.clone() };
        // None: на цьому адаптері мовчимо.
        let hey = move |ours: IpAddr, k: Kind, ask: bool| -> Option<Vec<u8>> {
            let s = *see.lock().unwrap();
            let spot = matches!(ours, IpAddr::V4(a) if a.octets()[..3] == [192, 168, 137]);
            // У точці доступу khort зібрались саме для цього, там мовчати не можна.
            let mode = if spot { s.near.min(1) } else if k == Kind::Vpn { s.vpn } else { s.lan };
            let name = if s.hide { "khort".into() } else { nm.lock().unwrap().chars().take(60).collect() };
            let net = match k { Kind::Wifi => "wifi", Kind::Vpn => "vpn", Kind::Lan => "" }.into();
            let h = match mode {
                0 => Hey { khort: 1, id: id.to_string(), name, port: tcp, ask, net, tag: String::new() },
                1 => Hey { khort: 1, id: String::new(), name: String::new(), port: tcp, ask, net, tag: crate::near::tag(&id, crate::near::hour()).iter().map(|b| format!("{b:02x}")).collect() },
                _ => return None,
            };
            Some(serde_json::to_vec(&h).unwrap())
        };
        std::thread::spawn(move || {
            let mut next = Instant::now();
            let mut buf = [0; 2048];
            let mut nets: Vec<Net> = vec![];
            while !stop.load(Relaxed) {
                if Instant::now() >= next || now.swap(false, Relaxed) {
                    nets = announce(&s, &hey, udp);
                    next = Instant::now() + Duration::from_secs(3);
                    seen.lock().unwrap().retain(|_, f| {
                        f.addrs.retain(|a| a.1.elapsed() < Duration::from_secs(12));
                        !f.addrs.is_empty()
                    });
                }
                let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
                let Ok(h) = serde_json::from_slice::<Hey>(&buf[..n]) else { continue };
                let net = match from.ip() { IpAddr::V4(a) => nets.iter().find(|n| u32::from(n.ip) & n.mask == u32::from(a) & n.mask).copied(), _ => None };
                let back = || if h.ask { if let Some(b) = hey(net.map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |n| n.ip.into()), net.map_or(Kind::Lan, |n| n.kind), false) { let _ = s.send_to(&b, from); } };
                let bytes: Vec<u8> = h.tag.as_bytes().chunks_exact(2).filter_map(|x| u8::from_str_radix(std::str::from_utf8(x).ok()?, 16).ok()).collect();
                let their = if h.id.is_empty() { crate::near::whose(&bytes, &known.lock().unwrap()) } else { DeviceId::parse(&h.id) };
                let Some(their) = their.filter(|x| *x != id) else { continue };
                // Порт 0: той лише шукає, але не приймає. Відповісти йому треба.
                if h.port == 0 { back(); continue; }
                let ours = net.map_or(Kind::Lan, |n| n.kind);
                hint(from.ip(), if h.net == "vpn" || ours == Kind::Vpn { Kind::Vpn } else if h.net == "wifi" || ours == Kind::Wifi { Kind::Wifi } else { Kind::Lan });
                let at = SocketAddr::new(from.ip(), h.port);
                let mut g = seen.lock().unwrap();
                if g.len() >= 256 && !g.contains_key(&their) { continue; }
                let f = g.entry(their).or_insert_with(|| Found { id: their, name: String::new(), addrs: vec![] });
                if !h.name.is_empty() { f.name = crate::names::plain(&h.name, 60); }
                if let Some(a) = f.addrs.iter_mut().find(|a| a.0 == at) { a.1 = Instant::now() }
                else if f.addrs.len() < 8 { f.addrs.push((at, Instant::now())) }
                drop(g);
                back();
            }
        });
        Ok(d)
    }
    /// Кому показуватись і кого впізнавати за міткою.
    pub fn show(&self, s: See, known: Vec<DeviceId>) { *self.known.lock().unwrap() = known; let mut g = self.see.lock().unwrap(); if *g != s { *g = s; self.now.store(true, Relaxed); } }
    pub fn rename(&self, n: &str) { *self.name.lock().unwrap() = n.into(); self.now.store(true, Relaxed); }
    /// «Шукати знову»: забути старе й запитати просто зараз.
    pub fn refresh(&self) { self.seen.lock().unwrap().clear(); self.now.store(true, Relaxed); }
    pub fn list(&self) -> Vec<Found> {
        let mut v: Vec<_> = self.seen.lock().unwrap().values().cloned().collect();
        v.sort_by(|a, b| (&a.name, a.id.0).cmp(&(&b.name, b.id.0)));
        v
    }
}
impl Drop for Discovery { fn drop(&mut self) { self.stop.store(true, Relaxed); } }

#[derive(Clone, Copy)]
struct Net { ip: Ipv4Addr, mask: u32, kind: Kind }
fn announce(s: &UdpSocket, hey: &impl Fn(IpAddr, Kind, bool) -> Option<Vec<u8>>, port: u16) -> Vec<Net> {
    let r = socket2::SockRef::from(s);
    let _ = r.set_broadcast(true);
    let (k, mut out) = (kinds(), vec![]);
    for i in if_addrs::get_if_addrs().unwrap_or_default() {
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
