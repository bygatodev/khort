//! Оновлення через GitHub. Програма бере з останнього релізу невеликий файл `khort-setup.sig`, де записано версію,
//! розмір і відбиток інсталятора. Файл підписаний: підмінений інсталятор не запуститься, навіть якщо хтось отримає доступ до GitHub.
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Адреса й ключ для перевірки в тестовій збірці задаються змінними під час компіляції.
const BASE: &str = match option_env!("KHORT_TEST_BASE") { Some(b) => b, None => "https://github.com/bygatodev/khort/releases" };
const KEY: &str = match option_env!("KHORT_TEST_KEY") { Some(k) => k, None => include_str!("../../assets/update.pub").trim_ascii() };
/// Відкритий ключ автора: `assets/update.pub`. Таємний є лише в автора. Без ключа оновлення вимкнені.
pub fn enabled() -> bool { !KEY.is_empty() }
const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, PartialEq)]
pub struct Info { pub version: String, size: u64, sha: Vec<u8>, uk: Vec<String>, en: Vec<String> }
impl Info {
    /// Що нового, мовою інтерфейсу.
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
/// Розбирає опис версії. Без правильного підпису повертає нічого.
fn parse(raw: &str, key: &str) -> Option<Info> {
    let raw = raw.trim().replace('\r', "");
    let at = raw.rfind("\nsig ")? + 1;
    let (body, sig) = (&raw[..at], raw[at + 4..].trim());
    let key = ed25519_compact::PublicKey::from_slice(&hex(key)?).ok()?;
    key.verify(body, &ed25519_compact::Signature::from_slice(&hex(sig)?).ok()?).ok()?;
    let mut it = body.lines();
    if it.next()? != "khort-update 1" { return None; }
    let mut i = Info { version: String::new(), size: 0, sha: vec![], uk: vec![], en: vec![] };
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
pub fn newer(raw: &str) -> Option<Info> { parse(raw, KEY).filter(|i| number(&i.version) > number(VERSION)) }

/// Питає GitHub. `None` - встановлено найновішу версію.
pub fn check() -> Result<Option<Info>, &'static str> {
    let mut b = vec![];
    match get(&format!("{BASE}/latest/download/khort-setup.sig"), 64 << 10, &mut b, &mut |_| {}) {
        Ok(()) => {}
        // Релізу або підпису ще немає.
        Err(404) => return Ok(None),
        Err(_) => return Err("Немає зв'язку з GitHub"),
    }
    let raw = String::from_utf8(b).map_err(|_| "Оновлення має неправильний підпис")?;
    parse(&raw, KEY).ok_or("Оновлення має неправильний підпис")?;
    Ok(newer(&raw))
}

fn dir() -> PathBuf { std::env::temp_dir().join("khort-update") }
/// Прибирає інсталятор попереднього оновлення.
pub fn tidy() { let _ = std::fs::remove_dir_all(dir()); }

/// Завантажує інсталятор і перевіряє його. `step` отримує частку від 0 до 1.
pub fn fetch(i: &Info, mut step: impl FnMut(f32)) -> Result<PathBuf, &'static str> {
    const DISK: &str = "Не вдалося зберегти оновлення на диск";
    tidy();
    std::fs::create_dir_all(dir()).map_err(|_| DISK)?;
    let path = dir().join("khort-setup.exe");
    let mut w = Hashed { f: std::fs::File::create(&path).map_err(|_| DISK)?, h: Sha256::new(), n: 0 };
    let res = get(&format!("{BASE}/download/v{}/khort-setup.exe", i.version), i.size, &mut w, &mut |n| step(n as f32 / i.size as f32));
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
/// Запускає інсталятор. Він дочекається, поки програма закриється, оновить її та запустить знову.
/// quiet: після оновлення лишитися біля годинника.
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
/// Поза Windows - лише для перевірки: файли беруться з теки KHORT_UPDATE.
#[cfg(not(windows))]
fn get(url: &str, max: u64, out: &mut dyn Write, step: &mut dyn FnMut(u64)) -> Result<(), u32> {
    let d = std::env::var_os("KHORT_UPDATE").ok_or(0u32)?;
    let b = std::fs::read(PathBuf::from(d).join(url.rsplit('/').next().unwrap_or_default())).map_err(|_| 404u32)?;
    if b.len() as u64 > max { return Err(0); }
    let mut n = 0;
    for c in b.chunks((b.len() / 40).max(1)) {
        out.write_all(c).map_err(|_| 0u32)?;
        n += c.len() as u64;
        step(n);
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn author_key_is_valid() { assert!(hex(KEY).and_then(|k| ed25519_compact::PublicKey::from_slice(&k).ok()).is_some()); }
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
        assert!(parse(&raw, KEY).is_none(), "без ключа не приймаємо нічого");
        assert!(parse("", &key).is_none() && parse("\nsig zz", &key).is_none());
        let (bad, key) = signed("khort-update 1\nversion 1.2\nsize 10\n");
        assert!(parse(&bad, &key).is_none());
    }
    #[test]
    fn versions_compare_as_numbers() {
        assert!(number("0.10.0") > number("0.9.9") && number("1.0.0") > number("0.99.99"));
        assert!(number("1.0") .is_none() && number("a.b.c").is_none() && number(VERSION).is_some());
        assert!(KEY.is_empty() || hex(KEY).is_some_and(|k| k.len() == 32));
    }
}
