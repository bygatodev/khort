use khort_core::*;
use std::{fs, io::{Read, Write}, net::*, path::PathBuf, sync::{atomic::*, Arc, Mutex}, time::Duration};

static N: AtomicUsize = AtomicUsize::new(0);
fn tmp() -> PathBuf {
    let p = std::env::temp_dir().join(format!("khort-t-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}
#[derive(Default)]
struct H { no: bool, dest: PathBuf, asked: AtomicUsize, code: Mutex<String>, text: Mutex<Option<String>>, got: Mutex<Vec<PathBuf>> }
impl Handler for H {
    fn decide(&self, o: &Offered) -> Choice {
        self.asked.fetch_add(1, Ordering::SeqCst);
        *self.code.lock().unwrap() = o.code.clone();
        *self.text.lock().unwrap() = o.text.clone();
        if self.no { Choice::Reject("ні".into()) } else { Choice::Accept { dest: self.dest.clone(), dup: names::Dup::Rename, mark: false, skip: Default::default() } }
    }
    fn trusted(&self, _: DeviceId) -> bool { !self.no }
    fn finished(&self, _: [u8; 32], p: &[PathBuf]) { self.got.lock().unwrap().extend_from_slice(p) }
}
struct Kit { a: Identity, b: Arc<Identity>, h: Arc<H>, r: Receiver, dest: PathBuf, src: PathBuf }
fn kit(h: H) -> Kit {
    let (src, dest, b) = (tmp(), tmp(), Arc::new(Identity::load_or_create(&tmp()).unwrap()));
    let h = Arc::new(H { dest: dest.clone(), ..h });
    let r = Receiver::start(b.clone(), "127.0.0.1:0".parse().unwrap(), "Б", h.clone()).unwrap();
    Kit { a: Identity::load_or_create(&tmp()).unwrap(), b, h, r, dest, src }
}
fn go(k: &Kit, to: SocketAddr, expect: Option<DeviceId>, what: Payload, p: &Progress) -> (Result<(), SendError>, String) {
    let code = Mutex::new(String::new());
    let cb = |_: &str, _: DeviceId, c: &str| *code.lock().unwrap() = c.into();
    let r = send(&k.a, &|| vec![to], &what, &SendOpts { my_name: "А", expect, streams: 4, retries: 5, limit: &Limiter::default(), ap: None, on_code: &cb }, p);
    (r, code.into_inner().unwrap())
}
fn noise(n: usize) -> Vec<u8> { let mut v = vec![0; n]; blake3::Hasher::new().update(&n.to_le_bytes()).finalize_xof().fill(&mut v); v }

#[test]
fn folder_text_codes_and_duplicates() {
    let k = kit(H::default());
    let d = k.src.join("Проєкт");
    fs::create_dir_all(d.join("порожня")).unwrap();
    fs::write(d.join("нуль"), b"").unwrap();
    let big = noise(21_000_001);
    fs::write(d.join("великий.bin"), &big).unwrap();
    for i in 0..300 { fs::write(d.join(format!("{i}.txt")), noise(i * 7 + 1)).unwrap(); }
    for round in ["Проєкт", "Проєкт (2)"] {
        let (r, code) = go(&k, k.r.addr, Some(k.b.id), Payload::Files(vec![d.clone()]), &Progress::default());
        r.unwrap();
        assert_eq!(code, *k.h.code.lock().unwrap());
        assert_eq!(code.len(), 7);
        let o = k.dest.join(round);
        assert_eq!(fs::read(o.join("великий.bin")).unwrap(), big);
        for i in 0..300 { assert_eq!(fs::read(o.join(format!("{i}.txt"))).unwrap(), noise(i * 7 + 1)); }
        assert_eq!(fs::read(o.join("нуль")).unwrap(), b"");
        assert!(o.join("порожня").is_dir());
    }
    assert_eq!(fs::read_dir(&k.dest).unwrap().count(), 2, "тимчасові теки прибрано");
    go(&k, k.r.addr, None, Payload::Text("привіт".into()), &Progress::default()).0.unwrap();
    assert_eq!(k.h.text.lock().unwrap().as_deref(), Some("привіт"));
}
#[test]
fn reject_and_wrong_device_get_nothing() {
    let k = kit(H { no: true, ..Default::default() });
    let f = k.src.join("a");
    fs::write(&f, b"secret").unwrap();
    assert!(matches!(go(&k, k.r.addr, None, Payload::Files(vec![f.clone()]), &Progress::default()).0, Err(SendError::Rejected(_))));
    assert_eq!(k.h.asked.load(Ordering::SeqCst), 1);
    assert!(matches!(go(&k, k.r.addr, Some(k.a.id), Payload::Files(vec![f]), &Progress::default()).0, Err(SendError::WrongDevice)));
    assert_eq!(k.h.asked.load(Ordering::SeqCst), 1);
    assert_eq!(fs::read_dir(&k.dest).unwrap().count(), 0);
}
/// Посередник, що рве зв'язок після `cut` байтів, і запам'ятовує все, що бачив.
fn proxy(to: SocketAddr, cut: usize, times: usize) -> (SocketAddr, Arc<Mutex<Vec<u8>>>, Arc<AtomicUsize>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let a = l.local_addr().unwrap();
    let (log, total, cuts) = (Arc::new(Mutex::new(vec![])), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (l2, c2) = (log.clone(), cuts.clone());
    std::thread::spawn(move || for s in l.incoming() {
        let s = s.unwrap();
        let d = TcpStream::connect(to).unwrap();
        for (mut r, mut w, up) in [(s.try_clone().unwrap(), d.try_clone().unwrap(), true), (d, s, false)] {
            let (log, total, cuts) = (l2.clone(), total.clone(), c2.clone());
            std::thread::spawn(move || {
                let mut b = [0; 65536];
                while let Ok(n) = r.read(&mut b) {
                    if n == 0 { break; }
                    if up {
                        log.lock().unwrap().extend_from_slice(&b[..n]);
                        let t = total.fetch_add(n, Ordering::SeqCst) + n;
                        if cuts.load(Ordering::SeqCst) < times && t > cut * (cuts.load(Ordering::SeqCst) + 1) { cuts.fetch_add(1, Ordering::SeqCst); break; }
                    }
                    if w.write_all(&b[..n]).is_err() { break; }
                }
                let _ = r.shutdown(Shutdown::Both);
                let _ = w.shutdown(Shutdown::Both);
            });
        }
    });
    (a, log, cuts)
}
#[test]
fn resumes_after_break_and_wire_is_encrypted() {
    let k = kit(H::default());
    let mut v = noise(60_000_000);
    let secret = b"KHORT-DUZHE-TAYEMNYI-RYADOK";
    v[30_000_000..30_000_000 + secret.len()].copy_from_slice(secret);
    let f = k.src.join("tayemne-imya.bin");
    fs::write(&f, &v).unwrap();
    let (a, log, cuts) = proxy(k.r.addr, 25_000_000, 2);
    let p = Progress::default();
    go(&k, a, Some(k.b.id), Payload::Files(vec![f]), &p).0.unwrap();
    assert_eq!(cuts.load(Ordering::SeqCst), 2);
    assert_eq!(k.h.asked.load(Ordering::SeqCst), 1, "після обриву вдруге не питає");
    assert!(fs::read(k.dest.join("tayemne-imya.bin")).unwrap() == v);
    assert_eq!(p.done.load(Ordering::SeqCst), v.len() as u64);
    let log = log.lock().unwrap();
    assert!(log.len() < 100_000_000, "докачав, а не почав спочатку: {}", log.len());
    for s in [&secret[..], b"tayemne-imya"] { assert!(!log.windows(s.len()).any(|w| w == s), "відкритий текст у мережі"); }
}
#[test]
fn cancel_stops() {
    let k = kit(H::default());
    let f = k.src.join("x");
    fs::write(&f, noise(40_000_000)).unwrap();
    let p = Progress::default();
    p.cancel.store(true, Ordering::SeqCst);
    assert!(matches!(go(&k, k.r.addr, None, Payload::Files(vec![f]), &p).0, Err(SendError::Cancelled)));
    assert!(!k.dest.join("x").exists());
}
#[test]
fn stranger_without_token_or_tls_is_dropped() {
    let k = kit(H::default());
    let mut s = TcpStream::connect(k.r.addr).unwrap();
    s.write_all(b"GET / HTTP/1.1\r\n\r\n").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut v = vec![];
    let _ = s.read_to_end(&mut v);
    assert!(!v.windows(4).any(|w| w == b"HTTP"));
    let c = rustls::ClientConnection::new(k.a.client.clone(), "khort".try_into().unwrap()).unwrap();
    let mut t = rustls::StreamOwned::new(c, TcpStream::connect(k.r.addr).unwrap());
    wire::put(&mut t, &wire::First::Stream { token: [7; 32] }).unwrap();
    assert!(!matches!(t.read(&mut [0; 1]), Ok(n) if n > 0));
}
/// Те саме через одне з'єднання, як у Bluetooth, і з кількома потоками всередині.
#[test]
fn works_through_one_multiplexed_link() {
    let k = kit(H::default());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = l.local_addr().unwrap();
    let to = k.r.addr;
    std::thread::spawn(move || { let s = l.accept().unwrap().0; let _ = mux::serve(s.try_clone().unwrap(), s, to); });
    let s = TcpStream::connect(at).unwrap();
    let bridge = mux::dial(s.try_clone().unwrap(), s, || {}).unwrap().0;
    assert!(discovery::is_bluetooth(&bridge));
    let f = k.src.join("через-міст.bin");
    let v = noise(12_345_678);
    fs::write(&f, &v).unwrap();
    go(&k, bridge, Some(k.b.id), Payload::Files(vec![f]), &Progress::default()).0.unwrap();
    assert!(fs::read(k.dest.join("через-міст.bin")).unwrap() == v);
    assert!(send::speed(&k.a, &[to], k.b.id, 2).unwrap() > 1_000_000);
    let no = kit(H { no: true, ..Default::default() });
    assert!(send::speed(&no.a, &[no.r.addr], no.b.id, 1).is_err(), "незнайомцю тест швидкості заборонено");
}
#[test]
fn best_address_wins_and_dead_ones_do_not_matter() {
    let k = kit(H::default());
    let f = k.src.join("a");
    fs::write(&f, b"1").unwrap();
    let o = SendOpts { my_name: "А", expect: Some(k.b.id), streams: 2, retries: 0, limit: &Limiter::default(), ap: None, on_code: &|_, _, _| {} };
    let other = kit(H::default());
    let route = || vec!["127.0.0.1:1".parse().unwrap(), other.r.addr, k.r.addr];
    let p = Progress::default();
    send(&k.a, &route, &Payload::Files(vec![f]), &o, &p).unwrap();
    assert_eq!(*p.via.lock().unwrap(), Some(k.r.addr));
    assert_eq!(other.h.asked.load(Ordering::SeqCst), 0);
    use discovery::*;
    let a = |s: &str| format!("{s}:1").parse::<SocketAddr>().unwrap();
    assert_eq!(rank(vec![a("100.110.1.1"), a("192.168.137.5"), a("192.168.1.7"), a("169.254.3.3"), a("127.0.0.2")]).iter().map(channel).collect::<Vec<_>>(), [Channel::Cable, Channel::Lan, Channel::Hotspot, Channel::Vpn, Channel::Bluetooth]);
}
#[test]
fn speed_limit_holds() {
    let k = kit(H::default());
    let f = k.src.join("a");
    fs::write(&f, noise(24_000_000)).unwrap();
    let l = Limiter::default();
    l.per_sec.store(12_000_000, Ordering::SeqCst);
    let t = std::time::Instant::now();
    send(&k.a, &|| vec![k.r.addr], &Payload::Files(vec![f]), &SendOpts { my_name: "А", expect: None, streams: 4, retries: 0, limit: &l, ap: None, on_code: &|_, _, _| {} }, &Progress::default()).unwrap();
    assert!(t.elapsed() > Duration::from_millis(1300), "{:?}", t.elapsed());
}
#[test]
fn duplicates_replace_and_skip() {
    use names::{place, Dup};
    let (a, b) = (tmp(), tmp());
    let fill = |d: &PathBuf, t: &str| { fs::create_dir_all(d.join("т")).unwrap(); fs::write(d.join("т/x"), t).unwrap(); fs::write(d.join(format!("т/{t}")), t).unwrap(); };
    fill(&b, "old");
    fill(&a, "new");
    place(&a.join("т"), &b, "т", Dup::Skip).unwrap();
    assert_eq!(fs::read(b.join("т/x")).unwrap(), b"old");
    assert_eq!(fs::read(b.join("т/new")).unwrap(), b"new");
    let a = tmp();
    fill(&a, "new");
    place(&a.join("т"), &b, "т", Dup::Replace).unwrap();
    assert_eq!(fs::read(b.join("т/x")).unwrap(), b"new");
    assert_eq!(fs::read(b.join("т/old")).unwrap(), b"old", "зайвого не видаляє");
}
/// Дозволений, але зловмисний відправник: сміття, чужі шляхи, шматки поза межами. Отримувач має вціліти.
#[test]
fn hostile_sender_cannot_break_out() {
    use wire::*;
    let k = kit(H::default());
    let open = || { let c = rustls::ClientConnection::new(k.a.client.clone(), "khort".try_into().unwrap()).unwrap(); let s = TcpStream::connect(k.r.addr).unwrap(); s.set_read_timeout(Some(Duration::from_secs(5))).unwrap(); rustls::StreamOwned::new(c, s) };
    let offer = |files: Vec<Entry>, honest: bool| {
        let mut t = open();
        let n = random();
        put(&mut t, &First::Hello { version: VERSION, name: "зло\u{202e}\n".into(), commit: *blake3::hash(&n).as_bytes() }).unwrap();
        let _: HelloBack = get(&mut t).unwrap();
        put(&mut t, &Offer { reveal: if honest { n } else { random() }, files, text: None, clip: false, hold: false }).unwrap();
        let a = get::<Answer>(&mut t).ok();
        (t, a)
    };
    let e = |p: &str, size| Entry { path: p.into(), size, mtime: 1, dir: false };
    for p in ["../x", "/etc/x", "a/../../x", "C:\\x", "\\\\srv\\x", ""] { assert!(offer(vec![e(p, 1)], true).1.is_none(), "{p}"); }
    assert!(offer(vec![e("a", 1)], false).1.is_none(), "підмінене число для коду");
    assert!(matches!(offer(vec![e("a", 1), e("A", 1)], true).1, Some(Answer::No(_))));
    assert!(offer(vec![e("a", u64::MAX), e("b", 9)], true).1.is_none(), "переповнення");
    assert!(matches!(offer(vec![e("a", 1 << 50)], true).1, Some(Answer::No(_))), "більше за диск");
    assert!(matches!(offer(vec![e("a", 1), e("a/b", 1)], true).1, Some(Answer::No(_)) | Some(Answer::Yes { .. })));
    let (mut c, a) = offer(vec![e("ok.bin", 10)], true);
    let Some(Answer::Yes { token, .. }) = a else { panic!() };
    let h = |b: &[u8]| *blake3::hash(b).as_bytes();
    for (f, ch, len, hash) in [(7, 0, 10, h(&[0; 10])), (0, 5, 10, h(&[0; 10])), (0, 0, 11, h(&[0; 11])), (0, 0, u32::MAX, [0; 32]), (0, 0, 10, [0; 32])] {
        let mut t = open();
        put(&mut t, &First::Stream { token }).unwrap();
        let _ = Head { file: f, chunk: ch, len, hash }.write(&mut t);
        let _ = t.write_all(&vec![0; len.min(64) as usize]);
        let _ = t.flush();
        assert!(!matches!(t.read(&mut [0]), Ok(n) if n > 0));
    }
    // «Усе надіслано», хоча не надіслано нічого.
    put(&mut c, &Go::Finish).unwrap();
    assert!(get::<Finished>(&mut c).unwrap().error.is_some());
    assert!(!k.dest.join("ok.bin").exists());
    for i in 0..300u32 { let mut t = open(); let b = noise(1 + i as usize * 3); let _ = t.write_all(&b); let _ = t.flush(); }
    // Після всього цього звичайна передача працює.
    let f = k.src.join("після.txt");
    fs::write(&f, "живий").unwrap();
    std::thread::sleep(Duration::from_millis(500));
    go(&k, k.r.addr, None, Payload::Files(vec![f]), &Progress::default()).0.unwrap();
    assert!(k.dest.join("після.txt").exists());
}
#[test]
#[ignore]
fn many_small_files() {
    let k = kit(H::default());
    let d = k.src.join("d");
    fs::create_dir_all(&d).unwrap();
    for i in 0..20_000 { fs::write(d.join(i.to_string()), noise(2000)).unwrap(); }
    let t = std::time::Instant::now();
    go(&k, k.r.addr, None, Payload::Files(vec![d]), &Progress::default()).0.unwrap();
    println!("20 000 дрібних файлів: {:.2} с", t.elapsed().as_secs_f64());
    assert_eq!(fs::read_dir(k.dest.join("d")).unwrap().count(), 20_000);
}
#[test]
#[ignore]
fn speed() {
    let k = kit(H::default());
    let f = k.src.join("big");
    fs::write(&f, noise(1_500_000_000)).unwrap();
    let t = std::time::Instant::now();
    go(&k, k.r.addr, None, Payload::Files(vec![f]), &Progress::default()).0.unwrap();
    println!("{:.0} МБ/с", 1500.0 / t.elapsed().as_secs_f64());
}
