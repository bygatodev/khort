//! Телефон без спільної мережі. Замість Bluetooth тут звичайне з'єднання, решта справжня.
use khort_core::{air::*, engine::*, *};
use std::{net::{SocketAddr, TcpListener, TcpStream}, path::PathBuf, sync::{atomic::*, Arc, Mutex}, time::{Duration, Instant}};
const MAC: u64 = 0xa1b2_c3d4_e5f6;
struct Fake { to: SocketAddr, new: bool, calls: Arc<AtomicUsize> }
impl Radio for Fake {
    fn ready(&self) -> bool { true }
    fn dial(&self, mac: u64) -> Option<Pipe> {
        if mac != MAC { return None; }
        self.calls.fetch_add(1, Ordering::SeqCst);
        let s = TcpStream::connect(self.to).ok()?;
        let c = s.try_clone().ok()?;
        Some(Pipe { r: Box::new(s.try_clone().ok()?), w: Box::new(s), close: Box::new(move || { let _ = c.shutdown(std::net::Shutdown::Both); }), both: self.new })
    }
}
fn tmp(n: &str) -> PathBuf { let p = std::env::temp_dir().join(format!("khort-air-{}-{n}", std::process::id())); let _ = std::fs::remove_dir_all(&p); std::fs::create_dir_all(&p).unwrap(); p }
fn wait(what: &str, mut f: impl FnMut() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed() < Duration::from_secs(20), "не дочекався: {what}"); std::thread::sleep(Duration::from_millis(30)); } }
type Back = Arc<Mutex<Option<SocketAddr>>>;
/// ПК і телефон, які не бачать одне одного в мережі.
fn pair(n: &str, new: bool) -> (Arc<Engine>, Arc<Engine>, Arc<Air>, Back, Arc<AtomicUsize>) {
    let (a, b) = (tmp(&format!("{n}a")), tmp(&format!("{n}b")));
    let off = |e: &Arc<Engine>| e.set(Settings { see_lan: 2, ..e.settings() });
    let pc = Engine::start_on(&a, "ПК", a.join("got"), Box::new(NoPlatform), 0, 0).unwrap();
    off(&pc);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let (to, port, back) = (l.local_addr().unwrap(), pc.port(), Back::default());
    let b2 = back.clone();
    std::thread::spawn(move || for s in l.incoming().flatten() {
        let (r, at) = (s.try_clone().unwrap(), SocketAddr::from(([127, 0, 0, 1], port)));
        if new { *b2.lock().unwrap() = Some(mux::link(r, s, 0x8000, Some(at), || {}).unwrap().0); } else { std::thread::spawn(move || mux::serve(r, s, at)); }
    });
    let calls = Arc::new(AtomicUsize::new(0));
    let air = Air::new(Box::new(Fake { to, new, calls: calls.clone() }));
    let ph = Engine::start_on(&b, "Телефон", b.join("got"), Box::new(Phone(air.clone())), 0, 0).unwrap();
    off(&ph);
    air.attach(&ph);
    std::thread::sleep(Duration::from_secs(4));
    ph.refresh();
    pc.refresh();
    std::thread::sleep(Duration::from_millis(500));
    (pc, ph, air, back, calls)
}
fn ad(k: &[u8; 2], mac: u64, id: &[u8]) -> Vec<u8> { [&k[..], &mac.to_be_bytes()[2..], &id[..8]].concat() }

#[test]
fn phone_finds_pc_without_a_network_and_sends() {
    for new in [true, false] {
        let (pc, ph, air, _, _) = pair(if new { "n" } else { "o" }, new);
        let id = pc.me.id;
        assert!(ph.device(id).is_none_or(|d| !d.online()));
        air.heard(&ad(b"KH", MAC, &id.0));
        wait("ПК видно", || ph.device(id).is_some_and(|d| d.online() && d.via == Some(discovery::Channel::Bluetooth) && d.name == "ПК"));
        assert!(ph.pair(id));
        let code = |e: &Arc<Engine>| match e.meeting().map(|m| m.state) { Some(Pair::Code(c)) => Some(c), _ => None };
        wait("код", || code(&ph).is_some() && code(&ph) == code(&pc));
        ph.meeting_answer(true);
        pc.meeting_answer(true);
        wait("знайомі", || ph.trusted_ids().contains(&id) && pc.trusted_ids().contains(&ph.me.id));
        // ПК тепер показується лише знайомим і без адреси: телефон її запам'ятав.
        wait("адреса", || ph.known(id).unwrap().bt == MAC);
        air.heard(&ad(b"KT", 0, &pc.air_tag()));
        assert!(!air.shy());
        let u = ph.send(&[id], Payload::Text("привіт".into()))[0];
        wait("дійшло", || ph.transfers().iter().any(|t| t.uid == u && t.state == State::Done));
        assert!(pc.chat(ph.me.id).iter().any(|m| m.text == "привіт"));
        ph.shutdown();
        pc.shutdown();
    }
}
#[test]
fn pc_calls_the_phone_back() {
    let (pc, ph, air, back, calls) = pair("c", true);
    air.heard(&ad(b"KC", MAC, &[9; 8]));
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(calls.load(Ordering::SeqCst), 0, "кличуть не нас");
    ph.open_for(Duration::from_secs(60));
    std::thread::sleep(Duration::from_millis(2300));
    let me = block(&ph.me.id);
    for _ in 0..3 { air.heard(&ad(b"KC", MAC, &me)); }
    wait("телефон подзвонив", || back.lock().unwrap().is_some());
    let a = back.lock().unwrap().unwrap();
    assert_eq!(pc.who(a), Some(ph.me.id));
    assert_eq!(pc.name_at(a, ph.me.id).as_deref(), Some("Телефон"));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    ph.shutdown();
    pc.shutdown();
}
#[test]
fn code_from_the_screen_works_without_a_network() {
    let (pc, ph, air, _, _) = pair("q", true);
    air.heard(&ad(b"KT", 0, &[3; 8]));
    assert!(air.shy(), "підказуємо, що поруч є прихований");
    pc.open_for(Duration::from_secs(60));
    let l = pc.link();
    let l = format!("{}b={MAC:012x}&a=127.0.0.1:9", &l[..l.find("a=").unwrap()]);
    assert_eq!(ph.add_link(&l).unwrap(), (pc.me.id, true));
    assert!(pc.trusted_ids().contains(&ph.me.id) && ph.known(pc.me.id).unwrap().bt == MAC);
    ph.shutdown();
    pc.shutdown();
}
#[test]
fn foreign_wifi_is_refused() {
    for s in ["khort-ab12cd", "DIRECT-kh-ab12cd"] { assert!(ours(s, "0123456789abcdef")); }
    for (s, p) in [("Home", "0123456789abcdef"), ("DIRECT-xx-ab12cd", "0123456789abcdef"), ("DIRECT-kh-ab12c<", "0123456789abcdef"), ("khort-ab12cd", "short")] { assert!(!ours(s, p)); }
}
