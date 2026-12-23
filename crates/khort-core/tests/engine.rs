use khort_core::{engine::*, localsend, names::Dup, *};
use std::{fs, path::PathBuf, sync::{atomic::*, Arc, Mutex, MutexGuard}, time::{Duration, Instant}};

static N: AtomicUsize = AtomicUsize::new(0);
// Порт пошуку LocalSend один на всіх, тож тести рушія йдуть по черзі.
static ONE: Mutex<()> = Mutex::new(());
fn one() -> MutexGuard<'static, ()> { ONE.lock().unwrap_or_else(|e| e.into_inner()) }
fn tmp() -> PathBuf {
    let p = std::env::temp_dir().join(format!("khort-e-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}
#[allow(dead_code)]
struct K { e: Arc<Engine>, dest: PathBuf, dir: PathBuf }
impl Drop for K { fn drop(&mut self) { self.e.shutdown(); } }
fn start(name: &str) -> K { let (dir, dest) = (tmp(), tmp()); K { e: Engine::start_on(&dir, name, dest.clone(), Box::new(NoPlatform), 0, 0).unwrap(), dest, dir } }
fn wait(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() { assert!(t.elapsed() < Duration::from_secs(15), "не дочекався: {what}"); std::thread::sleep(Duration::from_millis(30)); }
}
fn see(a: &K, b: &K) { wait("пошук", || a.e.device(b.e.me.id).is_some_and(|d| d.online())); }
fn state(k: &K, uid: u64) -> State { k.e.transfers().iter().find(|t| t.uid == uid).unwrap().state }
fn uid(k: &K) -> Option<u64> { k.e.with_request(|r| r.uid) }

#[test]
fn ask_trust_then_silent_then_forget() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    see(&a, &b);
    let f = tmp().join("звіт.txt");
    fs::write(&f, "дані").unwrap();
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f.clone()]))[0];
    wait("запит", || uid(&b).is_some());
    let code = b.e.with_request(|r| { assert_eq!((r.name.as_str(), r.count, r.localsend), ("А", 1, false)); r.code.clone() }).unwrap();
    wait("код", || a.e.transfers()[0].code == code);
    b.e.answer(uid(&b).unwrap(), Reply::yes(true));
    wait("кінець", || state(&a, u) == State::Done);
    assert_eq!(fs::read_to_string(b.dest.join("звіт.txt")).unwrap(), "дані");
    // Тепер довіряє: без запиту, тест швидкості дозволено.
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f.clone()]))[0];
    wait("друга", || state(&a, u) == State::Done);
    assert!(b.dest.join("звіт (2).txt").exists());
    assert!(a.e.speed_test(b.e.me.id).unwrap() > 0);
    assert!(b.e.speed_test(a.e.me.id).is_err(), "довіра діє в один бік");
    assert_eq!(b.e.history().len(), 2);
    assert!(b.e.events().iter().any(|e| matches!(e, Event::Received { trusted: true, .. })));
    // Налаштування й довіра переживають перезапуск.
    let saved: Vec<Known> = serde_json::from_slice(&fs::read(b.dir.join("devices.json")).unwrap()).unwrap();
    assert!(saved.iter().any(|k| k.trusted && k.id == a.e.me.id.to_string()));
    b.e.forget(a.e.me.id);
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f]))[0];
    wait("знову питає", || uid(&b).is_some());
    b.e.answer(uid(&b).unwrap(), Reply::No);
    wait("відмова", || state(&a, u) == State::Rejected);
}
#[test]
fn settings_are_enforced() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    see(&a, &b);
    let f = tmp().join("x");
    fs::write(&f, "1").unwrap();
    let all = [Payload::Files(vec![f.clone()]), Payload::Text("т".into()), Payload::Clip("б".into())];
    let base = b.e.settings();
    for (s, what) in [(Settings { files: false, ..base.clone() }, 0), (Settings { text: false, ..base.clone() }, 1), (Settings { clip: false, ..base.clone() }, 2), (Settings { only_trusted: true, ..base.clone() }, 0), (Settings { dnd: true, ..base.clone() }, 1)] {
        b.e.set(s);
        let u = a.e.send(&[b.e.me.id], all[what].clone())[0];
        wait("відмова", || state(&a, u) == State::Rejected);
        assert!(uid(&b).is_none(), "людину не турбує");
    }
    b.e.edit(a.e.me.id, "А", |k| k.trusted = true);
    b.e.set(Settings { clip: true, per_device: true, dup: Dup::Replace, dnd: true, only_trusted: true, ..base });
    for p in &all { let u = a.e.send(&[b.e.me.id], p.clone())[0]; wait("довірений", || state(&a, u) == State::Done); }
    assert!(b.dest.join("А").join("x").exists());
    assert_eq!(b.e.events().iter().filter(|e| matches!(e, Event::Text { copy: true, .. })).count(), 2);
}
#[test]
fn queue_waits_for_device_and_survives_restart() {
    let _g = one();
    let (da, db, dest) = (tmp(), tmp(), tmp());
    let f = tmp().join("пізніше.bin");
    fs::write(&f, vec![7; 5_000_000]).unwrap();
    let open = |d: &PathBuf, n: &str, dest: &PathBuf| Engine::start_on(d, n, dest.clone(), Box::new(NoPlatform), 0, 0).unwrap();
    let b = open(&db, "Б", &dest);
    let bid = b.me.id;
    let a = open(&da, "А", &tmp());
    b.edit(a.me.id, "А", |k| k.trusted = true);
    a.edit(bid, "Б", |k| k.trusted = true);
    b.shutdown();
    wait("зник", || !a.device(bid).unwrap().online());
    a.send(&[bid], Payload::Files(vec![f]));
    assert_eq!(a.queued().len(), 1);
    a.shutdown();
    drop(a);
    let a = open(&da, "А", &tmp());
    assert_eq!(a.queued().len(), 1, "черга пережила перезапуск");
    let b = open(&db, "Б", &dest);
    wait("дійшло", || dest.join("пізніше.bin").exists());
    wait("черга порожня", || a.queued().is_empty());
    a.shutdown();
    b.shutdown();
}
#[test]
fn stranger_leaves_and_request_disappears() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    see(&a, &b);
    let u = a.e.send(&[b.e.me.id], Payload::Text("гей".into()))[0];
    wait("запит", || uid(&b).is_some());
    a.e.cancel(u);
    wait("скасовано", || state(&a, u) == State::Cancelled);
    wait("запит зник", || uid(&b).is_none());
}
#[test]
fn receiver_can_cancel() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    see(&a, &b);
    b.e.edit(a.e.me.id, "А", |k| k.trusted = true);
    a.e.set(Settings { limit: true, limit_mb: 10, ..a.e.settings() });
    let f = tmp().join("великий");
    fs::write(&f, vec![1; 80_000_000]).unwrap();
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f]))[0];
    wait("пішло", || b.e.transfers().iter().any(|t| t.done > 0));
    let r = b.e.transfers()[0].uid;
    b.e.cancel(r);
    wait("відправник зупинився", || state(&a, u) == State::Rejected);
    assert_eq!(state(&b, r), State::Cancelled);
    assert!(!b.dest.join("великий").exists());
}
#[test]
fn localsend_both_ways_and_never_trusted() {
    let _g = one();
    struct H(PathBuf, Mutex<Vec<(String, bool)>>, AtomicUsize);
    impl Handler for H {
        fn decide(&self, o: &Offered) -> Choice { self.1.lock().unwrap().push((o.text.clone().unwrap_or_default(), o.localsend)); Choice::Accept { dest: self.0.clone(), dup: Dup::Rename, mark: false, skip: Default::default() } }
        fn finished(&self, _: [u8; 32], _: &[PathBuf]) { self.2.fetch_add(1, Ordering::SeqCst); }
    }
    let dest = tmp();
    let h = Arc::new(H(dest.clone(), Default::default(), AtomicUsize::new(0)));
    let (a, b) = (Arc::new(Identity::load_or_create(&tmp()).unwrap()), Arc::new(Identity::load_or_create(&tmp()).unwrap()));
    let lb = localsend::LocalSend::start(b.clone(), "Б", 0, h.clone()).unwrap();
    let la = localsend::LocalSend::start(a, "А", 0, h.clone()).unwrap();
    let mut p = localsend::Peer { id: b.id, info: localsend::Info { alias: "Б".into(), fingerprint: b.sha.clone(), protocol: "https".into(), ..Default::default() }, addr: ([127, 0, 0, 1], lb.port()).into(), seen: Instant::now() };
    let d = tmp().join("тека");
    fs::create_dir_all(d.join("в")).unwrap();
    fs::write(d.join("в/файл.bin"), vec![9; 3_000_001]).unwrap();
    fs::write(d.join("порожній"), b"").unwrap();
    la.send(&p, &Payload::Files(vec![d]), &Progress::default(), &Limiter::default()).unwrap();
    assert_eq!(fs::read(dest.join("тека/в/файл.bin")).unwrap().len(), 3_000_001);
    assert!(dest.join("тека/порожній").exists());
    la.send(&p, &Payload::Text("привіт".into()), &Progress::default(), &Limiter::default()).unwrap();
    let g = h.1.lock().unwrap();
    assert!(g.iter().all(|x| x.1) && g[1].0 == "привіт");
    drop(g);
    assert_eq!(h.2.load(Ordering::SeqCst), 2);
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 1, "тимчасове прибрано");
    p.info.fingerprint = "00".repeat(32);
    assert!(la.send(&p, &Payload::Text("x".into()), &Progress::default(), &Limiter::default()).is_err(), "чужий відбиток");
}
#[test]
fn magic_packet() {
    let m = engine::magic("6C:4B:90:A5:4B:0F").unwrap();
    assert_eq!((m.len(), &m[..7]), (102, &[255, 255, 255, 255, 255, 255, 0x6c][..]));
    assert!(engine::magic("00:00:00:00:00:00").is_none() && engine::magic("x").is_none());
}

// ---- 1.1
fn friends() -> (K, K) {
    let (a, b) = (start("А"), start("Б"));
    for k in [&a, &b] { k.e.set(Settings { localsend: false, ..k.e.settings() }); }
    a.e.edit(b.e.me.id, "Б", |k| k.trusted = true);
    b.e.edit(a.e.me.id, "А", |k| k.trusted = true);
    see(&a, &b);
    (a, b)
}
fn big(mb: usize) -> PathBuf { let f = tmp().join("великий.bin"); fs::write(&f, (0..mb * 1_000_000).map(|i| (i / 4096 % 251) as u8).collect::<Vec<_>>()).unwrap(); f }
fn slow(k: &K, mb: u32) { k.e.set(Settings { limit: true, limit_mb: mb, ..k.e.settings() }); }
fn names(d: &PathBuf) -> Vec<String> { let mut v: Vec<_> = fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect(); v.sort(); v }
fn part(k: &K, u: u64, n: u64) { wait("частина", || k.e.transfers().iter().any(|t| t.uid == u && t.done > n)); }

#[test]
fn cancel_on_either_side_ends_both_and_leaves_nothing() {
    let _g = one();
    let (a, b) = friends();
    slow(&a, 10);
    let f = big(60);
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f.clone()]))[0];
    part(&a, u, 9_000_000);
    a.e.cancel(u);
    wait("отримувач знає", || b.e.transfers()[0].state == State::Cancelled);
    wait("тимчасове прибрано", || names(&b.dest).is_empty());
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f]))[0];
    part(&a, u, 9_000_000);
    let r = b.e.transfers().iter().find(|t| t.live()).unwrap().uid;
    b.e.cancel(r);
    wait("відправник знає", || state(&a, u) == State::Rejected);
    wait("тимчасове прибрано", || names(&b.dest).is_empty());
    assert!(a.e.queued().is_empty());
}
#[test]
fn pause_keeps_the_part_and_goes_on() {
    let _g = one();
    let (a, b) = friends();
    slow(&a, 10);
    let f = big(40);
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f.clone()]))[0];
    part(&a, u, 9_000_000);
    a.e.pause(u, true);
    wait("пауза в обох", || state(&a, u) == State::Paused && b.e.transfers()[0].state == State::Paused);
    std::thread::sleep(Duration::from_millis(800));
    let d = a.e.transfers()[0].done;
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(d, a.e.transfers()[0].done);
    a.e.pause(u, false);
    let mut top = 0f64;
    wait("кінець", || { top = top.max(a.e.transfers()[0].speed).max(b.e.transfers()[0].speed); state(&a, u) == State::Done });
    assert!(top < 40e6, "докачане не рахується як швидкість: {top}");
    assert_eq!(b.e.transfers().len(), 1);
    assert_eq!(fs::read(b.dest.join("великий.bin")).unwrap(), fs::read(f).unwrap());
}
#[test]
fn closing_the_app_mid_transfer_loses_nothing() {
    let _g = one();
    let (da, dest_a) = (tmp(), tmp());
    let b = start("Б");
    let open = || Engine::start_on(&da, "А", dest_a.clone(), Box::new(NoPlatform), 0, 0).unwrap();
    let a = open();
    b.e.edit(a.me.id, "А", |k| k.trusted = true);
    a.set(Settings { limit: true, limit_mb: 10, localsend: false, ..a.settings() });
    wait("пошук", || a.device(b.e.me.id).is_some_and(|d| d.online()));
    a.send(&[b.e.me.id], Payload::Files(vec![big(40)]));
    wait("частина", || a.transfers().iter().any(|t| t.done > 9_000_000));
    assert!(a.queued().is_empty(), "те, що йде, не показуємо як чергу");
    a.shutdown();
    drop(a);
    std::thread::sleep(Duration::from_secs(1));
    let a = open();
    wait("докачано саме", || b.dest.join("великий.bin").exists());
    wait("черга чиста", || a.transfers().iter().all(|t| !t.live()) && a.queued().is_empty());
    a.shutdown();
}
#[test]
fn only_chosen_files_and_question_about_duplicates() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    see(&a, &b);
    let d = tmp();
    for (n, z) in [("а.txt", 10usize), ("б.bin", 6_000_000), ("в.txt", 0), ("г.txt", 5)] { fs::write(d.join(n), vec![1; z]).unwrap(); }
    let all = |v: &[&str]| Payload::Files(v.iter().map(|n| d.join(n)).collect());
    let u = a.e.send(&[b.e.me.id], all(&["а.txt", "б.bin", "в.txt", "г.txt"]))[0];
    wait("запит", || uid(&b).is_some());
    let skip = b.e.with_request(|r| r.files.iter().filter(|f| f.1.path != "а.txt").map(|f| f.0).collect()).unwrap();
    b.e.answer(uid(&b).unwrap(), Reply::Yes { trust: true, dest: None, dup: None, skip });
    wait("кінець", || state(&a, u) == State::Done);
    assert_eq!(names(&b.dest), ["а.txt"]);
    assert_eq!(b.e.history()[0].bytes, 10);
    b.e.set(Settings { dup: Dup::Ask, ..b.e.settings() });
    for (dup, want) in [(Dup::Skip, 1), (Dup::Rename, 2), (Dup::Replace, 2)] {
        let u = a.e.send(&[b.e.me.id], all(&["а.txt"]))[0];
        wait("питає й про довіреного", || uid(&b).is_some());
        assert!(b.e.with_request(|r| r.exists && r.trusted).unwrap());
        b.e.answer(uid(&b).unwrap(), Reply::Yes { trust: false, dest: None, dup: Some(dup), skip: Default::default() });
        wait("кінець", || state(&a, u) == State::Done);
        assert_eq!(names(&b.dest).len(), want);
    }
    let u = a.e.send(&[b.e.me.id], all(&["г.txt"]))[0];
    wait("без питань, коли назва вільна", || state(&a, u) == State::Done);
}
#[test]
fn meeting_needs_both_people() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    see(&a, &b);
    let code = |k: &K| match k.e.meeting().map(|m| m.state) { Some(Pair::Code(c)) => Some(c), _ => None };
    for (x, y) in [(true, false), (false, true), (true, true)] {
        a.e.pair(b.e.me.id);
        wait("код в обох", || code(&a).is_some() && code(&a) == code(&b));
        a.e.meeting_answer(x);
        if x { std::thread::sleep(Duration::from_millis(400)); }
        if b.e.meeting().is_some_and(|m| matches!(m.state, Pair::Code(_))) { b.e.meeting_answer(y); }
        let both = x && y;
        wait("висновок", || [&a, &b].iter().all(|k| k.e.meeting().is_none_or(|m| matches!(m.state, Pair::Done | Pair::Failed(_)))));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!((a.e.device(b.e.me.id).unwrap().trusted, b.e.device(a.e.me.id).unwrap().trusted), (both, both), "{x} {y}");
        for k in [&a, &b] { k.e.meeting_answer(false); }
    }
    // Далі самі міняються адресами й отримують однаковий секрет.
    wait("секрет", || { let (x, y) = (a.e.known(b.e.me.id).unwrap().secret, b.e.known(a.e.me.id).unwrap().secret); x.is_some() && x == y });
}
#[test]
fn hidden_from_strangers_but_not_from_friends() {
    let _g = one();
    let (a, b, c) = (start("А"), start("Б"), start("В"));
    see(&a, &b);
    b.e.edit(a.e.me.id, "А", |k| k.trusted = true);
    a.e.edit(b.e.me.id, "Б", |k| k.trusted = true);
    a.e.set(Settings { see_lan: 1, ..a.e.settings() });
    c.e.refresh();
    b.e.refresh();
    wait("друг бачить", || b.e.device(a.e.me.id).is_some_and(|d| d.online()));
    std::thread::sleep(Duration::from_secs(4));
    assert!(c.e.device(a.e.me.id).is_none(), "незнайомець не бачить");
    a.e.open_for(Duration::from_secs(60));
    wait("показався всім", || c.e.device(a.e.me.id).is_some_and(|d| d.online()));
    a.e.open_for(Duration::ZERO);
    a.e.set(Settings { see_lan: 2, ..a.e.settings() });
    wait("ніхто", || !b.e.device(a.e.me.id).unwrap().online());
}
#[test]
fn clipboard_never_touches_the_disk() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    b.e.set(Settings { clip: true, ..b.e.settings() });
    see(&a, &b);
    let found = || [&a, &b].iter().any(|k| ["queue.json", "history.json"].iter().any(|f| fs::read_to_string(k.dir.join(f)).unwrap_or_default().contains("ПАРОЛЬ")));
    let u = a.e.send(&[b.e.me.id], Payload::Clip("ПАРОЛЬ".into()))[0];
    wait("запит", || uid(&b).is_some());
    assert!(!found());
    b.e.answer(uid(&b).unwrap(), Reply::yes(false));
    wait("дійшло", || state(&a, u) == State::Done);
    assert!(!found());
}
#[test]
fn huge_unwanted_file_costs_nothing_and_known_can_still_be_asked() {
    let _g = one();
    let (a, b) = friends();
    b.e.edit(a.e.me.id, "А", |k| k.ask = true);
    let d = tmp();
    fs::write(d.join("мале.txt"), "так").unwrap();
    // Порожній велетень: 8 ТБ, понад два мільйони шматків, на диску майже нічого.
    fs::File::create(d.join("велетень.bin")).unwrap().set_len(8 << 40).unwrap();
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![d.join("мале.txt"), d.join("велетень.bin")]))[0];
    wait("питає й довіреного", || uid(&b).is_some());
    let skip = b.e.with_request(|r| { assert!(r.trusted); r.files.iter().filter(|f| f.1.size > 100).map(|f| f.0).collect() }).unwrap();
    b.e.answer(uid(&b).unwrap(), Reply::Yes { trust: false, dest: None, dup: None, skip });
    wait("кінець", || state(&a, u) == State::Done);
    assert_eq!(names(&b.dest), ["мале.txt"]);
}
#[test]
fn stranger_is_ignored_after_three_refusals() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    see(&a, &b);
    for _ in 0..3 {
        let u = a.e.send(&[b.e.me.id], Payload::Text("гей".into()))[0];
        wait("запит", || uid(&b).is_some());
        b.e.answer(uid(&b).unwrap(), Reply::No);
        wait("відмова", || state(&a, u) == State::Rejected);
    }
    let u = a.e.send(&[b.e.me.id], Payload::Text("гей".into()))[0];
    wait("відмова без вікна", || state(&a, u) == State::Rejected);
    assert!(uid(&b).is_none());
}
