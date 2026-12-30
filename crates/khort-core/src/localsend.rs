//! Сумісність із LocalSend v2: HTTPS на порту 53317.
//! Захист слабший, ніж у khort: відправник не доводить, хто він. Тому завжди питаємо й ніколи не довіряємо.
use crate::{identity::*, names, recv, send, wire, Choice, Handler, Offered, Payload, Progress, SendError};
use rustls::{ClientConnection, ServerConnection, StreamOwned};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 53317;
const GROUP: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
const API: &str = "/api/localsend/v2";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Info {
    pub alias: String, pub version: String, pub device_model: Option<String>, pub device_type: Option<String>,
    pub fingerprint: String, pub port: u16, pub protocol: String, pub download: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub announce: Option<bool>,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct Meta { id: String, file_name: String, size: u64, file_type: String, sha256: Option<String>, preview: Option<String> }
#[derive(Serialize, Deserialize)]
struct Prepare { info: Info, files: BTreeMap<String, Meta> }
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Prepared { session_id: String, files: HashMap<String, String> }

#[derive(Clone, Debug)]
pub struct Peer { pub id: DeviceId, pub info: Info, pub addr: SocketAddr, pub seen: Instant }
/// Окремий простір імен: чужий відбиток не може збігтися з id довіреного khort.
fn id_of(fp: &str) -> DeviceId { DeviceId(blake3::derive_key("khort localsend peer", fp.to_uppercase().as_bytes())) }

struct Got { path: PathBuf, size: u64, token: String, sha: Option<String>, state: u8 }
struct Session { sid: String, ip: IpAddr, key: [u8; 32], stage: PathBuf, dest: PathBuf, dup: names::Dup, mark: bool, files: HashMap<String, Got>, done: u64, last: Instant }
struct Inner { me: Arc<Identity>, name: Mutex<String>, port: u16, h: Arc<dyn Handler>, peers: Mutex<HashMap<DeviceId, Peer>>, session: Mutex<Option<Session>>, asking: AtomicBool, stop: AtomicBool, conns: AtomicUsize, udp: UdpSocket }
pub struct LocalSend(Arc<Inner>);

fn token() -> String { wire::random()[..16].iter().map(|b| format!("{b:02x}")).collect() }

impl Inner {
    fn info(&self) -> Info {
        Info { alias: self.name.lock().unwrap().clone(), version: "2.0".into(), device_model: Some("khort".into()), device_type: Some("desktop".into()), fingerprint: self.me.sha.clone(), port: self.port, protocol: "https".into(), download: false, announce: None }
    }
    fn saw(&self, i: Info, ip: IpAddr) {
        // khort-и знаходять одне одного власним пошуком.
        if i.fingerprint.is_empty() || i.fingerprint == self.me.sha || i.device_model.as_deref() == Some("khort") { return; }
        let id = id_of(&i.fingerprint);
        let mut g = self.peers.lock().unwrap();
        if g.len() >= 256 && !g.contains_key(&id) { return; }
        let mut i = i;
        i.alias = crate::names::plain(&i.alias, 60);
        let port = if i.port == 0 { PORT } else { i.port };
        g.insert(id, Peer { id, info: i, addr: SocketAddr::new(ip, port), seen: Instant::now() });
    }
    fn announce(&self, ask: bool) {
        let b = serde_json::to_vec(&Info { announce: Some(ask), ..self.info() }).unwrap();
        let r = socket2::SockRef::from(&self.udp);
        for i in if_addrs::get_if_addrs().unwrap_or_default() {
            let if_addrs::IfAddr::V4(a) = i.addr else { continue };
            let _ = self.udp.join_multicast_v4(&GROUP, &a.ip);
            let _ = r.set_multicast_if_v4(&a.ip);
            let _ = self.udp.send_to(&b, (GROUP, PORT));
        }
    }
}
impl LocalSend {
    /// Помилка, якщо порт уже зайняв сам LocalSend.
    pub fn start(me: Arc<Identity>, name: &str, port: u16, h: Arc<dyn Handler>) -> io::Result<Self> {
        let l = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?;
        let port = l.local_addr()?.port();
        let u = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::DGRAM, None)?;
        u.set_reuse_address(true)?;
        u.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, PORT)).into())?;
        let udp: UdpSocket = u.into();
        udp.set_read_timeout(Some(Duration::from_millis(500)))?;
        let i = Arc::new(Inner { me, name: Mutex::new(name.into()), port, h, peers: Default::default(), session: Default::default(), asking: AtomicBool::new(false), stop: AtomicBool::new(false), conns: AtomicUsize::new(0), udp });
        let a = i.clone();
        std::thread::spawn(move || for s in l.incoming() {
            if a.stop.load(SeqCst) { break; }
            let Ok(s) = s else { std::thread::sleep(Duration::from_millis(50)); continue };
            if a.conns.fetch_add(1, SeqCst) >= 64 { a.conns.fetch_sub(1, SeqCst); continue; }
            let a = a.clone();
            std::thread::spawn(move || { let _ = serve(&a, s); a.conns.fetch_sub(1, SeqCst); });
        });
        let a = i.clone();
        std::thread::spawn(move || {
            let (mut next, mut b) = (Instant::now(), [0; 4096]);
            while !a.stop.load(SeqCst) {
                if Instant::now() >= next {
                    a.announce(true);
                    a.peers.lock().unwrap().retain(|_, p| p.seen.elapsed() < Duration::from_secs(25));
                    next = Instant::now() + Duration::from_secs(8);
                    let dead = { let mut g = a.session.lock().unwrap(); if g.as_ref().is_some_and(|s| s.last.elapsed() > Duration::from_secs(60)) { g.take() } else { None } };
                    if let Some(s) = dead { abort(&a, s, "зв'язок обірвався"); }
                }
                let Ok((n, from)) = a.udp.recv_from(&mut b) else { continue };
                let Ok(i) = serde_json::from_slice::<Info>(&b[..n]) else { continue };
                if i.fingerprint == a.me.sha { continue; }
                let ask = i.announce == Some(true);
                a.saw(i.clone(), from.ip());
                if ask && i.protocol != "http" && a.conns.load(SeqCst) < 32 {
                    let (a, ip) = (a.clone(), from.ip());
                    a.conns.fetch_add(1, SeqCst);
                    std::thread::spawn(move || {
                        let to = SocketAddr::new(ip, if i.port == 0 { PORT } else { i.port });
                        let b = serde_json::to_vec(&a.info()).unwrap();
                        if Http::dial(&a.me, to, &i.fingerprint).and_then(|mut h| h.post(&format!("{API}/register"), &b)).is_err() { a.announce(false); }
                        a.conns.fetch_sub(1, SeqCst);
                    });
                }
            }
        });
        Ok(Self(i))
    }
    pub fn port(&self) -> u16 { self.0.port }
    pub fn list(&self) -> Vec<Peer> { self.0.peers.lock().unwrap().values().cloned().collect() }
    pub fn rename(&self, n: &str) { *self.0.name.lock().unwrap() = n.into(); self.0.announce(true); }
    pub fn refresh(&self) { self.0.announce(true); }
    pub fn cancel(&self, key: [u8; 32]) {
        let s = { let mut g = self.0.session.lock().unwrap(); if g.as_ref().is_some_and(|s| s.key == key) { g.take() } else { None } };
        if let Some(s) = s { abort(&self.0, s, "скасовано"); }
    }
    pub fn send(&self, p: &Peer, what: &Payload, o: &Progress, limit: &send::Limiter) -> Result<(), SendError> { send_to(&self.0.me, self.0.info(), p, what, o, limit) }
}
impl Drop for LocalSend {
    fn drop(&mut self) {
        self.0.stop.store(true, SeqCst);
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], self.0.port).into(), Duration::from_millis(300));
    }
}
fn abort(i: &Inner, s: Session, why: &str) { let _ = fs::remove_dir_all(&s.stage); i.h.failed(s.key, why); }

struct Req { method: String, path: String, q: HashMap<String, String>, len: Option<u64>, close: bool }
fn line(r: &mut impl BufRead) -> io::Result<String> {
    let mut b = vec![];
    r.take(8192).read_until(b'\n', &mut b)?;
    if b.last() != Some(&b'\n') { return Err(io::ErrorKind::InvalidData.into()); }
    while matches!(b.last(), Some(b'\n' | b'\r')) { b.pop(); }
    String::from_utf8(b).map_err(|_| io::ErrorKind::InvalidData.into())
}
fn headers(r: &mut impl BufRead) -> io::Result<HashMap<String, String>> {
    let mut h = HashMap::new();
    loop {
        let l = line(r)?;
        if l.is_empty() { return Ok(h); }
        if h.len() > 64 { return Err(io::ErrorKind::InvalidData.into()); }
        if let Some((k, v)) = l.split_once(':') { h.insert(k.trim().to_ascii_lowercase(), v.trim().to_string()); }
    }
}
fn request(r: &mut impl BufRead) -> io::Result<Req> {
    let l = line(r)?;
    let mut w = l.split(' ');
    let (m, t) = (w.next().unwrap_or(""), w.next().unwrap_or(""));
    let h = headers(r)?;
    if h.contains_key("transfer-encoding") && h.contains_key("content-length") { return Err(io::ErrorKind::InvalidData.into()); }
    let chunked = h.get("transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked"));
    let len = match h.get("content-length") { Some(v) => Some(v.parse().map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?), None => (!chunked).then_some(0) };
    let (p, q) = t.split_once('?').unwrap_or((t, ""));
    let q = q.split('&').filter_map(|x| x.split_once('=')).map(|(k, v)| (k.to_string(), unescape(v))).collect();
    Ok(Req { method: m.into(), path: p.into(), q, len, close: h.get("connection").is_some_and(|c| c.eq_ignore_ascii_case("close")) })
}
fn unescape(s: &str) -> String {
    let (b, mut o, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        if let Some(h) = hex { o.push(h); i += 3; } else { o.push(b[i]); i += 1; }
    }
    String::from_utf8_lossy(&o).into_owned()
}
/// Тіло відомої довжини або шматками (chunked).
struct Body<'a, R> { r: &'a mut R, left: u64, chunked: bool, end: bool }
impl<R: BufRead> Read for Body<'_, R> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 && self.chunked && !self.end {
            let mut l = line(self.r)?;
            if l.is_empty() { l = line(self.r)?; }
            self.left = u64::from_str_radix(l.split(';').next().unwrap_or("").trim(), 16).map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?;
            if self.left == 0 { self.end = true; line(self.r)?; }
        }
        if self.left == 0 || b.is_empty() { return Ok(0); }
        let n = b.len().min(self.left.min(1 << 30) as usize);
        let n = self.r.read(&mut b[..n])?;
        if n == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
        self.left -= n as u64;
        Ok(n)
    }
}
fn serve(i: &Inner, s: TcpStream) -> io::Result<()> {
    wire::tune(&s)?;
    s.set_read_timeout(Some(Duration::from_secs(20)))?;
    let (ip, addr) = (s.peer_addr()?.ip(), s.peer_addr()?);
    let peek = s.try_clone()?;
    let c = ServerConnection::new(i.me.ls_server.clone()).map_err(io::Error::other)?;
    let mut r = BufReader::with_capacity(64 * 1024, StreamOwned::new(c, s));
    loop {
        let q = request(&mut r)?;
        let mut body = Body { left: q.len.unwrap_or(0), chunked: q.len.is_none(), end: false, r: &mut r };
        let small = |b: &mut Body<_>, max: u64| -> io::Result<Vec<u8>> {
            let mut v = vec![];
            b.take(max + 1).read_to_end(&mut v)?;
            if v.len() as u64 > max { Err(io::ErrorKind::InvalidData.into()) } else { Ok(v) }
        };
        let (code, out) = match (q.method.as_str(), q.path.strip_prefix(API).unwrap_or(&q.path)) {
            ("GET", "/info" | "/api/localsend/v1/info") => (200, serde_json::to_vec(&i.info())?),
            ("POST", "/register") => match serde_json::from_slice(&small(&mut body, 65536)?) { Ok(x) => { i.saw(x, ip); (200, serde_json::to_vec(&i.info())?) } Err(_) => (400, vec![]) },
            ("POST", "/prepare-upload") => { let b = small(&mut body, wire::MAX_STRANGER as u64)?; prepare(i, &b, addr, &peek)? }
            ("POST", "/upload") => (upload(i, &q, ip, &mut body)?, vec![]),
            ("POST", "/cancel") => {
                small(&mut body, 65536)?;
                let s = { let mut g = i.session.lock().unwrap(); if g.as_ref().is_some_and(|s| s.ip == ip && q.q.get("sessionId") == Some(&s.sid)) { g.take() } else { None } };
                if let Some(s) = s { abort(i, s, "відправник скасував"); }
                (200, vec![])
            }
            _ => (404, vec![]),
        };
        // Недочитане тіло після відмови: з'єднання вже не використати.
        let bad = body.left > 0 || (body.chunked && !body.end);
        let close = q.close || bad;
        let w = r.get_mut();
        write!(w, "HTTP/1.1 {code} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}\r\n", if code < 300 { "OK" } else { "Error" }, out.len(), if close { "Connection: close\r\n" } else { "" })?;
        w.write_all(&out)?;
        w.flush()?;
        if close { return Ok(()); }
    }
}
fn prepare(i: &Inner, b: &[u8], addr: SocketAddr, peek: &TcpStream) -> io::Result<(u16, Vec<u8>)> {
    let Ok(p) = serde_json::from_slice::<Prepare>(b) else { return Ok((400, vec![])) };
    if p.files.is_empty() { return Ok((400, vec![])); }
    i.saw(p.info.clone(), addr.ip());
    let text = p.files.values().all(|f| f.preview.is_some() && f.file_type.starts_with("text/")).then(|| p.files.values().filter_map(|f| f.preview.clone()).collect::<Vec<_>>().join("\n"));
    let (mut rel, mut seen, mut total) = (vec![], std::collections::HashSet::new(), 0u64);
    for f in p.files.values() {
        // Старі версії на Windows шлють зворотні похилі.
        let Some(r) = names::safe(&f.file_name.replace('\\', "/")) else { return Ok((400, vec![])) };
        if !seen.insert(r.to_string_lossy().to_lowercase()) { return Ok((400, vec![])); }
        let Some(t) = total.checked_add(f.size) else { return Ok((400, vec![])) };
        total = t;
        rel.push(r);
    }
    let sock = peek.try_clone()?;
    if i.session.lock().unwrap().is_some() || i.asking.swap(true, SeqCst) { return Ok((409, vec![])); }
    let alive = Box::new(move || {
        let _ = sock.set_read_timeout(Some(Duration::from_millis(20)));
        matches!(sock.peek(&mut [0]), Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut))
    });
    let key = wire::random();
    let of = Offered {
        from: id_of(&p.info.fingerprint), name: crate::names::plain(&p.info.alias, 60), addr, code: String::new(),
        files: p.files.values().map(|f| wire::Entry { path: f.file_name.replace('\\', "/"), size: f.size, mtime: 0, dir: false }).collect(),
        clip: false, bytes: total, localsend: true, alive, text,
    };
    let c = i.h.decide(&of);
    let _ = peek.set_read_timeout(Some(Duration::from_secs(120)));
    i.asking.store(false, SeqCst);
    let Choice::Accept { dest, dup, mark, skip } = c else { return Ok((403, vec![])) };
    if of.text.is_some() { i.h.finished(key, &[]); return Ok((204, vec![])); }
    // Від решти людина відмовилась: ключів до тих файлів відправник не отримає, тож і не надішле.
    let total = total - of.files.iter().enumerate().filter(|f| skip.contains(&(f.0 as u32))).map(|f| f.1.size).sum::<u64>();
    let mut of = of;
    if !skip.is_empty() { let mut n = 0; of.files.retain(|_| { n += 1; !skip.contains(&(n - 1)) }); of.bytes = total; }
    if of.files.is_empty() { return Ok((403, vec![])); }
    fs::create_dir_all(&dest)?;
    if fs4::available_space(&dest).is_ok_and(|a| a < total.saturating_add(64 << 20)) { return Ok((507, vec![])); }
    let sid = token();
    let stage = dest.join(format!(".khort-ls-{sid}"));
    let files: HashMap<_, _> = p.files.into_iter().zip(rel).enumerate().filter(|x| !skip.contains(&(x.0 as u32))).map(|(_, ((id, f), r))| (id, Got { path: stage.join(r), size: f.size, token: token(), sha: f.sha256.filter(|s| !s.is_empty()), state: 0 })).collect();
    let out = serde_json::to_vec(&Prepared { session_id: sid.clone(), files: files.iter().map(|(k, v)| (k.clone(), v.token.clone())).collect() })?;
    fs::create_dir_all(&stage)?;
    *i.session.lock().unwrap() = Some(Session { sid, ip: addr.ip(), key, stage, dest, dup, mark, files, done: 0, last: Instant::now() });
    i.h.started(key, &of);
    Ok((200, out))
}
fn upload(i: &Inner, q: &Req, ip: IpAddr, body: &mut impl Read) -> io::Result<u16> {
    let (Some(sid), Some(fid), Some(tok)) = (q.q.get("sessionId"), q.q.get("fileId"), q.q.get("token")) else { return Ok(400) };
    let (path, size, sha, key) = {
        let mut g = i.session.lock().unwrap();
        let Some(s) = g.as_mut().filter(|s| s.sid == *sid && s.ip == ip) else { return Ok(403) };
        let key = s.key;
        let Some(f) = s.files.get_mut(fid).filter(|f| f.token == *tok && f.state == 0) else { return Ok(403) };
        f.state = 1;
        (f.path.clone(), f.size, f.sha.clone(), key)
    };
    let mut run = || -> io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let mut w = File::create(&path)?;
        let mut h = ring::digest::Context::new(&ring::digest::SHA256);
        let (mut b, mut n) = (vec![0; 1 << 20], 0u64);
        loop {
            let k = body.read(&mut b)?;
            if k == 0 { break; }
            n += k as u64;
            if n > size { return Err(io::Error::other("файл більший, ніж обіцяно")); }
            w.write_all(&b[..k])?;
            if sha.is_some() { h.update(&b[..k]); }
            let done = {
                let mut g = i.session.lock().unwrap();
                let s = g.as_mut().filter(|s| s.sid == *sid).ok_or(io::ErrorKind::ConnectionAborted)?;
                s.done += k as u64;
                s.last = Instant::now();
                s.done
            };
            i.h.progress(key, done);
        }
        if n != size { return Err(io::Error::other("файл дійшов не повністю")); }
        if let Some(s) = &sha { if !h.finish().as_ref().iter().map(|x| format!("{x:02x}")).collect::<String>().eq_ignore_ascii_case(s) { return Err(io::Error::other("пошкоджені дані")); } }
        Ok(())
    };
    let r = run();
    let mut g = i.session.lock().unwrap();
    if !g.as_ref().is_some_and(|s| s.sid == *sid) { return Ok(403); }
    if let Err(e) = r {
        let s = g.take().unwrap();
        drop(g);
        abort(i, s, &e.to_string());
        return Ok(500);
    }
    let s = g.as_mut().unwrap();
    s.files.get_mut(fid).unwrap().state = 2;
    if s.files.values().any(|f| f.state != 2) { return Ok(200); }
    let s = g.take().unwrap();
    drop(g);
    if s.mark { for f in s.files.values() { recv::mark(&f.path); } }
    let r = recv::settle(&s.stage, &s.dest, s.dup);
    let _ = fs::remove_dir_all(&s.stage);
    match r { Ok(p) => { i.h.finished(s.key, &p); Ok(200) } Err(e) => { i.h.failed(s.key, &e.to_string()); Ok(500) } }
}

struct Http(BufReader<StreamOwned<ClientConnection, TcpStream>>);
impl Http {
    fn dial(me: &Identity, to: SocketAddr, fp: &str) -> io::Result<Self> {
        let mut s = TcpStream::connect_timeout(&to, Duration::from_secs(4))?;
        wire::tune(&s)?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut c = ClientConnection::new(me.client.clone(), "localsend".try_into().unwrap()).map_err(io::Error::other)?;
        while c.is_handshaking() { c.complete_io(&mut s)?; }
        let cert = c.peer_certificates().and_then(|c| c.first()).ok_or(io::ErrorKind::InvalidData)?;
        if !sha_hex(cert).eq_ignore_ascii_case(fp) { return Err(io::Error::new(io::ErrorKind::PermissionDenied, "за цією адресою інший пристрій")); }
        Ok(Self(BufReader::new(StreamOwned::new(c, s))))
    }
    fn head(&mut self, path: &str, len: u64) -> io::Result<()> { write!(self.0.get_mut(), "POST {path} HTTP/1.1\r\nHost: localsend\r\nContent-Type: application/json\r\nContent-Length: {len}\r\n\r\n") }
    fn post(&mut self, path: &str, b: &[u8]) -> io::Result<(u16, Vec<u8>)> {
        self.head(path, b.len() as u64)?;
        self.0.get_mut().write_all(b)?;
        self.reply(None)
    }
    fn reply(&mut self, p: Option<&Progress>) -> io::Result<(u16, Vec<u8>)> {
        self.0.get_mut().flush()?;
        if let Some(p) = p {
            // Чекаємо на рішення людини, але слухаємо «Скасувати».
            self.0.get_ref().sock.set_read_timeout(Some(Duration::from_millis(300)))?;
            loop {
                match self.0.fill_buf() {
                    Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => if p.cancel.load(SeqCst) { return Err(io::ErrorKind::ConnectionAborted.into()) },
                    r => { r?; break }
                }
            }
            self.0.get_ref().sock.set_read_timeout(Some(Duration::from_secs(60)))?;
        }
        let code = line(&mut self.0)?.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or(io::ErrorKind::InvalidData)?;
        let h = headers(&mut self.0)?;
        let mut v = vec![];
        if code != 204 {
            let len = h.get("content-length").and_then(|l| l.parse().ok());
            Body { left: len.unwrap_or(0), chunked: len.is_none() && h.contains_key("transfer-encoding"), end: false, r: &mut self.0 }.take(8 << 20).read_to_end(&mut v)?;
        }
        Ok((code, v))
    }
}
fn send_to(me: &Identity, info: Info, to: &Peer, what: &Payload, p: &Progress, limit: &send::Limiter) -> Result<(), SendError> {
    if to.info.protocol == "http" { return Err(SendError::Rejected("на тому пристрої в LocalSend вимкнено шифрування, увімкніть його".into())); }
    *p.via.lock().unwrap() = Some(to.addr);
    let mut files = BTreeMap::new();
    let mut real = vec![];
    match what {
        Payload::Files(v) => {
            let (e, r) = send::scan(v)?;
            for (n, (e, r)) in e.into_iter().zip(r).filter(|x| !x.0.dir).enumerate() {
                let id = format!("f{n}");
                real.push((id.clone(), r, e.size));
                files.insert(id.clone(), Meta { id, file_name: e.path, size: e.size, file_type: "application/octet-stream".into(), ..Default::default() });
            }
        }
        Payload::Text(t) | Payload::Clip(t) => { files.insert("t".into(), Meta { id: "t".into(), file_name: "text.txt".into(), size: t.len() as u64, file_type: "text/plain".into(), preview: Some(t.clone()), sha256: None }); }
    }
    p.total.store(real.iter().map(|r| r.2).sum(), SeqCst);
    let mut h = Http::dial(me, to.addr, &to.info.fingerprint)?;
    let b = serde_json::to_vec(&Prepare { info, files }).map_err(io::Error::from)?;
    h.head(&format!("{API}/prepare-upload"), b.len() as u64)?;
    h.0.get_mut().write_all(&b)?;
    let (code, b) = h.reply(Some(p))?;
    let ok: Prepared = match code {
        200 => serde_json::from_slice(&b).map_err(io::Error::from)?,
        204 => return Ok(()),
        403 => return Err(SendError::Rejected(String::new())),
        409 => return Err(SendError::Rejected("зайнятий іншою передачею".into())),
        401 => return Err(SendError::Rejected("потрібен PIN, khort його не підтримує".into())),
        c => return Err(SendError::Remote(format!("код {c}"))),
    };
    let r = (|| {
        let mut b = vec![0; 1 << 20];
        for (id, path, size) in &real {
            // Отримувач міг вибрати не всі файли.
            let Some(t) = ok.files.get(id) else { p.done.fetch_add(*size, SeqCst); continue };
            let mut f = File::open(path)?;
            h.head(&format!("{API}/upload?sessionId={}&fileId={id}&token={t}", ok.session_id), *size)?;
            let mut left = *size;
            while left > 0 {
                if p.cancel.load(SeqCst) { return Err(SendError::Cancelled); }
                let k = b.len().min(left as usize);
                f.read_exact(&mut b[..k]).map_err(|_| SendError::Remote("файл змінився під час надсилання".into()))?;
                h.0.get_mut().write_all(&b[..k])?;
                limit.wait(k as u64, &p.cancel);
                p.done.fetch_add(k as u64, SeqCst);
                left -= k as u64;
            }
            let (c, _) = h.reply(None)?;
            if c != 200 { return Err(SendError::Remote(format!("код {c}"))); }
        }
        Ok(())
    })();
    if r.is_err() {
        if let Ok(mut h) = Http::dial(me, to.addr, &to.info.fingerprint) { let _ = h.post(&format!("{API}/cancel?sessionId={}", ok.session_id), b""); }
    }
    r
}
