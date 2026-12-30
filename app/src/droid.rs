//! Зв'язок з Android: вибір файлів, «Поділитися», сповіщення, буфер, камера, відступи від вирізу.
//! На комп'ютері ті самі функції майже нічого не роблять, тож телефонний вигляд можна перевірити й тут.
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst};
use std::sync::{Mutex, OnceLock};

/// Що прийшло від Android.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub enum In { /// Копіюємо файли з іншої програми.
    Coming(bool), /// true: дала інша програма через «Поділитися».
    /// Відбиток чи PIN: 0 ні, 1 так, 2 не налаштовано.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))] Free(i32), #[cfg_attr(not(target_os = "android"), allow(dead_code))] Chat(khort_core::DeviceId),
    Files(Vec<PathBuf>, bool), Shared(String), Typed(i32, String), /// true: прочитано камерою чи дотиком просто в khort.
    Code(String, bool), Note(String), /// Камеру не відкрили або немає дозволу.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))] NoShoot, /// Android стер зняте чи людина передумала.
    Erased(bool) }
static BOX: Mutex<Vec<In>> = Mutex::new(vec![]);
pub static CTX: OnceLock<egui::Context> = OnceLock::new();
pub fn ctx() -> egui::Context { CTX.get().cloned().unwrap_or_default() }
pub fn take() -> Vec<In> { std::mem::take(&mut *BOX.lock().unwrap()) }
#[allow(dead_code)]
fn tell(m: In) { BOX.lock().unwrap().push(m); if let Some(c) = CTX.get() { c.request_repaint(); } }
/// Ліворуч, угорі, праворуч, унизу; у пікселях екрана.
static INSETS: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];
pub fn insets(ctx: &egui::Context) -> [f32; 4] { let k = ctx.pixels_per_point(); std::array::from_fn(|i| INSETS[i].load(SeqCst) as f32 / k) }
/// Коли вікно востаннє сховалось.
pub static AWAY: Mutex<Option<std::time::Instant>> = Mutex::new(None);
static LIGHT: AtomicBool = AtomicBool::new(false);
/// Чи світла тема в самому телефоні.
pub fn day() -> bool { LIGHT.load(SeqCst) }

#[cfg(not(target_os = "android"))]
mod sys {
    use super::*;
    pub fn pretend() {
        if let Ok(s) = std::env::var("KHORT_INSETS") { for (i, v) in s.split(' ').take(4).enumerate() { INSETS[i].store(v.parse().unwrap_or(0), SeqCst); } }
        if let Ok(s) = std::env::var("KHORT_SHARE") { tell(In::Files(s.split(':').map(PathBuf::from).collect(), true)); }
    }
    pub fn pick(_: bool) { if let Ok(s) = std::env::var("KHORT_PICK") { tell(In::Files(s.split(':').map(PathBuf::from).collect(), false)); } }
    pub fn ask(_: i32, _: &str, _: &str, _: &str, _: bool) -> bool { false }
    pub fn camera() { if let Some(s) = std::env::var_os("KHORT_CODE").and_then(|p| std::fs::read_to_string(p).ok()) { tell(In::Code(s, true)); } }
    pub fn nfc() -> String { std::env::var("KHORT_NFC").unwrap_or_else(|_| "no".into()) }
    pub fn nfc_on() {}
    pub fn bt() -> String { std::env::var("KHORT_BT").unwrap_or_else(|_| "no".into()) }
    pub fn bt_on() {}
    pub fn shy() -> bool { std::env::var_os("KHORT_SHY").is_some() }
    pub fn hunt(_: bool) {}
    /// Замість камери: усе, що є в папці KHORT_SHOTS.
    pub fn shoot() {}
    pub fn shots() -> Vec<(i64, PathBuf)> { std::env::var_os("KHORT_SHOTS").and_then(|d| std::fs::read_dir(d).ok()).map(|d| d.flatten().map(|e| (std::os::unix::fs::DirEntryExt::ino(&e) as i64, e.path())).collect()).unwrap_or_default() }
    pub fn erase(v: &[i64]) { for (i, p) in shots() { if v.contains(&i) { let _ = std::fs::remove_file(p); } } tell(In::Erased(true)); }
    pub fn secret(_: bool) {}
    pub fn notes() -> bool { std::env::var_os("KHORT_NOTES").is_none() }
    pub fn notes_on() {}
    pub fn reader(_: bool) {}
    pub fn card(s: &str) { if let (Some(p), false) = (std::env::var_os("KHORT_CARD"), s.is_empty()) { let _ = std::fs::write(p, s); } }
    pub fn net() -> String { std::env::var("KHORT_NET").unwrap_or_default() }
    pub fn bars(_: bool) {}
    pub fn hide() {}
    pub fn downloads() {}
    pub fn open(p: &Path) { println!("{}", p.display()); }
    pub fn browse(u: &str) { println!("{u}"); }
}

#[cfg(target_os = "android")]
mod sys {
    use super::*;
    use crate::*;
    use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
    use jni::sys::{jboolean, jint, jstring};
    use jni::{JNIEnv, JavaVM};
    use winit::platform::android::activity::AndroidApp;

    static APP: OnceLock<AndroidApp> = OnceLock::new();
    static SHARED: OnceLock<Arc<Shared>> = OnceLock::new();
    static ENGINE: OnceLock<Arc<Engine>> = OnceLock::new();
    static SEEN: AtomicBool = AtomicBool::new(true);

    fn call<T>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Option<T> {
        let app = APP.get()?;
        // SAFETY: обидва вказівники живуть стільки ж, скільки програма.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
        let act = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let mut env = vm.attach_current_thread().ok()?;
        let r = f(&mut env, &act);
        if let Err(e) = &r { log::error!("{e}"); let _ = env.exception_describe(); let _ = env.exception_clear(); }
        r.ok()
    }
    fn simple(n: &str) { call(|e, a| e.call_method(a, n, "()V", &[]).map(|_| ())); }
    fn flag(n: &str, v: bool) { call(|e, a| e.call_method(a, n, "(Z)V", &[JValue::Bool(v as jboolean)]).map(|_| ())); }
    fn word(n: &str) -> Option<String> { call(|e, a| { let s: JString = e.call_method(a, n, "()Ljava/lang/String;", &[])?.l()?.into(); if s.is_null() { return Ok(None); } let v: String = e.get_string(&s)?.into(); Ok(Some(v)) }).flatten() }
    fn give(n: &str, s: &str) { call(|e, a| { let s = e.new_string(s)?; e.call_method(a, n, "(Ljava/lang/String;)V", &[JValue::Object(&s)]).map(|_| ()) }); }
    pub fn pick(photo: bool) { flag("pick", photo); }
    /// «wifi», «vpn», «none» або «other».
    pub fn net() -> String { cached("net") }
    fn cached(n: &'static str) -> String {
        static C: Mutex<Vec<(&'static str, std::time::Instant, String)>> = Mutex::new(vec![]);
        if let Some(x) = C.lock().unwrap().iter().find(|x| x.0 == n && x.1.elapsed().as_secs() < 2) { return x.2.clone(); }
        let v = word(n).unwrap_or_default();
        let mut g = C.lock().unwrap();
        g.retain(|x| x.0 != n);
        g.push((n, std::time::Instant::now(), v.clone()));
        v
    }
    /// «no», «off», «read» або «on».
    pub fn nfc() -> String { cached("nfc") }
    pub fn nfc_on() { simple("nfcOn"); }
    /// «no», «ask», «off», «place» або «on».
    pub fn bt() -> String { cached("btState") }
    pub fn bt_on() { simple("btOn"); }
    pub fn shy() -> bool { AIR.get().is_some_and(|a| a.shy()) }
    /// Людина чекає на пошук: слухаємо швидше.
    pub fn hunt(on: bool) { if let Some(a) = AIR.get() { a.fast.store(on, SeqCst); } }
    static AIR: OnceLock<Arc<Air>> = OnceLock::new();
    use khort_core::air::{Air, Pipe, Radio};
    struct Bt;
    struct Ear(i32, Vec<u8>);
    struct Mouth(i32);
    impl std::io::Read for Ear {
        fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
            if self.1.is_empty() {
                let n = self.0;
                self.1 = call(|e, a| { let o = e.call_method(a, "btRead", "(I)[B", &[JValue::Int(n)])?.l()?; if o.is_null() { return Ok(vec![]); } e.convert_byte_array(JByteArray::from(o)) }).unwrap_or_default();
            }
            let k = b.len().min(self.1.len());
            b[..k].copy_from_slice(&self.1[..k]);
            self.1.drain(..k);
            Ok(k)
        }
    }
    impl std::io::Write for Mouth {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let n = self.0;
            if call(|e, a| { let v = e.byte_array_from_slice(b)?; e.call_method(a, "btWrite", "(I[B)Z", &[JValue::Int(n), JValue::Object(&v)])?.z() }) == Some(true) { Ok(b.len()) } else { Err(std::io::ErrorKind::BrokenPipe.into()) }
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    impl Radio for Bt {
        fn ready(&self) -> bool { bt() == "on" }
        fn scan(&self, fast: Option<bool>) { let m = match fast { None => 0, Some(false) => 1, Some(true) => 2 }; call(|e, a| e.call_method(a, "btScan", "(I)V", &[JValue::Int(m)]).map(|_| ())); }
        fn say(&self, d: &[u8]) { call(|e, a| { let v = e.byte_array_from_slice(d)?; e.call_method(a, "btSay", "([B)V", &[JValue::Object(&v)]).map(|_| ()) }); }
        fn dial(&self, mac: u64) -> Option<Pipe> {
            let m = mac.to_be_bytes()[2..].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
            let n = call(|e, a| { let s = e.new_string(&m)?; e.call_method(a, "btDial", "(Ljava/lang/String;)I", &[JValue::Object(&s)])?.i() }).filter(|n| *n != 0)?;
            let k = n.abs();
            Some(Pipe { r: Box::new(Ear(k, vec![])), w: Box::new(Mouth(k)), close: Box::new(move || { call(|e, a| e.call_method(a, "btHang", "(I)V", &[JValue::Int(k)]).map(|_| ())); }), both: n > 0 })
        }
        fn spot(&self, s: &str, p: &str) -> bool { call(|e, a| { let (s, p) = (e.new_string(s)?, e.new_string(p)?); e.call_method(a, "spot", "(Ljava/lang/String;Ljava/lang/String;)Z", &[JValue::Object(&s), JValue::Object(&p)])?.z() }).unwrap_or(false) }
        fn unspot(&self) { simple("unspot"); }
        fn join(&self, s: &str, p: &str) -> Vec<std::net::IpAddr> { call(|e, a| { let (s, p) = (e.new_string(s)?, e.new_string(p)?); let r: JString = e.call_method(a, "join", "(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;", &[JValue::Object(&s), JValue::Object(&p)])?.l()?.into(); let t: String = e.get_string(&r)?.into(); Ok(t) }).and_then(|t| t.parse().ok()).into_iter().collect() }
        fn leave(&self) { simple("leave"); }
    }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_Air_heard(e: JNIEnv, _: JClass, v: JByteArray) { if let (Some(a), Ok(v)) = (AIR.get(), e.convert_byte_array(v)) { a.heard(&v); } }
    /// Шифрування файлів khort ключем, який тримає сам Android.
    fn vault(seal: bool, b: &[u8]) -> Option<Vec<u8>> {
        call(|e, a| { let v = e.byte_array_from_slice(b)?; let o = e.call_method(a, "vault", "(Z[B)[B", &[JValue::Bool(seal as jboolean), JValue::Object(&v)])?.l()?; if o.is_null() { return Ok(None); } e.convert_byte_array(JByteArray::from(o)).map(Some) }).flatten()
    }
    /// Сховище телефона інколи відповідає не з першого разу.
    fn retry(seal: bool, b: &[u8]) -> Option<Vec<u8>> { (0..5).find_map(|i| { if i > 0 { std::thread::sleep(std::time::Duration::from_millis(150 * i)); } vault(seal, b) }) }
    /// Відповідь прийде як `In::Free`.
    pub fn unlock(why: &str) { give("unlock", why); }
    pub fn secret(on: bool) { flag("secret", on); }
    pub fn policy() -> bool { call(|e, a| e.call_method(a, "policy", "()Z", &[])?.z()) == Some(true) }
    pub fn notify_chat(title: &str, text: &str, id: khort_core::DeviceId) { call(|e, a| { let (t, x, i) = (e.new_string(title)?, e.new_string(text)?, e.new_string(id.to_string())?); e.call_method(a, "tellChat", "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V", &[JValue::Object(&t), JValue::Object(&x), JValue::Object(&i)]).map(|_| ()) }); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_unlocked(_: JNIEnv, _: JClass, n: jint) { tell(In::Free(n)); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_chat(mut e: JNIEnv, _: JClass, s: JString) { let s = text(&mut e, &s); if let Some(i) = khort_core::DeviceId::parse(&s) { tell(In::Chat(i)); } }
    /// Відкрити звичайну камеру телефона. Не вийшло: прийде `In::NoShoot`.
    pub fn shoot() { simple("shoot"); }
    /// Що камера зняла відтоді: номер у галереї й шлях.
    pub fn shots() -> Vec<(i64, PathBuf)> { word("shots").unwrap_or_default().lines().filter_map(|l| { let (i, p) = l.split_once('\t')?; Some((i.parse().ok()?, PathBuf::from(p))) }).collect() }
    /// Відповідь прийде як `In::Erased`.
    pub fn erase(v: &[i64]) { give("erase", &v.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(" ")); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_noShoot(_: JNIEnv, _: JClass) { tell(In::NoShoot); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_erased(_: JNIEnv, _: JClass, ok: jboolean) { tell(In::Erased(ok != 0)); }
    pub fn notes() -> bool { cached("notes") != "off" }
    pub fn notes_on() { simple("notesOn"); }
    pub fn reader(on: bool) { flag("reader", on); }
    pub fn card(s: &str) { give("card", s); }
    pub fn camera() { simple("camera"); }
    pub fn bars(light: bool) { flag("bars", light); }
    pub fn hide() { simple("hide"); }
    pub fn downloads() { simple("downloads"); }
    pub fn busy(on: bool) { flag("busy", on); }
    pub fn open(p: &Path) { give("open", &p.to_string_lossy()); }
    pub fn browse(u: &str) { give("browse", u); }
    /// Завантажити у файл. Код відповіді сервера або 0.
    pub fn pull(url: &str, to: &Path, max: u64) -> u32 { call(|e, a| { let (u, t) = (e.new_string(url)?, e.new_string(to.to_string_lossy())?); e.call_method(a, "pull", "(Ljava/lang/String;Ljava/lang/String;J)I", &[JValue::Object(&u), JValue::Object(&t), JValue::Long(max as i64)])?.i() }).map_or(0, |c| c.max(0) as u32) }
    /// Показати вікно встановлення самої системи для `update/khort.apk`.
    pub fn install() -> bool { call(|e, a| e.call_method(a, "install", "()Z", &[])?.z()).unwrap_or(false) }
    pub fn clip_set(s: &str) { give("clipSet", s); }
    pub fn clip_get() -> Option<String> { word("clipGet").filter(|s| !s.is_empty()) }
    pub fn ask(tag: i32, title: &str, value: &str, ok: &str, many: bool) -> bool {
        call(|e, a| { let (t, v, o) = (e.new_string(title)?, e.new_string(value)?, e.new_string(ok)?); e.call_method(a, "ask", "(ILjava/lang/String;Ljava/lang/String;Ljava/lang/String;Z)V", &[JValue::Int(tag), JValue::Object(&t), JValue::Object(&v), JValue::Object(&o), JValue::Bool(many as jboolean)]).map(|_| ()) }).is_some()
    }
    pub fn notify(title: &str, text: &str) { call(|e, a| { let (t, x) = (e.new_string(title)?, e.new_string(text)?); e.call_method(a, "tell", "(Ljava/lang/String;Ljava/lang/String;)V", &[JValue::Object(&t), JValue::Object(&x)]).map(|_| ()) }); }
    /// Нові файли мають одразу з'явитися в галереї.
    pub fn scan(v: &[PathBuf]) { for p in v { give("scan", &p.to_string_lossy()); } }
    pub fn offset() -> i64 { static O: AtomicI32 = AtomicI32::new(i32::MIN); if O.load(SeqCst) == i32::MIN { O.store(word("offset").and_then(|s| s.parse().ok()).unwrap_or(0), SeqCst); } O.load(SeqCst) as i64 }

    #[no_mangle]
    fn android_main(app: AndroidApp) {
        android_logger::init_once(android_logger::Config::default().with_tag("khort").with_max_level(log::LevelFilter::Info));
        std::panic::set_hook(Box::new(|i| log::error!("{i}")));
        let Some(home) = app.internal_data_path() else { return };
        std::env::set_var("HOME", &home);
        let _ = APP.set(app.clone());
        if let Some(l) = word("lang") { std::env::set_var("LANG", l); }
        let dir = home.join("khort");
        let _ = std::fs::create_dir_all(&dir);
        let name = word("model").unwrap_or_else(|| "Android".into());
        let dest = word("dest").map(PathBuf::from).unwrap_or_else(|| home.join("files"));
        khort_core::discovery::set_me("phone");
        khort_core::discovery::set_kinds(|| khort_core::addresses().into_iter().map(|(n, a)| (a, if n.starts_with("tun") || n.starts_with("ppp") { khort_core::discovery::Kind::Vpn } else if n.starts_with("eth") || n.starts_with("rndis") || n.starts_with("usb") { khort_core::discovery::Kind::Lan } else { khort_core::discovery::Kind::Wifi })).collect());
        let air = Air::new(Box::new(Bt));
        khort_core::vault::set(khort_core::vault::Vault { seal: |b| retry(true, b), open: |b| retry(false, b) });
        let start = || Engine::start(&dir, &name, dest.clone(), Box::new(khort_core::air::Phone(air.clone())));
        let e = match start() {
            Ok(e) => e,
            // Android загубив ключ: прочитати старе вже неможливо. Починаємо з чистого аркуша, інакше khort не відкриється ніколи.
            Err(x) if x.kind() == std::io::ErrorKind::PermissionDenied => {
                log::error!("{x}");
                let _ = std::fs::remove_dir_all(home.join("khort-lost"));
                let _ = std::fs::rename(&dir, home.join("khort-lost"));
                let _ = std::fs::create_dir_all(&dir);
                match start() { Ok(e) => e, Err(x) => { log::error!("{x}"); return; } }
            }
            Err(x) => { log::error!("{x}"); return; }
        };
        let mut s = e.settings();
        s.dest = dest;
        s.ready = true;
        // «Нові фото самі» замінило «Зняти для ПК».
        s.auto_to.clear();
        lang::set(&s.lang);
        e.set(s);
        let sh = Arc::new(Shared::default());
        sh.visible.store(SEEN.load(SeqCst), SeqCst);
        let _ = SHARED.set(sh.clone());
        let _ = ENGINE.set(e.clone());
        let _ = AIR.set(air.clone());
        air.attach(&e);
        simple("wifi");
        { let (e, s) = (e.clone(), sh.clone()); std::thread::spawn(move || background(e, s, dir)); }
        if crate::update::enabled() { crate::update::tidy(); let (e, s) = (e.clone(), sh.clone()); std::thread::spawn(move || crate::updater(e, s, false)); }
        let opt = eframe::NativeOptions { android_app: Some(app), renderer: eframe::Renderer::Glow, ..Default::default() };
        let (e2, s2) = (e.clone(), sh.clone());
        let r = eframe::run_native("khort", opt, Box::new(move |cc| {
            let _ = CTX.set(cc.egui_ctx.clone());
            *s2.ctx.lock().unwrap() = Some(cc.egui_ctx.clone());
            let w = s2.clone();
            e2.on_wake(Box::new(move || w.repaint()));
            Ok(Box::new(ui::App::new(cc, e2, s2, false)))
        }));
        if let Err(x) = r { log::error!("{x}"); }
        e.shutdown();
        // Другого вікна в тому самому процесі winit створити не вміє.
        std::process::exit(0);
    }
    fn text(e: &mut JNIEnv, s: &JString) -> String { e.get_string(s).map(Into::into).unwrap_or_default() }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_files(mut e: JNIEnv, _: JClass, v: JString, out: jboolean) { let v = text(&mut e, &v); tell(In::Files(v.split('\n').filter(|s| !s.is_empty()).map(PathBuf::from).collect(), out != 0)); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_coming(_: JNIEnv, _: JClass, on: jboolean) { tell(In::Coming(on != 0)); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_shared(mut e: JNIEnv, _: JClass, s: JString) { let s = text(&mut e, &s); tell(In::Shared(s)); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_typed(mut e: JNIEnv, _: JClass, tag: jint, s: JString) { let s = text(&mut e, &s); tell(In::Typed(tag, s)); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_note(mut e: JNIEnv, _: JClass, s: JString) { let s = text(&mut e, &s); tell(In::Note(s)); }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_insets(_: JNIEnv, _: JClass, l: jint, t: jint, r: jint, b: jint) { for (i, v) in [l, t, r, b].into_iter().enumerate() { INSETS[i].store(v, SeqCst); } if let Some(c) = CTX.get() { c.request_repaint(); } }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_day(_: JNIEnv, _: JClass, on: jboolean) { LIGHT.store(on != 0, SeqCst); if let Some(c) = CTX.get() { c.request_repaint(); } }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_seen(_: JNIEnv, _: JClass, on: jboolean) { SEEN.store(on != 0, SeqCst); if let Some(a) = AIR.get() { a.awake.store(on != 0, SeqCst); } if let Some(s) = SHARED.get() { s.visible.store(on != 0, SeqCst); } if on == 0 { *AWAY.lock().unwrap() = Some(std::time::Instant::now()); } if let Some(c) = CTX.get() { c.request_repaint(); } }
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_link(mut e: JNIEnv, _: JClass, s: JString, sure: jboolean) { let s = text(&mut e, &s); tell(In::Code(s, sure != 0)); }
    /// Телефон під'єднався до іншої мережі або втратив її.
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_MainActivity_moved(_: JNIEnv, _: JClass) { if let Some(e) = ENGINE.get() { let e = e.clone(); std::thread::spawn(move || e.renew()); } }
    /// Кадр камери: яскравість кожної точки. Повертає текст коду khort, якщо він у кадрі.
    #[no_mangle]
    extern "system" fn Java_dev_bygato_khort_Camera_look(e: JNIEnv, _: JClass, y: JByteArray, w: jint, h: jint) -> jstring {
        let r = e.convert_byte_array(y).ok().and_then(|b| read_code(&b, w as usize, h as usize));
        match r { Some(t) => { let j = e.new_string(&t).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut()); tell(In::Code(t, true)); j } None => std::ptr::null_mut() }
    }
}
#[allow(unused_imports)]
pub use sys::*;
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn read_code(b: &[u8], w: usize, h: usize) -> Option<String> {
    if w == 0 || h == 0 || b.len() < w * h { return None; }
    let mut p = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| b[y * w + x]);
    p.detect_grids().into_iter().find_map(|g| g.decode().ok().map(|x| x.1).filter(|t| t.starts_with("khort://")))
}
#[cfg(test)]
mod tests {
    /// Намальований код читається назад, навіть якщо камера бачить його на темному тлі.
    #[test]
    fn code_reads_back() {
        let s = format!("khort://add?i={}&a=192.168.1.21:53318,10.0.0.4:53318", "ab".repeat(32));
        let q = qrcodegen::QrCode::encode_text(&s, qrcodegen::QrCodeEcc::Low).unwrap();
        let (z, m) = (6, 40);
        let w = q.size() as usize * z + m * 2;
        let mut b = vec![40u8; w * w];
        for y in 0..w { for x in 0..w { if x > 16 && y > 16 && x < w - 16 && y < w - 16 { b[y * w + x] = 235; } let (i, j) = ((x as i32 - m as i32).div_euclid(z as i32), (y as i32 - m as i32).div_euclid(z as i32)); if q.get_module(i, j) { b[y * w + x] = 25; } } }
        assert_eq!(super::read_code(&b, w, w).as_deref(), Some(s.as_str()));
        assert!(super::read_code(&[], 5, 5).is_none());
    }
}
