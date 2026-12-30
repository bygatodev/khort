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
    assert_eq!(b.e.events().iter().filter(|e| matches!(e, Event::Text { copy: true, .. })).count(), 1);
    let talk = b.e.chat(a.e.me.id);
    assert_eq!(talk.iter().filter(|m| m.file.is_none()).map(|m| m.text.as_str()).collect::<Vec<_>>(), ["т"], "текст від довіреного йде в чат");
    // Отриманий файл теж видно в розмові, і він не чекає на прочитання.
    assert!(talk.iter().any(|m| m.text == "x" && m.ok && m.file.as_ref().is_some_and(|f| f.len() == 1)));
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
    // Сказане до цього ще може бути в дорозі.
    std::thread::sleep(Duration::from_millis(1100));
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
/// QR-код: додає саме той пристрій, чий код показано, і відмовляє чужому.
#[test]
fn link_from_a_code_adds_exactly_that_device() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    let port = b.e.link().rsplit(':').next().unwrap().to_string();
    let link = format!("khort://add?i={}&a=127.0.0.1:{port}", b.e.me.id);
    assert_eq!(a.e.add_link(&link).unwrap(), (b.e.me.id, false));
    assert!(a.e.device(b.e.me.id).unwrap().online());
    let other = format!("khort://add?i={}&a=127.0.0.1:{port}", "ab".repeat(32));
    assert!(a.e.add_link(&other).is_err());
    assert!(a.e.add_link(&a.e.link()).is_err() && a.e.add_link("https://example.com").is_err());
}
/// Код з екрана чи NFC: одразу довіряють обидва, але лише раз і лише поки екран відкрито.
#[test]
fn touch_makes_friends_once_and_only_while_open() {
    let _g = one();
    let (a, b, c) = (start("А"), start("Б"), start("В"));
    let link = |k: &K| { let l = k.e.link(); let port = l.rsplit(':').next().unwrap().to_string(); format!("{}a=127.0.0.1:{port}", &l[..l.find("a=").unwrap()]) };
    let old = link(&b);
    assert_eq!(a.e.add_link(&old).unwrap(), (b.e.me.id, false), "екран закрито");
    assert!(!b.e.trusted_ids().contains(&a.e.me.id));
    b.e.open_for(Duration::from_secs(60));
    assert_eq!(a.e.add_link(&old).unwrap(), (b.e.me.id, true));
    assert!(a.e.trusted_ids().contains(&b.e.me.id) && b.e.trusted_ids().contains(&a.e.me.id));
    assert_eq!(a.e.device(b.e.me.id).unwrap().name, "Б");
    assert_eq!((a.e.meeting().unwrap().state, b.e.meeting().unwrap().state), (Pair::Done, Pair::Done));
    assert_eq!(c.e.add_link(&old).unwrap(), (b.e.me.id, false), "слово вже використано");
    assert!(link(&b) != old && !b.e.trusted_ids().contains(&c.e.me.id));
}
/// Обидва натиснули одне на одного тієї ж миті.
#[test]
fn both_start_at_once_and_still_meet() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    see(&a, &b);
    see(&b, &a);
    let code = |k: &K| match k.e.meeting().map(|m| m.state) { Some(Pair::Code(c)) => Some(c), _ => None };
    for _ in 0..2 {
        a.e.pair(b.e.me.id);
        b.e.pair(a.e.me.id);
        std::thread::sleep(Duration::from_millis(700));
        wait("той самий код", || code(&a).is_some() && code(&a) == code(&b));
        for k in [&a, &b] { k.e.meeting_answer(false); }
        std::thread::sleep(Duration::from_millis(400));
        for k in [&a, &b] { k.e.meeting_answer(false); }
    }
    a.e.pair(b.e.me.id);
    b.e.pair(a.e.me.id);
    std::thread::sleep(Duration::from_millis(700));
    for k in [&a, &b] { k.e.meeting_answer(true); }
    wait("знайомі", || a.e.trusted_ids().contains(&b.e.me.id) && b.e.trusted_ids().contains(&a.e.me.id));
}
/// Порт зайнятий іншою програмою, а потім звільнився.
#[test]
fn busy_port_heals_by_itself() {
    let _g = one();
    let l = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let p = l.local_addr().unwrap().port();
    let e = Engine::start_on(&tmp(), "А", tmp(), Box::new(NoPlatform), p, 0).unwrap();
    assert!(e.trouble.lock().unwrap().is_some());
    drop(l);
    let t = Instant::now();
    while e.trouble.lock().unwrap().is_some() { assert!(t.elapsed() < Duration::from_secs(25)); std::thread::sleep(Duration::from_millis(100)); }
    assert!(std::net::TcpStream::connect(("127.0.0.1", p)).is_ok());
    e.shutdown();
}
#[test]
fn forgotten_device_gets_nothing_from_the_queue() {
    let _g = one();
    let a = start("А");
    let id = DeviceId([7; 32]);
    a.e.edit(id, "Зниклий", |k| k.trusted = true);
    a.e.send(&[id], Payload::Text("т".into()));
    assert_eq!(a.e.queued().len(), 1);
    a.e.forget(id);
    assert!(a.e.queued().is_empty());
}

// ---- захищений режим і чат
fn safe(k: &K) { k.e.set(Settings { safe: true, ..k.e.settings() }); }
fn befriend(a: &K, b: &K) {
    b.e.open_for(Duration::from_secs(60));
    let l = b.e.link();
    let port = l.rsplit(':').next().unwrap().to_string();
    assert!(a.e.add_link(&format!("{}a=127.0.0.1:{port}", &l[..l.find("a=").unwrap()])).unwrap().1);
    for k in [a, b] { k.e.meeting_answer(true); }
    b.e.open_for(Duration::ZERO);
}
fn auto(a: &K, b: &K) { a.e.edit(b.e.me.id, "", |k| k.ask = false); }
/// Що побачить сторонній, який просто під'єднався й почав TLS.
fn answers(k: &K, first: &[u8]) -> usize {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(("127.0.0.1", k.e.port())).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    s.write_all(first).unwrap();
    s.read(&mut [0; 64]).unwrap_or(0)
}
#[test]
fn protected_mode_hides_from_strangers_but_not_from_friends() {
    let _g = one();
    let (a, b, c) = (start("А"), start("Б"), start("Чужий"));
    befriend(&a, &b);
    assert!(b.e.known(a.e.me.id).unwrap().ask, "новий довірений спершу питає");
    auto(&b, &a);
    safe(&b);
    std::thread::sleep(Duration::from_millis(300));
    a.e.refresh();
    c.e.refresh();
    see(&a, &b);
    c.e.search();
    std::thread::sleep(Duration::from_secs(4));
    assert!(c.e.device(b.e.me.id).is_none(), "чужий не бачить");
    assert_eq!(answers(&b, &[0x16, 3, 1, 0, 5, 1, 0, 0, 1, 0]), 0);
    assert_eq!(answers(&b, &[7; 56]), 0, "і на вигаданий стукіт мовчок");
    assert!(c.e.add_ip(&format!("127.0.0.1:{}", b.e.port())).is_err());
    let f = tmp().join("x.bin");
    fs::write(&f, vec![5; 9_000_000]).unwrap();
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f]))[0];
    wait("довірений надсилає", || state(&a, u) == State::Done);
    assert_eq!(fs::read(b.dest.join("x.bin")).unwrap().len(), 9_000_000);
    // Маячок: видно всім, але надсилати й далі можуть лише довірені.
    b.e.open_for(Duration::from_secs(5));
    see(&c, &b);
    let u = c.e.send(&[b.e.me.id], Payload::Text("гей".into()))[0];
    wait("чужому відмовлено", || state(&c, u) == State::Rejected);
    wait("маячок згас", || !b.e.beacon());
    std::thread::sleep(Duration::from_millis(1100));
    c.e.refresh();
    std::thread::sleep(Duration::from_secs(4));
    assert!(c.e.device(b.e.me.id).is_none_or(|d| !d.online()), "після маячка знову не видно");
    assert_eq!(answers(&b, &[0x16, 3, 1, 0, 5, 1, 0, 0, 1, 0]), 0);
}
#[test]
fn both_protected_meet_by_code_only() {
    let _g = one();
    let (a, b, c) = (start("А"), start("Б"), start("Чужий"));
    safe(&a);
    safe(&b);
    b.e.open_code(Duration::from_secs(60));
    assert!(!b.e.beacon());
    let l = b.e.link();
    let l = format!("{}a=127.0.0.1:{}", &l[..l.find("a=").unwrap()], b.e.port());
    // Хто знає адресу, але не бачив коду, нічого не доб'ється.
    let word = l.split("k=").nth(1).unwrap().split('&').next().unwrap();
    assert!(c.e.add_link(&l.replace(word, &"0".repeat(32))).is_err());
    assert_eq!(a.e.add_link(&l).unwrap(), (b.e.me.id, true));
    assert_eq!(b.e.open_left(), 0, "познайомились: код згорів і екран закрито");
    assert!(c.e.add_link(&l).is_err());
    a.e.refresh();
    b.e.refresh();
    see(&a, &b);
    see(&b, &a);
    a.e.say(b.e.me.id, "чуєш?");
    wait("чат", || b.e.chat(a.e.me.id).iter().any(|m| m.text == "чуєш?"));
}
#[test]
fn pairing_by_digits_with_beacon_in_protected_mode() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    safe(&a);
    safe(&b);
    b.e.open_for(Duration::from_secs(60));
    a.e.refresh();
    see(&a, &b);
    a.e.term.store(1, Ordering::SeqCst);
    assert!(a.e.pair(b.e.me.id));
    let code = |k: &K| match k.e.meeting().map(|m| m.state) { Some(Pair::Code(c)) => Some(c), _ => None };
    wait("код", || code(&a).is_some() && code(&a) == code(&b));
    for k in [&a, &b] { k.e.meeting_answer(true); }
    wait("знайомі", || a.e.trusted_ids().contains(&b.e.me.id) && b.e.trusted_ids().contains(&a.e.me.id));
    assert_eq!(a.e.known(b.e.me.id).unwrap().secret, b.e.known(a.e.me.id).unwrap().secret);
    assert!(!b.e.beacon(), "маячок згасає після знайомства");
    let u = a.e.known(b.e.me.id).unwrap().until;
    assert!(u > now() + 6 * 86400 && u <= now() + 7 * 86400 + 5);
    // Строк минув: зникає зі списку, і повернутись сам не може.
    a.e.edit(b.e.me.id, "", |k| k.until = now() - 1);
    assert!(!a.e.trusted_ids().contains(&b.e.me.id));
    wait("забутий", || a.e.known(b.e.me.id).is_none());
    assert!(!b.e.speed_test(a.e.me.id).is_ok());
}
#[test]
fn forgotten_loses_everything_at_once() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    befriend(&a, &b);
    auto(&b, &a);
    safe(&b);
    see(&a, &b);
    a.e.set(Settings { limit: true, limit_mb: 10, ..a.e.settings() });
    let f = tmp().join("великий");
    fs::write(&f, vec![1; 80_000_000]).unwrap();
    a.e.send(&[b.e.me.id], Payload::Files(vec![f]));
    wait("пішло", || b.e.transfers().iter().any(|t| t.done > 0));
    a.e.say(b.e.me.id, "таємне");
    wait("чат", || !b.e.chat(a.e.me.id).is_empty());
    let ids = b.e.air_tag();
    assert_eq!(a.e.whose(&ids), Some(b.e.me.id));
    b.e.forget(a.e.me.id);
    assert!(b.e.chat(a.e.me.id).is_empty());
    wait("передачу зупинено", || !b.e.busy());
    assert!(!b.dest.join("великий").exists());
    assert_eq!(a.e.whose(&b.e.air_tag()), None, "забутий більше не впізнає");
    a.e.refresh();
    std::thread::sleep(Duration::from_secs(4));
    assert!(a.e.device(b.e.me.id).is_none_or(|d| !d.online()));
    assert!(a.e.speed_test(b.e.me.id).is_err());
}
#[test]
fn different_keys_come_together_without_losing_touch() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    befriend(&a, &b);
    let same = || a.e.known(b.e.me.id).unwrap().secret == b.e.known(a.e.me.id).unwrap().secret;
    assert!(same());
    see(&a, &b);
    see(&b, &a);
    // Відповідь колись не дійшла: в одного новий ключ і старий поруч, в іншого лише старий.
    b.e.edit(a.e.me.id, "", |k| { k.old = k.secret; k.secret = Some([9; 32]); });
    assert!(!same());
    let u = a.e.say(b.e.me.id, "зі старим ключем");
    assert!(u);
    wait("старий ключ ще відчиняє", || !b.e.chat(a.e.me.id).is_empty());
    wait("ключі зійшлися", same);
}
#[test]
fn chat_waits_for_the_other_and_keeps_order() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    assert!(!a.e.say(b.e.me.id, "незнайомцю"), "чат лише з довіреними");
    befriend(&a, &b);
    b.e.set(Settings { text: false, ..b.e.settings() });
    see(&a, &b);
    for i in 0..30 { a.e.say(b.e.me.id, &format!("№{i}")); }
    std::thread::sleep(Duration::from_millis(600));
    assert!(a.e.chat(b.e.me.id).iter().all(|m| !m.ok) && b.e.chat(a.e.me.id).is_empty(), "там чат вимкнено");
    b.e.set(Settings { text: true, ..b.e.settings() });
    wait("усе дійшло", || a.e.chat(b.e.me.id).iter().all(|m| m.ok));
    assert_eq!(b.e.chat(a.e.me.id).iter().map(|m| m.text.clone()).collect::<Vec<_>>(), (0..30).map(|i| format!("№{i}")).collect::<Vec<_>>());
    assert_eq!(b.e.device(a.e.me.id).unwrap().unread, 30);
    assert!(b.e.events().iter().any(|e| matches!(e, Event::Chat { from, .. } if from == "А")));
    assert!(!b.e.events().iter().any(|e| matches!(e, Event::Text { .. })), "у буфер не потрапляє");
    b.e.read(a.e.me.id);
    assert_eq!(b.e.device(a.e.me.id).unwrap().unread, 0);
    // «До закриття чату»: зникає все доставлене.
    a.e.set(Settings { vanish: 2, ..a.e.settings() });
    a.e.close_chat(b.e.me.id);
    assert!(a.e.chat(b.e.me.id).is_empty() && b.e.chat(a.e.me.id).len() == 30);
    b.e.edit(a.e.me.id, "", |_| {});
    assert!(b.dir.join("chat.json").exists());
}
#[test]
fn company_rule_cannot_be_switched_off() {
    let _g = one();
    let a = start("А");
    a.e.force(true);
    a.e.set(Settings { safe: false, localsend: true, ..a.e.settings() });
    assert!(a.e.settings().safe && a.e.see().quiet);
}
/// Довіреного в захищеному режимі знаходимо й за самою адресою (так само впізнаємо дзвінок через Bluetooth), а незнайомець відповіді не має.
#[test]
fn protected_friend_answers_by_address() {
    let _g = one();
    let (a, b, c) = (start("А"), start("Б"), start("В"));
    befriend(&a, &b);
    safe(&b);
    let at = std::net::SocketAddr::from(([127, 0, 0, 1], b.e.port()));
    assert_eq!(a.e.who(at), Some(b.e.me.id));
    assert_eq!(c.e.who(at), None);
}
/// Перевірка зв'язку бачить обидва напрямки, а незнайомцю назад ніхто не дзвонить.
#[test]
fn check_sees_both_directions() {
    let _g = one();
    let (a, b, c) = (start("А"), start("Б"), start("В"));
    befriend(&a, &b);
    see(&a, &b);
    let r = a.e.check(b.e.me.id);
    assert!(r.seen && r.out && r.back == Some(true), "{r:?}");
    see(&c, &b);
    let r = c.e.check(b.e.me.id);
    assert!(r.back.is_none(), "{r:?}");
}
/// Нове з папки йде саме, старе лишається.
#[test]
fn folder_sends_new_files_by_itself() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    befriend(&a, &b);
    see(&a, &b);
    b.e.edit(a.e.me.id, "А", |k| k.ask = false);
    let d = a.dir.join("camera");
    fs::create_dir_all(&d).unwrap();
    fs::write(d.join("old.jpg"), b"old").unwrap();
    a.e.set(Settings { auto_dir: d.clone(), auto_to: b.e.me.id.to_string(), ..a.e.settings() });
    std::thread::sleep(Duration::from_secs(6));
    fs::write(d.join("new.jpg"), b"new").unwrap();
    wait("дійшло", || b.e.settings().dest.join("new.jpg").exists());
    assert!(!b.e.settings().dest.join("old.jpg").exists());
}
/// Не надісланий знімок екрана зникає з диска після перезапуску.
#[test]
fn unsent_screenshots_do_not_stay() {
    let d = std::env::temp_dir().join(format!("khort-shots-{}", std::process::id()));
    std::fs::create_dir_all(d.join("shots")).unwrap();
    std::fs::write(d.join("shots/Screenshot.png"), b"x").unwrap();
    struct No;
    impl khort_core::engine::Platform for No {}
    let e = Engine::start_on(&d, "А", d.join("in"), Box::new(No), 0, 0).unwrap();
    assert!(!d.join("shots/Screenshot.png").exists());
    e.shutdown();
    let _ = std::fs::remove_dir_all(&d);
}
#[test]
fn app_channel_needs_both_and_dies_at_once() {
    let _g = one();
    let (a, b) = (start("А"), start("Б")); see(&a, &b); see(&b, &a);
    let (ia, ib) = (a.e.me.id, b.e.me.id);
    b.e.on_app(Arc::new(|from, _, app| (app == "potik").then(|| { let f = from.to_string(); Box::new(move |q: &[u8]| { let mut v = f.clone().into_bytes(); v.extend(q); Ok(v) }) as khort_core::recv::AppCall })));
    let trust = |x: &K, id, app: bool| { x.e.edit(id, "п", |k| k.trusted = true); x.e.allow_app(id, "п", "potik", app); };
    let no = |w: &str| { let e = a.e.app_open(ib, "potik").err().unwrap_or_default(); assert!(e.contains(w), "{e}"); };
    no("ще не дозволено"); trust(&a, ib, true); no("не дозволили"); trust(&b, ia, false); no("не дозволили"); trust(&b, ia, true);
    let mut c = a.e.app_open(ib, "potik").unwrap(); assert_eq!(c(b"!").unwrap(), format!("{ia}!").into_bytes());
    assert_eq!(c(&vec![1; 5 << 20]).unwrap().len(), (5 << 20) + ia.to_string().len());
    assert!(a.e.app_open(ib, "інша").is_err()); a.e.allow_app(ib, "п", "інша", true); b.e.allow_app(ia, "п", "інша", true); assert!(a.e.app_open(ib, "інша").err().unwrap().contains("не працює"));
    // Заборона рве вже відкритий канал. Дозвіл назад його не воскрешає.
    b.e.allow_app(ia, "п", "potik", false); assert!(c(b"!").is_err()); b.e.allow_app(ia, "п", "potik", true); assert!(c(b"!").is_err());
    let mut c = a.e.app_open(ib, "potik").unwrap(); assert!(c(b"1").is_ok()); b.e.forget(ia); assert!(c(b"!").is_err());
}
#[test]
fn messages_can_be_answered_corrected_and_erased_on_both() {
    let _g = one();
    let (a, b) = (start("А"), start("Б"));
    befriend(&a, &b);
    see(&a, &b);
    see(&b, &a);
    let (x, y) = (a.e.me.id, b.e.me.id);
    assert!(a.e.say(y, "зустріч о 5") && a.e.say(y, "зайве"));
    wait("дійшли", || b.e.chat(x).len() == 2 && a.e.chat(y).iter().all(|m| m.ok));
    let (one, two) = (a.e.chat(y)[0].id.clone(), a.e.chat(y)[1].id.clone());
    // Відповідь знає, про що вона, на обох боках.
    assert!(b.e.say_to(x, "буду", Some(one.clone())));
    wait("відповідь", || a.e.chat(y).iter().any(|m| m.text == "буду" && m.re.as_deref() == Some(&one)));
    let theirs = a.e.chat(y).into_iter().find(|m| !m.out).unwrap().id;
    // Чужого не змінити навіть у себе.
    assert!(!a.e.amend(y, &theirs, "не буду") && !a.e.erase(y, &theirs));
    assert!(a.e.amend(y, &one, "зустріч о 6") && a.e.erase(y, &two));
    wait("зміни", || { let c = b.e.chat(x); c[0].text == "зустріч о 6" && c[0].edited && c[1].gone && c[1].text.is_empty() });
    wait("доставлено", || a.e.chat(y).iter().all(|m| !m.todo));
    assert!(!a.e.amend(y, &two, "воскресло"), "видалене не повертається");
    assert!(!fs::read_to_string(b.dir.join("chat.json")).unwrap().contains("зайве"), "на диску теж немає");
    // Інший зараз вимкнений: зміни дійдуть потім, а не надіслане взагалі зникне без сліду.
    let (dir, dest) = (b.dir.clone(), b.dest.clone());
    b.e.shutdown();
    wait("зник", || !a.e.device(y).unwrap().online());
    assert!(a.e.amend(y, &one, "зустріч о 7") && a.e.say(y, "чернетка"));
    let d = a.e.chat(y).last().unwrap().id.clone();
    assert!(a.e.erase(y, &d));
    a.e.clear_chat(y);
    assert!(a.e.chat(y).is_empty());
    // Видалення в обох переживає навіть очищення чату.
    a.e.say(y, "ще одне");
    std::mem::forget(b);
    let b = K { e: Engine::start_on(&dir, "Б", dest, Box::new(NoPlatform), 0, 0).unwrap(), dest: tmp(), dir };
    a.e.refresh();
    b.e.refresh();
    wait("останнє", || b.e.chat(x).last().is_some_and(|m| m.text == "ще одне"));
    assert!(b.e.chat(x).iter().all(|m| m.text != "чернетка"));
    let o = a.e.chat(y).last().unwrap().id.clone();
    a.e.erase(y, &o);
    a.e.clear_chat(y);
    assert!(a.e.chat(y).is_empty());
    wait("стерто й там", || b.e.chat(x).last().is_some_and(|m| m.gone));
}
#[test]
fn receiver_can_pause_and_go_on() {
    let _g = one();
    let (a, b) = friends();
    slow(&a, 20);
    let f = big(60);
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![f.clone()]))[0];
    wait("пішло", || b.e.transfers().iter().any(|t| t.done > 8_000_000));
    let v = b.e.transfers()[0].uid;
    assert!(b.e.transfers()[0].can_pause());
    b.e.pause(v, true);
    wait("обидва на паузі", || state(&b, v) == State::Paused && state(&a, u) == State::Paused);
    // Продовжити може лише той, хто зупинив.
    assert!(!a.e.transfers()[0].can_pause() && b.e.transfers()[0].can_pause());
    let was = b.e.transfers()[0].done;
    std::thread::sleep(Duration::from_secs(4));
    assert_eq!((state(&b, v), state(&a, u), b.e.transfers()[0].done), (State::Paused, State::Paused, was));
    b.e.pause(v, false);
    wait("кінець", || state(&a, u) == State::Done && state(&b, v) == State::Done);
    assert_eq!(fs::read(b.dest.join("великий.bin")).unwrap(), fs::read(&f).unwrap());
    assert_eq!(b.e.history().len(), 1, "це одна передача, а не дві");
}
#[test]
fn sender_can_give_up_while_receiver_holds() {
    let _g = one();
    let (a, b) = friends();
    slow(&a, 20);
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![big(60)]))[0];
    wait("пішло", || b.e.transfers().iter().any(|t| t.done > 4_000_000));
    let v = b.e.transfers()[0].uid;
    b.e.pause(v, true);
    wait("пауза", || state(&a, u) == State::Paused);
    a.e.cancel(u);
    wait("обидва знають", || state(&a, u) == State::Cancelled && state(&b, v) == State::Cancelled);
    wait("прибрано", || names(&b.dest).is_empty());
    // І навпаки: скасувати може той, хто зупинив.
    let u = a.e.send(&[b.e.me.id], Payload::Files(vec![big(60)]))[0];
    wait("пішло", || b.e.transfers().iter().any(|t| t.live() && t.done > 4_000_000));
    let v = b.e.transfers().iter().find(|t| t.live()).unwrap().uid;
    b.e.pause(v, true);
    wait("пауза", || state(&a, u) == State::Paused);
    b.e.cancel(v);
    wait("відправник знає", || matches!(state(&a, u), State::Rejected | State::Cancelled));
}
#[test]
fn localsend_takes_only_chosen_files() {
    let _g = one();
    struct H(PathBuf, Mutex<u64>);
    impl Handler for H {
        fn decide(&self, o: &Offered) -> Choice { Choice::Accept { dest: self.0.clone(), dup: Dup::Rename, mark: false, skip: o.files.iter().enumerate().filter(|f| f.1.path != "так.txt").map(|f| f.0 as u32).collect() } }
        fn started(&self, _: [u8; 32], o: &Offered) { *self.1.lock().unwrap() = o.bytes; }
    }
    let dest = tmp();
    let h = Arc::new(H(dest.clone(), Mutex::new(0)));
    let (a, b) = (Arc::new(Identity::load_or_create(&tmp()).unwrap()), Arc::new(Identity::load_or_create(&tmp()).unwrap()));
    let lb = localsend::LocalSend::start(b.clone(), "Б", 0, h.clone()).unwrap();
    let la = localsend::LocalSend::start(a, "А", 0, h.clone()).unwrap();
    let p = localsend::Peer { id: b.id, info: localsend::Info { alias: "Б".into(), fingerprint: b.sha.clone(), protocol: "https".into(), ..Default::default() }, addr: ([127, 0, 0, 1], lb.port()).into(), seen: Instant::now() };
    let d = tmp();
    let v: Vec<_> = ["ні.txt", "так.txt", "теж ні.txt"].iter().map(|n| { let f = d.join(n); fs::write(&f, n.repeat(10)).unwrap(); f }).collect();
    la.send(&p, &Payload::Files(v), &Progress::default(), &Limiter::default()).unwrap();
    assert_eq!(names(&dest), ["так.txt"]);
    assert_eq!(*h.1.lock().unwrap(), "так.txt".len() as u64 * 10);
}
/// Проти старої версії: OLD=<peer попередньої версії> cargo test --test engine -- --ignored old_
#[test]
#[ignore]
fn old_sender_waits_through_our_pause() {
    let _g = one();
    let Some(old) = std::env::var_os("OLD") else { return };
    let b = start("Новий");
    let (d, f) = (tmp(), big(60));
    let mut c = std::process::Command::new(old).args([d.as_os_str(), "Старий".as_ref(), f.as_os_str(), "20".as_ref(), "Новий".as_ref()]).stderr(std::process::Stdio::null()).spawn().unwrap();
    wait("запит", || uid(&b).is_some());
    b.e.answer(uid(&b).unwrap(), Reply::yes(true));
    wait("пішло", || b.e.transfers().iter().any(|t| t.done > 8_000_000));
    let v = b.e.transfers()[0].uid;
    b.e.pause(v, true);
    std::thread::sleep(Duration::from_secs(8));
    assert_eq!(state(&b, v), State::Paused);
    b.e.pause(v, false);
    wait("кінець", || state(&b, v) == State::Done);
    assert_eq!(fs::read(b.dest.join("великий.bin")).unwrap(), fs::read(&f).unwrap());
    c.kill().unwrap();
    let _ = c.wait();
}
