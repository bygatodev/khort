//! Місцева труба між Хортом і програмою на тому самому ПК.
//!
//! Програма просить Хорт: хто з довірених ПК поруч і чи дозволено їй говорити з ним. Далі труба лише переносить пакети:
//! одне прохання, одна відповідь. Шифрує, впізнає ПК і питає дозволу людини Хорт. Трубу бачить тільки той самий користувач.
//! Опис для інших програм: `BRIDGE.md`.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{io::{self, Read, Write}, sync::Arc, time::Duration};

pub const VERSION: u32 = 1;
/// Найбільший пакет.
pub const MAX: usize = 72 << 20;
const SMALL: usize = 64 * 1024;

/// Довірений ПК, яким його бачить програма.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default)]
pub struct Peer { pub id: String, pub name: String, pub online: bool, /// Людина дозволила цій програмі говорити з цим ПК.
    pub allowed: bool }
#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
struct Hi { v: u32, app: String, /// `peers`: список. `call`: канал до ПК `to`. `from`: Хорт приніс канал від ПК `peer`.
    want: String, to: String, peer: Peer }
#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
struct Yes { v: u32, why: String, peers: Vec<Peer> }

pub fn put(w: &mut impl Write, b: &[u8]) -> io::Result<()> { if b.len() > MAX { return Err(io::ErrorKind::InvalidInput.into()); } w.write_all(&(b.len() as u32).to_le_bytes())?; w.write_all(b)?; w.flush() }
/// None: та сторона закінчила розмову.
pub fn get(r: &mut impl Read, max: usize) -> io::Result<Option<Vec<u8>>> {
    let mut l = [0; 4]; let mut n = 0; while n < 4 { match r.read(&mut l[n..]) { Ok(0) if n == 0 => return Ok(None), Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()), Ok(k) => n += k, Err(e) if e.kind() == io::ErrorKind::Interrupted => {} Err(e) => return Err(e) } }
    let l = u32::from_le_bytes(l) as usize; if l > max { return Err(io::ErrorKind::InvalidData.into()); }
    // Пам'ять росте з отриманим, а не за обіцянкою.
    let mut b = vec![]; r.take(l as u64).read_to_end(&mut b)?; if b.len() == l { Ok(Some(b)) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}
fn say<T: Serialize>(w: &mut impl Write, v: &T) -> io::Result<()> { put(w, &serde_json::to_vec(v)?) }
fn hear<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> { Ok(serde_json::from_slice(&get(r, SMALL)?.ok_or(io::ErrorKind::UnexpectedEof)?)?) }

/// Відкритий канал: прохання й відповідь по черзі.
pub type Call = Box<dyn FnMut(&[u8]) -> io::Result<Vec<u8>> + Send>;

/// Бік Хорта.
pub trait Host: Send + Sync + 'static { fn peers(&self, app: &str) -> Vec<Peer>; /// Помилка це слова для людини.
    fn open(&self, app: &str, to: &str) -> Result<Call, String>; }
pub fn host(h: Arc<dyn Host>) -> io::Result<()> { host_at(&os::name("bridge")?, h) }
pub fn host_at(name: &str, h: Arc<dyn Host>) -> io::Result<()> {
    each(name, move |c| {
        let mut c = c; let q: Hi = hear(&mut c)?; let app = plain(&q.app); let mut y = Yes { v: VERSION, ..Default::default() };
        match q.want.as_str() {
            "peers" => { y.peers = h.peers(&app); say(&mut c, &y) }
            "call" => match h.open(&app, &q.to) {
                Ok(mut f) => { say(&mut c, &y)?; while let Some(b) = get(&mut c, MAX)? { put(&mut c, &f(&b)?)?; } Ok(()) }
                Err(e) => { y.why = e; say(&mut c, &y) }
            },
            _ => { y.why = "цього Хорт не вміє, оновіть його".into(); say(&mut c, &y) }
        }
    })
}
/// Хорт приніс канал від іншого ПК: віддаємо його програмі. Помилка: програма зараз не працює.
pub fn deliver(app: &str, from: &Peer) -> io::Result<Call> { deliver_at(&os::name(&format!("app-{}", plain(app)))?, from) }
pub fn deliver_at(name: &str, from: &Peer) -> io::Result<Call> {
    let mut c = os::connect(name)?; say(&mut c, &Hi { v: VERSION, want: "from".into(), peer: from.clone(), ..Default::default() })?;
    let y: Yes = hear(&mut c)?; if !y.why.is_empty() { return Err(io::Error::other(y.why)); }
    Ok(pass(c))
}
fn pass(mut c: impl Read + Write + Send + 'static) -> Call { Box::new(move |q| { put(&mut c, q)?; get(&mut c, MAX)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into()) }) }
fn plain(s: &str) -> String { s.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(24).collect() }

/// Бік програми: список ПК. Помилка: Хорта на цьому ПК немає або він закритий.
pub fn peers(app: &str) -> io::Result<Vec<Peer>> { peers_at(&os::name("bridge")?, app) }
pub fn peers_at(name: &str, app: &str) -> io::Result<Vec<Peer>> { let mut c = os::connect(name)?; say(&mut c, &Hi { v: VERSION, app: app.into(), want: "peers".into(), ..Default::default() })?; Ok(hear::<Yes>(&mut c)?.peers) }
pub fn call(app: &str, to: &str) -> io::Result<Call> { call_at(&os::name("bridge")?, app, to) }
pub fn call_at(name: &str, app: &str, to: &str) -> io::Result<Call> {
    let mut c = os::connect(name)?; say(&mut c, &Hi { v: VERSION, app: app.into(), want: "call".into(), to: to.into(), ..Default::default() })?;
    let y: Yes = hear(&mut c)?; if y.why.is_empty() { Ok(pass(c)) } else { Err(io::Error::other(y.why)) }
}
/// Програма слухає інші ПК. Хто питає, засвідчив Хорт.
pub fn listen(app: &str, answer: impl Fn(&Peer, &[u8]) -> Vec<u8> + Send + Sync + 'static) -> io::Result<()> { listen_at(&os::name(&format!("app-{}", plain(app)))?, answer) }
pub fn listen_at(name: &str, answer: impl Fn(&Peer, &[u8]) -> Vec<u8> + Send + Sync + 'static) -> io::Result<()> {
    each(name, move |c| { let mut c = c; let q: Hi = hear(&mut c)?; say(&mut c, &Yes { v: VERSION, ..Default::default() })?; while let Some(b) = get(&mut c, MAX)? { put(&mut c, &answer(&q.peer, &b))?; } Ok(()) })
}
#[cfg(windows)] type Pipe = std::fs::File;
#[cfg(unix)] type Pipe = std::os::unix::net::UnixStream;
fn each(name: &str, f: impl Fn(Pipe) -> io::Result<()> + Send + Sync + 'static) -> io::Result<()> {
    let (mut l, f) = (os::Listener::new(name)?, Arc::new(f));
    std::thread::spawn(move || loop { let Ok(c) = l.accept() else { std::thread::sleep(Duration::from_secs(1)); continue }; let f = f.clone(); std::thread::spawn(move || { let _ = f(c); }); });
    Ok(())
}

#[cfg(windows)]
mod os {
    use std::{ffi::c_void, fs::File, io, os::windows::{fs::OpenOptionsExt, io::{AsRawHandle, FromRawHandle, RawHandle}}, ptr::null_mut, time::Duration};
    #[repr(C)] struct Sa { len: u32, sd: *mut c_void, inherit: i32 }
    #[link(name = "kernel32")] extern "system" {
        fn CreateNamedPipeW(n: *const u16, open: u32, mode: u32, max: u32, out: u32, inp: u32, t: u32, sa: *const Sa) -> RawHandle;
        fn ConnectNamedPipe(h: RawHandle, o: *mut c_void) -> i32;
        fn GetCurrentProcess() -> RawHandle; fn CloseHandle(h: RawHandle) -> i32; fn LocalFree(p: *mut c_void) -> *mut c_void;
    }
    #[link(name = "advapi32")] extern "system" {
        fn OpenProcessToken(p: RawHandle, a: u32, t: *mut RawHandle) -> i32;
        fn GetTokenInformation(t: RawHandle, c: i32, o: *mut c_void, n: u32, r: *mut u32) -> i32;
        fn ConvertSidToStringSidW(s: *mut c_void, o: *mut *mut u16) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(s: *const u16, rev: u32, sd: *mut *mut c_void, n: *mut u32) -> i32;
    }
    fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
    fn sid() -> io::Result<String> {
        unsafe {
            let mut t = null_mut();
            if OpenProcessToken(GetCurrentProcess(), 8, &mut t) == 0 { return Err(io::Error::last_os_error()); }
            // Масив чисел, а не байтів: структура містить вказівник і потребує вирівнювання.
            let (mut b, mut n) = ([0usize; 64], 0);
            let ok = GetTokenInformation(t, 1, b.as_mut_ptr() as _, size_of_val(&b) as u32, &mut n);
            CloseHandle(t);
            let mut p = null_mut();
            if ok == 0 || ConvertSidToStringSidW(b[0] as *mut c_void, &mut p) == 0 { return Err(io::Error::last_os_error()); }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, (0..).take_while(|i| *p.add(*i) != 0).count()));
            LocalFree(p as _);
            Ok(s)
        }
    }
    pub fn name(what: &str) -> io::Result<String> { Ok(format!(r"\\.\pipe\khort-{what}-{}", sid()?)) }
    pub struct Listener { name: Vec<u16>, sd: *mut c_void, first: Option<File> }
    // Опис прав лише читаємо, і живе він до кінця програми.
    unsafe impl Send for Listener {}
    impl Listener {
        pub fn new(name: &str) -> io::Result<Self> {
            // Лише цей користувач. Мережеві підключення заборонено окремо.
            let (d, mut sd) = (wide(&format!("D:P(A;;GA;;;{})", sid()?)), null_mut());
            if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(d.as_ptr(), 1, &mut sd, null_mut()) } == 0 { return Err(io::Error::last_os_error()); }
            let mut l = Self { name: wide(name), sd, first: None };
            l.first = Some(l.pipe(true)?);
            Ok(l)
        }
        fn pipe(&self, first: bool) -> io::Result<File> {
            let sa = Sa { len: size_of::<Sa>() as u32, sd: self.sd, inherit: 0 };
            // 3: читання й запис. 0x80000: я тут перший, ім'я не зайнято чужою програмою. 8: не приймати з мережі.
            let h = unsafe { CreateNamedPipeW(self.name.as_ptr(), 3 | if first { 0x80000 } else { 0 }, 8, 16, 65536, 65536, 0, &sa) };
            if h as isize == -1 { return Err(io::Error::last_os_error()); }
            Ok(unsafe { File::from_raw_handle(h) })
        }
        pub fn accept(&mut self) -> io::Result<File> {
            let f = match self.first.take() { Some(f) => f, None => self.pipe(false)? };
            // 535: клієнт устиг підключитися раніше.
            if unsafe { ConnectNamedPipe(f.as_raw_handle(), null_mut()) } == 0 && io::Error::last_os_error().raw_os_error() != Some(535) { return Err(io::Error::last_os_error()); }
            // Наступний екземпляр створюємо одразу, щоб ім'я ніколи не звільнялося.
            self.first = self.pipe(false).ok();
            Ok(f)
        }
    }
    pub fn connect(name: &str) -> io::Result<File> {
        for _ in 0..5 {
            // 0x10000: інша програма може дізнатися, хто ми, але не діяти від нашого імені.
            match std::fs::OpenOptions::new().read(true).write(true).security_qos_flags(0x10000).open(name) { Err(e) if e.raw_os_error() == Some(231) => std::thread::sleep(Duration::from_millis(50)), r => return r }
        }
        Err(io::ErrorKind::TimedOut.into())
    }
}
#[cfg(unix)]
mod os {
    use std::{io, os::unix::{fs::PermissionsExt, net::{UnixListener, UnixStream}}};
    pub fn name(what: &str) -> io::Result<String> { Ok(std::env::var("KHORT_PIPES").or_else(|_| std::env::var("XDG_RUNTIME_DIR")).map(|d| format!("{d}/khort-{what}")).unwrap_or_else(|_| format!("{}/.khort-{what}", std::env::var("HOME").unwrap_or_default()))) }
    pub struct Listener(UnixListener);
    impl Listener {
        pub fn new(name: &str) -> io::Result<Self> {
            if UnixStream::connect(name).is_ok() { return Err(io::ErrorKind::AddrInUse.into()); }
            let _ = std::fs::remove_file(name);
            let l = UnixListener::bind(name)?;
            std::fs::set_permissions(name, std::fs::Permissions::from_mode(0o600))?;
            Ok(Self(l))
        }
        pub fn accept(&mut self) -> io::Result<UnixStream> { Ok(self.0.accept()?.0) }
    }
    pub fn connect(name: &str) -> io::Result<UnixStream> { UnixStream::connect(name) }
}
#[cfg(test)]
mod tests {
    use super::*;
    struct H(String);
    impl Host for H {
        fn peers(&self, app: &str) -> Vec<Peer> { vec![Peer { id: "pc".into(), name: "PC".into(), online: true, allowed: app == "potik" }] }
        fn open(&self, app: &str, to: &str) -> Result<Call, String> { if app != "potik" || to != "pc" { return Err("не дозволено".into()); } deliver_at(&self.0, &Peer { id: "book".into(), ..Default::default() }).map_err(|e| e.to_string()) }
    }
    #[test]
    fn round() {
        let n = |x: &str| if cfg!(windows) { format!(r"\\.\pipe\khort-t-{x}-{}", std::process::id()) } else { std::env::temp_dir().join(format!("khort-t-{x}-{}", std::process::id())).to_string_lossy().into_owned() };
        assert!(peers_at(&n("h"), "potik").is_err());
        host_at(&n("h"), Arc::new(H(n("a")))).unwrap();
        assert!(peers_at(&n("h"), "potik").unwrap()[0].allowed && !peers_at(&n("h"), "інша").unwrap()[0].allowed);
        assert!(call_at(&n("h"), "other", "pc").err().unwrap().to_string().contains("не дозволено")); assert!(call_at(&n("h"), "potik", "pc").is_err(), "програма там не працює");
        listen_at(&n("a"), |p, b| { let mut v = p.id.clone().into_bytes(); v.extend(b); v }).unwrap();
        let mut c = call_at(&n("h"), "potik", "pc").unwrap(); assert_eq!(c(b"!").unwrap(), b"book!");
        let big = vec![7u8; 5 << 20]; assert_eq!(c(&big).unwrap().len(), big.len() + 4); assert!(c(&vec![0; MAX + 1]).is_err());
    }
}
