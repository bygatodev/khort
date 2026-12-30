//! Зіпсовані запити: нічого не падає, нічого не з'являється в папці, а справжній пристрій після цього обслуговують.
//! KHORT_FUZZ=600 cargo test --release --test fuzz: скільки секунд бити по живому пристрою (звичайно 6).
use khort_core::engine::{Engine, NoPlatform};
use khort_core::{guard, near, wire};
use std::io::Write;
use std::net::{TcpStream, UdpSocket};
use std::time::{Duration, Instant};

struct R(u64);
impl R {
    fn n(&mut self, m: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % m.max(1) as u64) as usize }
    fn bytes(&mut self, m: usize) -> Vec<u8> { (0..self.n(m)).map(|_| self.n(256) as u8).collect() }
    fn spoil(&mut self, v: &[u8]) -> Vec<u8> {
        let mut v = v.to_vec();
        for _ in 0..1 + self.n(5) {
            let i = self.n(v.len());
            match self.n(6) { 0 if !v.is_empty() => v[i] = self.n(256) as u8, 1 if !v.is_empty() => { v.remove(i); } 2 => v.insert(i, self.n(256) as u8), 3 => v.truncate(i), 4 if !v.is_empty() => v[i] ^= 1 << self.n(8), _ => { let b = self.bytes(9); v.splice(i..i, b); } }
        }
        v
    }
}
#[test]
fn parsers_survive_anything() {
    let mut r = R(0x9E37_79B9_7F4A_7C15);
    let mut frame = vec![];
    wire::put(&mut frame, &wire::First::Touch { version: 1, name: "а".into(), word: "b".into(), feats: 7 }).unwrap();
    let seeds = [frame, near::encode(&near::Who::Tag([7; 16])), near::encode(&near::Who::Open(khort_core::DeviceId([3; 32]), "x".into())), vec![0; 64]];
    let keys: Vec<_> = (0..4).map(|i| (khort_core::DeviceId([i; 32]), [i; 32])).collect();
    let end = Instant::now() + Duration::from_secs(4);
    let mut n = 0u64;
    while Instant::now() < end {
        for _ in 0..500 {
            let i = r.n(seeds.len());
            let b = if r.n(4) == 0 { r.bytes(200) } else { r.spoil(&seeds[i]) };
            let _ = wire::get_small::<wire::First>(&mut &b[..]);
            let _ = wire::get::<wire::Offer>(&mut &b[..]);
            let _ = near::decode(&b);
            let _ = guard::whose(&b, &keys);
            let s = String::from_utf8_lossy(&b);
            if let Some(p) = khort_core::names::safe(&s) { assert!(p.is_relative() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir | std::path::Component::Prefix(_))), "{s:?}"); }
            n += 1;
        }
    }
    println!("зіпсованих повідомлень: {n}");
}
#[test]
fn living_device_survives_garbage() {
    let d = std::env::temp_dir().join(format!("khort-fuzz-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dest = d.join("dest");
    std::fs::create_dir_all(&dest).unwrap();
    let e = Engine::start_on(&d.join("e"), "Ціль", dest.clone(), Box::new(NoPlatform), 0, 0).unwrap();
    let to = std::net::SocketAddr::from(([127, 0, 0, 1], e.port()));
    let me = khort_core::Identity::load_or_create(&d.join("x")).unwrap();
    let secs = std::env::var("KHORT_FUZZ").ok().and_then(|s| s.parse().ok()).unwrap_or(6);
    let (end, mut r) = (Instant::now() + Duration::from_secs(secs), R(42));
    let u = UdpSocket::bind("127.0.0.1:0").unwrap();
    let hey = format!("{{\"khort\":1,\"id\":\"{}\",\"name\":\"x\",\"port\":5,\"ask\":true,\"net\":\"\",\"tags\":[\"00\"]}}", "ab".repeat(32));
    let (mut raw, mut tls) = (0, 0);
    while Instant::now() < end {
        // Сміття до шифрування, посеред рукостискання й усередині справжнього шифрованого з'єднання.
        if let Ok(mut s) = TcpStream::connect_timeout(&to, Duration::from_secs(2)) {
            let hello = [0x16, 3, 1, 0, 200, 1, 0, 0, 196, 3, 3];
            let b = match r.n(3) { 0 => r.bytes(400), 1 => { let mut v = hello.to_vec(); v.extend(r.bytes(300)); v } _ => guard::knock(&[r.n(256) as u8; 32], &e.me.id).to_vec() };
            let _ = s.write_all(&b);
            raw += 1;
        }
        let b = r.spoil(hey.as_bytes());
        let _ = u.send_to(&b, ("127.0.0.1", khort_core::PORT));
        if let Ok(mut t) = khort_core::send::raw(&me, to) {
            let mut f = vec![];
            let m = [wire::First::Name, wire::First::Speed, wire::First::Back { port: 80 }, wire::First::Say { id: [1; 16] }, wire::First::Stream { token: [9; 32] }, wire::First::Hello { version: 1, name: "../..".into(), commit: [0; 32] }, wire::First::Card(Default::default())];
            wire::put(&mut f, &m[r.n(7)]).unwrap();
            let b = if r.n(3) == 0 { f } else { r.spoil(&f) };
            let _ = t.write_all(&b);
            let _ = t.write_all(&r.bytes(300));
            let _ = t.flush();
            tls += 1;
        }
    }
    println!("з'єднань зі сміттям: {raw} відкритих, {tls} шифрованих");
    assert!(raw > 20 && tls > 20);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(e.who(to), Some(e.me.id), "після всього відповідає");
    assert_eq!(e.waiting(), 0);
    assert_eq!(std::fs::read_dir(&dest).unwrap().count(), 0, "у папці порожньо");
    e.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}
