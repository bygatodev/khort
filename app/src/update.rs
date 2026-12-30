//! Оновлення через GitHub. У Windows програма бере з останнього релізу невеликий файл `khort-setup.sig`, де записано версію,
//! розмір і відбиток інсталятора. Файл підписаний: підмінений інсталятор не запуститься, навіть якщо хтось отримає доступ до GitHub.
//! У Linux та Android те саме робить `khort-files.sig`: один підписаний список усіх файлів випуску.
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Адреса й ключ для перевірки в тестовій збірці задаються змінними під час компіляції.
const BASE: &str = match option_env!("KHORT_TEST_BASE") { Some(b) => b, None => "https://github.com/bygatodev/khort/releases" };
const KEY: &str = match option_env!("KHORT_TEST_KEY") { Some(k) => k, None => include_str!("../../assets/update.pub").trim_ascii() };
/// Відкритий ключ автора: `assets/update.pub`. Таємний є лише в автора. Без ключа оновлення вимкнені.
/// Пробна збірка не оновлюється: інакше вона замінила б себе випущеною.
/// На Mac нові версії ставить людина.
pub fn enabled() -> bool { cfg!(any(windows, target_os = "linux", target_os = "android", test)) && !KEY.is_empty() && option_env!("KHORT_TRIAL").is_none() }
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, PartialEq)]
pub struct Info { pub version: String, /// Який файл брати. Порожньо: khort поставлено незвично, оновити його може лише людина.
    file: String, size: u64, sha: Vec<u8>, uk: Vec<String>, en: Vec<String> }
impl Info {
    /// Що нового, мовою інтерфейсу.
    /// Чи вміємо поставити самі.
    pub fn ours(&self) -> bool { !self.file.is_empty() }
    pub fn notes(&self) -> &[String] { if crate::lang::english() { &self.en } else { &self.uk } }
}
#[derive(Clone, PartialEq)]
pub enum State { Idle, Checking, Latest, Ready, Loading(f32), Failed(&'static str) }

fn hex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() { return None; }
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()).collect()
}
fn number(v: &str) -> Option<[u32; 3]> {
    let n: Vec<u32> = v.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    n.try_into().ok()
}
/// Чи можна оновитись, нічого не питаючи в людини.
pub fn quiet() -> bool {
    #[cfg(windows)]
    { true }
    #[cfg(target_os = "android")]
    { false }
    #[cfg(not(any(windows, target_os = "android")))]
    { matches!(how(), How::Image(_) | How::Local) }
}
/// Файл випуску для цього пристрою.
fn wanted() -> String {
    #[cfg(windows)]
    { "khort-setup.exe".into() }
    #[cfg(target_os = "android")]
    { "khort-android.apk".into() }
    #[cfg(not(any(windows, target_os = "android")))]
    { let a = std::env::consts::ARCH; match how() { How::Image(_) => format!("khort-{a}.AppImage"), How::Deb => format!("khort_{}.deb", if a == "aarch64" { "arm64" } else { "amd64" }), How::Local => format!("khort-linux-{a}.tar.gz"), How::Other => String::new() } }
}
const SIG: &str = if cfg!(windows) { "khort-setup.sig" } else { "khort-files.sig" };
/// Підписана частина тексту. Без правильного підпису повертає нічого.
fn signed_part(raw: &str, key: &str) -> Option<String> {
    let raw = raw.trim().replace('\r', "");
    let at = raw.rfind("\nsig ")? + 1;
    let (body, sig) = (&raw[..at], raw[at + 4..].trim());
    // У файлі може бути два ключі: основний і запасний.
    let sig = ed25519_compact::Signature::from_slice(&hex(sig)?).ok()?;
    if !key.split_whitespace().filter_map(|k| ed25519_compact::PublicKey::from_slice(&hex(k)?).ok()).any(|k| k.verify(body, &sig).is_ok()) { return None; }
    Some(body.into())
}
/// Список усіх файлів випуску. want: назва потрібного; порожня, коли поставити самі не вміємо.
fn parse_files(raw: &str, key: &str, want: &str) -> Option<Info> {
    let body = signed_part(raw, key)?;
    let mut it = body.lines();
    if it.next()? != "release 1" || it.next()? != "app khort" { return None; }
    let mut i = Info { version: String::new(), file: String::new(), size: 0, sha: vec![], uk: vec![], en: vec![] };
    for l in it {
        let Some((k, v)) = l.split_once(' ') else { continue };
        match k {
            "version" => { number(v)?; i.version = v.into(); }
            "file" => {
                let w: Vec<&str> = v.split(' ').collect();
                let [name, size, sha] = w[..] else { return None };
                if name != want { continue; }
                // Той самий файл двічі: опис зіпсований.
                if i.ours() { return None; }
                (i.file, i.size, i.sha) = (name.into(), size.parse().ok()?, hex(sha)?);
            }
            "new" => if let Some(v) = v.strip_prefix("uk ") { i.uk.push(v.into()) } else if let Some(v) = v.strip_prefix("en ") { i.en.push(v.into()) },
            _ => {}
        }
    }
    let ok = if want.is_empty() { !i.ours() } else { i.ours() && i.sha.len() == 32 && (1..400 << 20).contains(&i.size) };
    (!i.version.is_empty() && ok).then_some(i)
}
/// Розбирає опис версії для Windows.
fn parse(raw: &str, key: &str) -> Option<Info> {
    let body = signed_part(raw, key)?;
    let mut it = body.lines();
    if it.next()? != "khort-update 1" { return None; }
    let mut i = Info { version: String::new(), file: "khort-setup.exe".into(), size: 0, sha: vec![], uk: vec![], en: vec![] };
    for l in it {
        let Some((k, v)) = l.split_once(' ') else { continue };
        match k {
            "version" => { number(v)?; i.version = v.into(); }
            "size" => i.size = v.parse().ok()?,
            "sha256" => i.sha = hex(v)?,
            "uk" => i.uk.push(v.into()),
            "en" => i.en.push(v.into()),
            _ => {}
        }
    }
    (!i.version.is_empty() && i.sha.len() == 32 && (1..400 << 20).contains(&i.size)).then_some(i)
}
/// Лише новіша за цю: старішу не підсунути, навіть підписану.
fn read(raw: &str) -> Option<Info> { if cfg!(windows) { parse(raw, KEY) } else { parse_files(raw, KEY, &wanted()) } }
pub fn newer(raw: &str) -> Option<Info> { read(raw).filter(|i| number(&i.version) > number(VERSION)) }

/// Питає GitHub. `None` - встановлено найновішу версію.
pub fn check() -> Result<Option<Info>, &'static str> {
    let mut b = vec![];
    match get(&format!("{BASE}/latest/download/{SIG}"), 64 << 10, &mut b, &mut |_| {}) {
        Ok(()) => {}
        // Релізу або підпису ще немає.
        Err(404) => return Ok(None),
        Err(_) => return Err("Немає зв'язку з GitHub"),
    }
    let raw = String::from_utf8(b).map_err(|_| "Оновлення має неправильний підпис")?;
    read(&raw).ok_or("Оновлення має неправильний підпис")?;
    Ok(newer(&raw))
}

/// У спільній теці /tmp назву міг би зайняти хтось інший, тож поза Windows беремо власну.
fn dir() -> PathBuf {
    #[cfg(windows)]
    { std::env::temp_dir().join("khort-update") }
    #[cfg(target_os = "android")]
    { PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("update") }
    #[cfg(not(any(windows, target_os = "android")))]
    { std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".cache"))).unwrap_or_else(crate::data_dir).join("khort-update") }
}
/// Прибирає інсталятор попереднього оновлення.
pub fn tidy() { let _ = std::fs::remove_dir_all(dir()); }

/// Завантажує інсталятор і перевіряє його. `step` отримує частку від 0 до 1.
pub fn fetch(i: &Info, mut step: impl FnMut(f32)) -> Result<PathBuf, &'static str> {
    const DISK: &str = "Не вдалося зберегти оновлення на диск";
    tidy();
    std::fs::create_dir_all(dir()).map_err(|_| DISK)?;
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; std::fs::set_permissions(dir(), std::fs::Permissions::from_mode(0o700)).map_err(|_| DISK)?; }
    let path = dir().join(&i.file);
    let mut w = Hashed { f: std::fs::File::create(&path).map_err(|_| DISK)?, h: Sha256::new(), n: 0 };
    let res = get(&format!("{BASE}/download/v{}/{}", i.version, i.file), i.size, &mut w, &mut |n| step(n as f32 / i.size as f32));
    let ok = w.f.sync_all().is_ok() && w.n == i.size && w.h.finalize().as_slice() == i.sha;
    if res.is_ok() && ok { return Ok(path); }
    tidy();
    Err(if res.is_err() { "Не вдалося завантажити оновлення" } else { "Завантажений файл пошкоджений, його видалено" })
}
struct Hashed { f: std::fs::File, h: Sha256, n: u64 }
impl Write for Hashed {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.f.write_all(b)?;
        self.h.update(b);
        self.n += b.len() as u64;
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> { self.f.flush() }
}
/// Android: далі питає сама система, вона ж звіряє, що підпис APK той самий. Програму вона закриє сама.
#[cfg(target_os = "android")]
pub fn launch(file: &Path, _: bool) -> bool { let to = file.with_file_name("khort.apk"); std::fs::rename(file, &to).is_ok() && crate::droid::install() }
/// Linux: замінити програму й запустити нову, коли ця закриється.
#[cfg(not(any(windows, target_os = "android")))]
pub fn launch(file: &Path, quiet: bool) -> bool {
    if !put_in(file) { return false; }
    let at = match how() { How::Image(p) => p, How::Deb => "/usr/bin/khort".into(), _ => match std::env::var_os("HOME") { Some(h) => PathBuf::from(h).join(".local/bin/khort"), None => return true } };
    let mut c = std::process::Command::new("sh");
    c.args(["-c", "n=0; while kill -0 \"$1\" 2>/dev/null && [ $n -lt 150 ]; do sleep 0.2; n=$((n+1)); done; shift; exec \"$@\"", "khort"]).arg(std::process::id().to_string()).arg(at);
    if quiet { c.arg("--tray"); }
    // Старий AppImage розмонтується: новому його змінні не потрібні.
    for v in ["APPIMAGE", "APPDIR", "ARGV0", "OWD", "KHORT_HIDDEN"] { c.env_remove(v); }
    c.current_dir("/").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    c.spawn().is_ok()
}
/// Запускає інсталятор. Він дочекається, поки програма закриється, оновить її та запустить знову.
/// quiet: після оновлення лишитися біля годинника.
#[cfg(windows)]
pub fn launch(setup: &Path, quiet: bool) -> bool {
    let mut c = std::process::Command::new(setup);
    c.arg("--update").arg(std::process::id().to_string());
    if quiet { c.arg("--tray"); }
    c.spawn().is_ok()
}

/// Завантаження засобами самої Windows: вони знають про проксі та сертифікати. Помилка - код відповіді або 0.
#[cfg(windows)]
fn get(url: &str, max: u64, out: &mut dyn Write, step: &mut dyn FnMut(u64)) -> Result<(), u32> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Networking::WinHttp::*;
    struct H(*mut core::ffi::c_void);
    impl Drop for H { fn drop(&mut self) { if !self.0.is_null() { unsafe { let _ = WinHttpCloseHandle(self.0); } } } }
    let open = |h: *mut core::ffi::c_void| if h.is_null() { Err(0u32) } else { Ok(H(h)) };
    let (tls, rest) = url.strip_prefix("https://").map(|r| (true, r)).or_else(|| Some((false, url.strip_prefix("http://")?))).ok_or(0u32)?;
    let (host, path) = rest.split_once('/').ok_or(0u32)?;
    let (host, port) = host.split_once(':').map_or((host, if tls { 443 } else { 80 }), |(h, p)| (h, p.parse().unwrap_or(80)));
    unsafe {
        let s = open(WinHttpOpen(&HSTRING::from(format!("khort/{VERSION}")), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0))
            .or_else(|_| open(WinHttpOpen(&HSTRING::from(format!("khort/{VERSION}")), WINHTTP_ACCESS_TYPE_DEFAULT_PROXY, PCWSTR::null(), PCWSTR::null(), 0)))?;
        let _ = WinHttpSetTimeouts(s.0, 10_000, 10_000, 15_000, 30_000);
        let c = open(WinHttpConnect(s.0, &HSTRING::from(host), port, 0))?;
        let r = open(WinHttpOpenRequest(c.0, w!("GET"), &HSTRING::from(format!("/{path}")), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), if tls { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) }))?;
        WinHttpSendRequest(r.0, None, None, 0, 0, 0).map_err(|_| 0u32)?;
        WinHttpReceiveResponse(r.0, std::ptr::null_mut()).map_err(|_| 0u32)?;
        let (mut code, mut n) = (0u32, 4u32);
        WinHttpQueryHeaders(r.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut code as *mut _ as *mut _), &mut n, std::ptr::null_mut()).map_err(|_| 0u32)?;
        if code != 200 { return Err(code); }
        let (mut buf, mut total) = (vec![0u8; 128 << 10], 0u64);
        loop {
            let mut n = 0;
            WinHttpReadData(r.0, buf.as_mut_ptr() as *mut _, buf.len() as u32, &mut n).map_err(|_| 0u32)?;
            if n == 0 { return Ok(()); }
            total += n as u64;
            // Більше, ніж обіцяно, не беремо.
            if total > max { return Err(0); }
            out.write_all(&buf[..n as usize]).map_err(|_| 0u32)?;
            step(total);
        }
    }
}
/// Linux: власний HTTPS, бо curl є не всюди.
#[cfg(not(any(windows, target_os = "android")))]
#[allow(deprecated)]
fn get(url: &str, max: u64, out: &mut dyn Write, step: &mut dyn FnMut(u64)) -> Result<(), u32> {
    use std::{io::Read, time::Duration};
    let a: ureq::Agent = ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(15))).timeout_recv_response(Some(Duration::from_secs(30))).timeout_global(Some(Duration::from_secs(1800))).https_only(BASE.starts_with("https://")).user_agent(format!("khort/{VERSION}")).tls_config(ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider())).build()).build().into();
    let mut r = a.get(url).call().map_err(|e| if let ureq::Error::StatusCode(c) = e { c as u32 } else { 0 })?;
    let (mut b, mut buf, mut total) = (r.body_mut().as_reader(), vec![0; 128 << 10], 0u64);
    loop {
        let n = b.read(&mut buf).map_err(|_| 0u32)?;
        if n == 0 { return Ok(()); }
        total += n as u64;
        if total > max { return Err(0); }
        out.write_all(&buf[..n]).map_err(|_| 0u32)?;
        step(total);
    }
}
/// Android: завантажує сама система, вона знає про сертифікати й проксі.
#[cfg(target_os = "android")]
fn get(url: &str, max: u64, out: &mut dyn Write, step: &mut dyn FnMut(u64)) -> Result<(), u32> {
    let p = dir().join("part");
    std::fs::create_dir_all(dir()).map_err(|_| 0u32)?;
    let (u, q) = (url.to_string(), p.clone());
    let t = std::thread::spawn(move || crate::droid::pull(&u, &q, max));
    while !t.is_finished() { std::thread::sleep(std::time::Duration::from_millis(200)); if let Ok(m) = std::fs::metadata(&p) { step(m.len()); } }
    let c = t.join().unwrap_or(0);
    let b = if c == 200 { std::fs::read(&p).map_err(|_| 0u32) } else { Err(c) };
    let _ = std::fs::remove_file(&p);
    let b = b?;
    if b.len() as u64 > max { return Err(0); }
    out.write_all(&b).map_err(|_| 0)
}

/// Як khort стоїть у цьому Linux: від цього залежить, який файл брати й куди його класти.
#[cfg(not(any(windows, target_os = "android")))]
#[derive(Clone, PartialEq, Debug)]
enum How { Image(PathBuf), Deb, Local, Other }
#[cfg(not(any(windows, target_os = "android")))]
fn how() -> How {
    static H: std::sync::OnceLock<How> = std::sync::OnceLock::new();
    H.get_or_init(|| {
        let v = |n: &str| std::env::var_os(n).map(PathBuf::from);
        let Ok(exe) = std::env::current_exe() else { return How::Other };
        stands(&exe, v("APPIMAGE"), v("APPDIR"), v("HOME"), Path::new("/var/lib/dpkg/info/khort.list").exists())
    }).clone()
}
#[cfg(not(any(windows, target_os = "android")))]
fn stands(exe: &Path, image: Option<PathBuf>, mounted: Option<PathBuf>, home: Option<PathBuf>, deb: bool) -> How {
    // Ці змінні могла лишити у спадок чужа програма-AppImage, з якої нас запущено: тоді ми замінили б її, а не себе.
    if let (Some(i), Some(d)) = (image, mounted) { if d.components().count() > 1 && exe.starts_with(&d) && i.is_absolute() { return How::Image(i); } }
    if deb && exe == Path::new("/usr/bin/khort") { return How::Deb; }
    if home.is_some_and(|h| exe == h.join(".local/bin/khort")) { return How::Local; }
    How::Other
}
/// Замінити програму вже перевіреним файлом.
#[cfg(not(any(windows, target_os = "android")))]
fn put_in(file: &Path) -> bool {
    use std::{os::unix::fs::PermissionsExt, process::Command};
    let run = |c: &mut Command| c.status().is_ok_and(|s| s.success());
    match how() {
        How::Image(at) => {
            let new = at.with_file_name(format!(".khort-{}.new", std::process::id()));
            let ok = std::fs::copy(file, &new).is_ok() && std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)).is_ok() && std::fs::rename(&new, &at).is_ok();
            if !ok { let _ = std::fs::remove_file(new); }
            ok
        }
        // Система сама спитає пароль адміністратора: khort його не бачить.
        How::Deb => run(Command::new("pkexec").args(["/usr/bin/dpkg", "-i"]).arg(file)),
        How::Local => {
            let d = dir().join("new");
            std::fs::create_dir_all(&d).is_ok() && run(Command::new("tar").args(["-xzf"]).arg(file).args(["--no-same-owner", "--strip-components=1", "-C"]).arg(&d)) && run(Command::new("sh").arg(d.join("install.sh")).stdout(std::process::Stdio::null()))
        }
        How::Other => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn author_keys_are_valid() { let k: Vec<&str> = KEY.split_whitespace().collect(); assert!((1..=2).contains(&k.len()) && k.iter().all(|k| hex(k).and_then(|k| ed25519_compact::PublicKey::from_slice(&k).ok()).is_some())); }
    fn signed(body: &str) -> (String, String) {
        let k = ed25519_compact::KeyPair::from_seed(ed25519_compact::Seed::new([7; 32]));
        let h = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        (format!("{body}sig {}\n", h(k.sk.sign(body, None).as_ref())), h(k.pk.as_ref()))
    }
    #[test]
    fn only_signed_descriptions_pass() {
        let body = format!("khort-update 1\nversion 1.2.3\nsize 10\nsha256 {}\nuk Швидше\nen Faster\n", "ab".repeat(32));
        let (raw, key) = signed(&body);
        let i = parse(&raw, &key).unwrap();
        assert_eq!((i.version.as_str(), i.size, i.uk[0].as_str(), i.en[0].as_str()), ("1.2.3", 10, "Швидше", "Faster"));
        // Windows-переноси та обрізані краї не заважають, а зміна хоч одного знака - так.
        assert!(parse(raw.replace('\n', "\r\n").trim(), &key).is_some());
        for (a, b) in [("1.2.3", "1.2.4"), ("size 10", "size 11"), ("abab", "abac"), ("sig ", "sig 00")] { assert!(parse(&raw.replacen(a, b, 1), &key).is_none(), "{a}"); }
        let other = KEY.split_whitespace().next().unwrap(); assert!(parse(&raw, &format!("{other}\r\n{key}")).is_some() && parse(&raw, &format!("{key}\n{other}")).is_some(), "основний або запасний");
        assert!(parse(&raw, KEY).is_none(), "без ключа не приймаємо нічого");
        assert!(parse("", &key).is_none() && parse("\nsig zz", &key).is_none());
        let (bad, key) = signed("khort-update 1\nversion 1.2\nsize 10\n");
        assert!(parse(&bad, &key).is_none());
    }
    #[test]
    fn list_of_files_gives_only_ours() {
        let line = |n: &str, c: &str| format!("file {n} 10 {}\n", c.repeat(32));
        let body = format!("release 1\napp khort\nversion 1.2.3\n{}{}new uk Швидше\nnew en Faster\n", line("khort-setup.exe", "aa"), line("khort_amd64.deb", "bb"));
        let (raw, key) = signed(&body);
        let i = parse_files(&raw, &key, "khort_amd64.deb").unwrap();
        assert_eq!((&*i.version, &*i.file, i.size, i.sha[0], &*i.uk[0], &*i.en[0]), ("1.2.3", "khort_amd64.deb", 10, 0xbb, "Швидше", "Faster"));
        assert!(!parse_files(&raw, &key, "").unwrap().ours(), "незвичне встановлення: лише кажемо про версію");
        assert!(parse_files(&raw, &key, "khort-android.apk").is_none() && parse_files(&raw, KEY, "khort_amd64.deb").is_none());
        for (a, b) in [("10 bb", "11 bb"), ("app khort", "app other"), ("release 1", "release 2")] { assert!(parse_files(&raw.replacen(a, b, 1), &key, "khort_amd64.deb").is_none(), "{a}"); }
        // Справжній підпис, але іншої програми або зі зіпсованим описом.
        for b in [body.replace("app khort", "app Other"), body.replace("khort-setup.exe", "khort_amd64.deb"), body.replace("version 1.2.3", "version x"), body.replace(" 10 ", " ")] { let (raw, key) = signed(&b); assert!(parse_files(&raw, &key, "khort_amd64.deb").is_none(), "{b}"); }
        // Опис одного виду не видати за інший.
        assert!(parse(&raw, &key).is_none());
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn replaces_only_itself() {
        let p = |s: &str| Some(PathBuf::from(s));
        assert_eq!(stands(Path::new("/tmp/.mount_kh/usr/bin/khort"), p("/home/u/khort.AppImage"), p("/tmp/.mount_kh"), p("/home/u"), false), How::Image("/home/u/khort.AppImage".into()));
        assert_eq!(stands(Path::new("/usr/bin/khort"), p("/home/u/Other.AppImage"), p("/tmp/.mount_Other"), p("/home/u"), true), How::Deb, "чужий AppImage не чіпаємо");
        assert_eq!(stands(Path::new("/usr/bin/khort"), p("/home/u/Other.AppImage"), p("/"), p("/home/u"), false), How::Other);
        assert_eq!(stands(Path::new("/home/u/.local/bin/khort"), None, None, p("/home/u"), false), How::Local);
        assert_eq!(stands(Path::new("/opt/khort"), None, None, None, true), How::Other);
    }
    #[test]
    fn versions_compare_as_numbers() {
        assert!(number("0.10.0") > number("0.9.9") && number("1.0.0") > number("0.99.99"));
        assert!(number("1.0") .is_none() && number("a.b.c").is_none() && number(VERSION).is_some());
    }
}
