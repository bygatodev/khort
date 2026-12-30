//! Обмін через браузер: для тих, у кого khort немає. Людина наводить камеру на код, відкриває сторінку й забирає файли або віддає свої.
//! Це звичайний HTTP без шифрування: браузер не довіряв би нашому сертифікату. Тому адреса разова й довга, діє, поки відкрито екран,
//! а в захищеному режимі цього немає зовсім.
use crate::{names, recv, wire};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 53319;
const HEAD: u64 = 16 * 1024;
/// Що віддаємо: справжній шлях, назва для людини, розмір.
struct Item { path: PathBuf, name: String, size: u64 }
struct Inner {
    token: String, items: Vec<Item>, dest: PathBuf, english: bool, title: String, stop: AtomicBool, conns: AtomicUsize, last: Mutex<Instant>,
    /// Скільки файлів забрали та віддали, скільки байтів пройшло.
    given: AtomicUsize, moved: AtomicU64, got: Mutex<Vec<PathBuf>>, on_got: Box<dyn Fn(PathBuf) + Send + Sync>,
}
pub struct Web { inner: Arc<Inner>, port: u16 }
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Stat { pub given: usize, pub got: usize, pub busy: usize, pub moved: u64 }

impl Web {
    /// files порожній: сторінка лише приймає.
    pub fn start(files: &[PathBuf], dest: PathBuf, title: &str, english: bool, on_got: Box<dyn Fn(PathBuf) + Send + Sync>) -> io::Result<Self> {
        let mut items = vec![];
        for f in files { walk(f, &f.file_name().unwrap_or_default().to_string_lossy(), &mut items, 0); }
        let l = TcpListener::bind(("0.0.0.0", PORT)).or_else(|_| TcpListener::bind(("0.0.0.0", 0)))?;
        let port = l.local_addr()?.port();
        let token: String = wire::random()[..16].iter().map(|b| format!("{b:02x}")).collect();
        let i = Arc::new(Inner { token, items, dest, english, title: title.into(), stop: AtomicBool::new(false), conns: AtomicUsize::new(0), last: Mutex::new(Instant::now()), given: AtomicUsize::new(0), moved: AtomicU64::new(0), got: Mutex::new(vec![]), on_got });
        let j = i.clone();
        std::thread::spawn(move || for s in l.incoming() {
            if j.stop.load(SeqCst) { break; }
            let Ok(s) = s else { std::thread::sleep(Duration::from_millis(50)); continue };
            if j.conns.fetch_add(1, SeqCst) >= 24 { j.conns.fetch_sub(1, SeqCst); continue; }
            let j = j.clone();
            std::thread::spawn(move || { let _ = serve(&j, s); j.conns.fetch_sub(1, SeqCst); });
        });
        Ok(Self { inner: i, port })
    }
    pub fn url(&self) -> Option<String> {
        let mut v: Vec<_> = crate::addresses().into_iter().map(|a| SocketAddr::new(a.1, self.port)).collect();
        v = crate::discovery::rank(v);
        // Адреса 169.254 нікому, крім сусіда по кабелю, не допоможе.
        v.sort_by_key(|a| matches!(a.ip(), std::net::IpAddr::V4(i) if i.is_link_local()));
        v.first().map(|a| format!("http://{a}/{}/", self.inner.token))
    }
    pub fn stat(&self) -> Stat { let i = &self.inner; Stat { given: i.given.load(SeqCst), got: i.got.lock().unwrap().len(), busy: i.conns.load(SeqCst), moved: i.moved.load(SeqCst) } }
    pub fn files(&self) -> usize { self.inner.items.len() }
    pub fn got(&self) -> Vec<PathBuf> { self.inner.got.lock().unwrap().clone() }
    /// Скільки секунд ніхто не звертався.
    pub fn idle(&self) -> u64 { self.inner.last.lock().unwrap().elapsed().as_secs() }
    pub fn port(&self) -> u16 { self.port }
    #[doc(hidden)]
    pub fn token(&self) -> &str { &self.inner.token }
}
impl Drop for Web { fn drop(&mut self) { self.inner.stop.store(true, SeqCst); let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.port).into(), Duration::from_millis(300)); } }

fn walk(p: &Path, name: &str, out: &mut Vec<Item>, deep: usize) {
    if out.len() >= 5000 || deep > 32 { return; }
    let Ok(m) = p.symlink_metadata() else { return };
    if m.is_file() { out.push(Item { path: p.into(), name: name.into(), size: m.len() }); }
    else if m.is_dir() { let mut v: Vec<_> = fs::read_dir(p).into_iter().flatten().flatten().collect(); v.sort_by_key(|e| e.file_name()); for e in v { walk(&e.path(), &format!("{name}/{}", e.file_name().to_string_lossy()), out, deep + 1); } }
}
fn esc(s: &str) -> String { let mut o = String::new(); for c in s.chars() { match c { '&' => o += "&amp;", '<' => o += "&lt;", '>' => o += "&gt;", '"' => o += "&quot;", '\'' => o += "&#39;", c if c.is_control() => o.push(' '), c => o.push(c) } } o }
fn encode(s: &str) -> String { s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }
fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let (mut o, mut i) = (vec![], 0);
    while i < b.len() { if b[i] == b'%' { o.push(u8::from_str_radix(std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?, 16).ok()?); i += 3; } else { o.push(b[i]); i += 1; } }
    String::from_utf8(o).ok()
}
fn size(b: u64) -> String { let mut v = b as f64; for u in ["B", "KB", "MB", "GB"] { if v < 1000.0 { return if u == "B" { format!("{b} B") } else { format!("{v:.1} {u}") }; } v /= 1000.0; } format!("{v:.1} TB") }

pub(crate) struct Req { pub method: String, pub path: String, pub query: String, pub heads: HashMap<String, String> }
/// Перший рядок і заголовки. Усе, що довше за 16 КБ або не схоже на HTTP, відкидаємо.
pub(crate) fn parse(r: &mut impl BufRead) -> Option<Req> {
    let mut r = r.take(HEAD);
    let mut line = || { let mut b = vec![]; r.read_until(b'\n', &mut b).ok()?; if b.pop() != Some(b'\n') { return None; } if b.last() == Some(&b'\r') { b.pop(); } String::from_utf8(b).ok() };
    let first = line()?;
    let mut p = first.split(' ');
    let (method, target, v) = (p.next()?.to_string(), p.next()?, p.next()?);
    if !v.starts_with("HTTP/1.") || p.next().is_some() || !target.starts_with('/') { return None; }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let (path, query) = (path.to_string(), query.to_string());
    let mut heads = HashMap::new();
    loop {
        let l = line()?;
        if l.is_empty() { break; }
        let (k, v) = l.split_once(':')?;
        // Два різні «Content-Length» — ознака підробки.
        if heads.insert(k.trim().to_ascii_lowercase(), v.trim().to_string()).is_some() && k.eq_ignore_ascii_case("content-length") { return None; }
    }
    Some(Req { method, path, query, heads })
}
/// «bytes=5-9», «bytes=5-», «bytes=-3».
pub(crate) fn range(s: &str, len: u64) -> Option<(u64, u64)> {
    let (a, b) = s.strip_prefix("bytes=")?.split_once('-')?;
    let (a, b) = match (a, b) { ("", b) => (len.checked_sub(b.parse::<u64>().ok()?.min(len))?, len.checked_sub(1)?), (a, "") => (a.parse().ok()?, len.checked_sub(1)?), (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(len.checked_sub(1)?)) };
    (a <= b && b < len).then_some((a, b))
}
fn reply(s: &mut TcpStream, code: &str, kind: &str, more: &str, body: &[u8]) -> io::Result<()> {
    write!(s, "HTTP/1.1 {code}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\n{more}\r\n", body.len())?;
    s.write_all(body)
}
fn serve(i: &Inner, mut s: TcpStream) -> io::Result<()> {
    s.set_nodelay(true)?;
    s.set_read_timeout(Some(Duration::from_secs(20)))?;
    s.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut r = BufReader::with_capacity(1 << 16, s.try_clone()?);
    let Some(q) = parse(&mut r) else { return reply(&mut s, "400 Bad Request", "text/plain", "", b"") };
    let none = |s: &mut TcpStream| reply(s, "404 Not Found", "text/plain; charset=utf-8", "", b"404");
    let mut p = q.path.trim_start_matches('/').splitn(2, '/');
    let (t, rest) = (p.next().unwrap_or_default(), p.next());
    // Порівнюємо повністю, щоб за часом відповіді не вгадати слово.
    let same = t.len() == i.token.len() && t.bytes().zip(i.token.bytes()).fold(0, |a, (x, y)| a | (x ^ y)) == 0;
    let Some(rest) = rest.filter(|_| same) else { std::thread::sleep(Duration::from_millis(200)); return none(&mut s) };
    *i.last.lock().unwrap() = Instant::now();
    match (q.method.as_str(), rest) {
        ("GET", "") => {
            let nonce: String = wire::random()[..12].iter().map(|b| format!("{b:02x}")).collect();
            reply(&mut s, "200 OK", "text/html; charset=utf-8", &format!("Content-Security-Policy: default-src 'none'; style-src 'nonce-{nonce}'; script-src 'nonce-{nonce}'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n"), page(i, &nonce).as_bytes())
        }
        ("GET" | "HEAD", "all.zip") if i.items.len() > 1 => {
            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"khort.zip\"\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n", zip_size(&i.items))?;
            if q.method == "GET" { zip(i, &mut s)?; i.given.fetch_add(i.items.len(), SeqCst); }
            Ok(())
        }
        ("GET" | "HEAD", n) if n.starts_with("f/") => {
            let Some(it) = n[2..].split('/').next().and_then(|n| n.parse::<usize>().ok()).and_then(|n| i.items.get(n)) else { return none(&mut s) };
            let Ok(mut f) = File::open(&it.path) else { return none(&mut s) };
            let len = f.metadata()?.len();
            let part = q.heads.get("range").map(|h| range(h, len));
            if part == Some(None) { return reply(&mut s, "416 Range Not Satisfiable", "text/plain", &format!("Content-Range: bytes */{len}\r\n"), b""); }
            let (a, n) = part.flatten().map_or((0, len), |(a, b)| (a, b - a + 1));
            let name = it.name.rsplit('/').next().unwrap_or("file");
            write!(s, "HTTP/1.1 {}\r\nContent-Type: application/octet-stream\r\nContent-Length: {n}\r\nAccept-Ranges: bytes\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n", if part.is_some() { "206 Partial Content" } else { "200 OK" }, encode(name))?;
            if part.is_some() { write!(s, "Content-Range: bytes {a}-{}/{len}\r\n", a + n - 1)?; }
            s.write_all(b"\r\n")?;
            if q.method == "HEAD" { return Ok(()); }
            f.seek(SeekFrom::Start(a))?;
            pump(i, &mut f.take(n), &mut s, n)?;
            if a + n == len { i.given.fetch_add(1, SeqCst); }
            Ok(())
        }
        ("POST", "up") => {
            let name = q.query.strip_prefix("name=").and_then(decode).unwrap_or_default();
            let name = names::safe(&name.replace(['/', '\\'], "_")).map(|p| p.to_string_lossy().into_owned());
            let (Some(name), Some(len)) = (name, q.heads.get("content-length").and_then(|l| l.parse::<u64>().ok())) else { return reply(&mut s, "400 Bad Request", "text/plain", "", b"") };
            let Err(e) = take(i, &mut r, &name, len) else { return reply(&mut s, "200 OK", "text/plain", "", b"ok") };
            let full = e.kind() == io::ErrorKind::StorageFull;
            reply(&mut s, if full { "507 Insufficient Storage" } else { "500 Internal Server Error" }, "text/plain", "", b"")
        }
        _ => none(&mut s),
    }
}
/// Рівно n байтів: файл, що змінився посеред передачі, не має зіпсувати відповідь мовчки.
fn pump(i: &Inner, r: &mut impl Read, w: &mut impl Write, n: u64) -> io::Result<()> {
    let (mut b, mut left) = (vec![0; 1 << 18], n);
    while left > 0 {
        if i.stop.load(SeqCst) { return Err(io::ErrorKind::ConnectionAborted.into()); }
        let k = b.len().min(left as usize);
        let k = r.read(&mut b[..k])?;
        if k == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
        w.write_all(&b[..k])?;
        left -= k as u64;
        i.moved.fetch_add(k as u64, SeqCst);
        *i.last.lock().unwrap() = Instant::now();
    }
    Ok(())
}
fn take(i: &Inner, r: &mut impl Read, name: &str, len: u64) -> io::Result<()> {
    fs::create_dir_all(&i.dest)?;
    if fs4::available_space(&i.dest).is_ok_and(|a| a < len.saturating_add(64 << 20)) { return Err(io::ErrorKind::StorageFull.into()); }
    let id: String = wire::random()[..12].iter().map(|b| format!("{b:02x}")).collect();
    let stage = i.dest.join(format!(".khort-{id}"));
    fs::create_dir_all(&stage)?;
    let mut run = || -> io::Result<PathBuf> {
        let t = stage.join(name);
        let mut f = File::create(&t)?;
        pump(i, r, &mut f, len)?;
        f.sync_all()?;
        drop(f);
        recv::mark(&t);
        recv::settle(&stage, &i.dest, names::Dup::Rename)?.into_iter().next().ok_or_else(|| io::ErrorKind::NotFound.into())
    };
    let out = run();
    let _ = fs::remove_dir_all(&stage);
    let p = out?;
    i.got.lock().unwrap().push(p.clone());
    (i.on_got)(p);
    Ok(())
}

// ---- zip без стискання, із 64-бітними розмірами: пишемо на льоту, нічого не складаємо на диск
fn crc(mut c: u32, b: &[u8]) -> u32 {
    static T: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = T.get_or_init(|| std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 })));
    c = !c;
    for x in b { c = t[((c ^ *x as u32) & 255) as usize] ^ (c >> 8); }
    !c
}
fn zip_size(v: &[Item]) -> u64 { v.iter().map(|i| i.size + 2 * i.name.len() as u64 + (30 + 20) + 24 + (46 + 28)).sum::<u64>() + 56 + 20 + 22 }
fn zip(i: &Inner, w: &mut impl Write) -> io::Result<()> {
    struct Sum<R>(R, u32);
    impl<R: Read> Read for Sum<R> { fn read(&mut self, b: &mut [u8]) -> io::Result<usize> { let n = self.0.read(b)?; self.1 = crc(self.1, &b[..n]); Ok(n) } }
    let (mut at, mut dir) = (0u64, vec![]);
    for it in &i.items {
        let n = it.name.as_bytes();
        // Біт 3: суму й розмір допишемо після даних; біт 11: назви в UTF-8.
        let mut h = vec![];
        h.extend(0x0403_4b50u32.to_le_bytes()); h.extend(45u16.to_le_bytes()); h.extend(0x0808u16.to_le_bytes()); h.extend([0; 4]); h.extend(0x21u16.to_le_bytes());
        h.extend([0; 4]); h.extend([0xff; 8]); h.extend((n.len() as u16).to_le_bytes()); h.extend(20u16.to_le_bytes()); h.extend(n);
        h.extend(1u16.to_le_bytes()); h.extend(16u16.to_le_bytes()); h.extend(it.size.to_le_bytes()); h.extend(it.size.to_le_bytes());
        w.write_all(&h)?;
        let mut f = Sum(File::open(&it.path)?.take(it.size), 0);
        pump(i, &mut f, w, it.size)?;
        let mut t = vec![];
        t.extend(0x0807_4b50u32.to_le_bytes()); t.extend(f.1.to_le_bytes()); t.extend(it.size.to_le_bytes()); t.extend(it.size.to_le_bytes());
        w.write_all(&t)?;
        dir.extend(0x0201_4b50u32.to_le_bytes()); dir.extend(45u16.to_le_bytes()); dir.extend(45u16.to_le_bytes()); dir.extend(0x0808u16.to_le_bytes()); dir.extend([0; 4]); dir.extend(0x21u16.to_le_bytes()); dir.extend(f.1.to_le_bytes()); dir.extend([0xff; 8]);
        dir.extend((n.len() as u16).to_le_bytes()); dir.extend(28u16.to_le_bytes()); dir.extend([0; 10]); dir.extend([0xff; 4]); dir.extend(n);
        dir.extend(1u16.to_le_bytes()); dir.extend(24u16.to_le_bytes()); dir.extend(it.size.to_le_bytes()); dir.extend(it.size.to_le_bytes()); dir.extend(at.to_le_bytes());
        at += (h.len() + t.len()) as u64 + it.size;
    }
    let (n, d) = (i.items.len() as u64, dir.len() as u64);
    dir.extend(0x0606_4b50u32.to_le_bytes()); dir.extend(44u64.to_le_bytes()); dir.extend(45u16.to_le_bytes()); dir.extend(45u16.to_le_bytes()); dir.extend([0; 8]); dir.extend(n.to_le_bytes()); dir.extend(n.to_le_bytes()); dir.extend(d.to_le_bytes()); dir.extend(at.to_le_bytes());
    dir.extend(0x0706_4b50u32.to_le_bytes()); dir.extend([0; 4]); dir.extend((at + d).to_le_bytes()); dir.extend(1u32.to_le_bytes());
    dir.extend(0x0605_4b50u32.to_le_bytes()); dir.extend([0; 4]); dir.extend([0xff; 12]); dir.extend([0; 2]);
    w.write_all(&dir)
}

fn page(i: &Inner, nonce: &str) -> String {
    let t = |u: &'static str, e: &'static str| if i.english { e } else { u };
    let mut list = String::new();
    for (n, f) in i.items.iter().enumerate().take(500) { list += &format!("<a class=r href=\"f/{n}/{}\" download><span>{}</span><i>{}</i></a>", encode(f.name.rsplit('/').next().unwrap_or("file")), esc(&f.name), size(f.size)); }
    let all = if i.items.len() > 1 { format!("<a class=b href=all.zip download>{}</a>", t("Завантажити все одним архівом", "Download everything as one archive")) } else { String::new() };
    let top = if i.items.is_empty() { String::new() } else { format!("<h2>{}</h2>{all}{list}", t("Файли для вас", "Files for you")) };
    let up = |main: bool| format!("<h2>{}</h2><label class=\"b{}\">{}<input type=file multiple></label><div id=l></div>", t("Надіслати сюди", "Send here"), if main { "" } else { " s" }, t("Вибрати файли", "Choose files"));
    format!(r#"<!doctype html><html lang={lang}><head><meta charset=utf-8><meta name=viewport content="width=device-width,initial-scale=1"><title>khort</title><style nonce={nonce}>
:root{{color-scheme:light dark;--bg:#f2f3f4;--p:#fff;--t:#17181a;--d:#5b6069;--e:#b9bdc4;--m:#232427;--n:#fff}}
@media(prefers-color-scheme:dark){{:root{{--bg:#17181a;--p:#212326;--t:#f3f4f5;--d:#b0b4bb;--e:#4a4d54;--m:#e9ebed;--n:#17181a}}}}
*{{box-sizing:border-box}}body{{margin:0;background:var(--bg);color:var(--t);font:17px/1.45 system-ui,sans-serif}}main{{max-width:560px;margin:auto;padding:24px 16px 48px}}
h1{{font-size:24px;margin:0}}h2{{font-size:17px;margin:28px 0 10px}}p{{margin:4px 0;color:var(--d)}}
.r{{display:flex;gap:14px;justify-content:space-between;align-items:center;min-height:56px;padding:10px 16px;margin:8px 0;border-radius:10px;background:var(--p);color:var(--t);text-decoration:none}}.r span{{overflow-wrap:anywhere}}.r i{{font-style:normal;color:var(--d);white-space:nowrap}}
.b{{display:flex;align-items:center;justify-content:center;min-height:56px;padding:10px 16px;margin:8px 0;border-radius:10px;background:var(--m);color:var(--n);font-weight:600;text-decoration:none;cursor:pointer}}.s{{background:none;color:var(--t);border:1px solid var(--e)}}input{{position:absolute;opacity:0;width:1px;height:1px}}
progress{{width:100%;accent-color:#2f86f0}}small{{display:block;margin-top:32px;color:var(--d)}}</style></head><body><main><h1>khort</h1><p>{title}</p>{top}{up}
<small>{note}</small></main><script nonce={nonce}>
const I=document.querySelector('input'),L=document.getElementById('l');I.onchange=async()=>{{const v=[...I.files];I.value='';for(const f of v){{const d=document.createElement('div');d.className='r';const s=document.createElement('span'),i=document.createElement('i');s.textContent=f.name;d.append(s,i);L.append(d);await new Promise(k=>{{const x=new XMLHttpRequest;x.open('POST','up?name='+encodeURIComponent(f.name));x.upload.onprogress=e=>i.textContent=Math.floor(e.loaded*100/(e.total||1))+'%';x.onload=()=>{{i.textContent=x.status==200?'{ok}':x.status==507?'{full}':'{bad}';k()}};x.onerror=()=>{{i.textContent='{bad}';k()}};x.send(f)}})}}}}</script></body></html>"#,
        lang = if i.english { "en" } else { "uk" }, title = esc(&i.title), up = up(i.items.is_empty()),
        note = t("Сторінка діє, поки на тому пристрої відкрито екран із кодом. З'єднання не зашифроване: не передавайте так таємного.", "This page works while the screen with the code is open on that device. The connection is not encrypted: do not send secrets this way."),
        ok = t("Надіслано", "Sent"), full = t("Мало місця", "Not enough space"), bad = t("Не вийшло", "Failed"))
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Зіпсовані запити не валять розбір і не проходять за справжні.
    #[test]
    fn broken_requests() {
        let good = b"GET /abc/f/0?name=a HTTP/1.1\r\nHost: x\r\nRange: bytes=0-1\r\n\r\n";
        assert!(parse(&mut &good[..]).is_some());
        let mut n = 1u64;
        let mut rnd = |m: usize| { n ^= n << 13; n ^= n >> 7; n ^= n << 17; (n % m as u64) as usize };
        for _ in 0..200_000 {
            let mut b = good.to_vec();
            for _ in 0..1 + rnd(6) { let i = rnd(b.len()); match rnd(3) { 0 => b[i] = rnd(256) as u8, 1 => { b.remove(i); } _ => b.insert(i, rnd(256) as u8) } }
            if let Some(q) = parse(&mut &b[..]) { let _ = (decode(&q.query), q.heads.get("range").map(|r| range(r, rnd(100) as u64))); }
        }
        assert!(parse(&mut &vec![b'a'; 1 << 20][..]).is_none());
    }
    #[test]
    fn ranges() {
        assert_eq!(range("bytes=0-0", 10), Some((0, 0)));
        assert_eq!(range("bytes=5-", 10), Some((5, 9)));
        assert_eq!(range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(range("bytes=5-99", 10), Some((5, 9)));
        for b in ["bytes=10-", "bytes=6-5", "bytes=-", "bytes=0-1", "x", "bytes=a-b", "bytes=0-1,3-4"] { if b != "bytes=0-1" { assert_eq!(range(b, 10), None, "{b}"); } else { assert_eq!(range(b, 0), None); } }
        assert_eq!(range("bytes=-5", 0), None);
    }
}
