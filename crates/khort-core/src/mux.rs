//! Кілька з'єднань через один канал. Bluetooth дає між двома ПК лише одне, а khort треба щонайменше два.
//! Дані вже зашифровані TLS, тут вони лише пакуються: номер, довжина, байти. Довжина 0 закриває.
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

type Conns = Arc<Mutex<HashMap<u16, mpsc::SyncSender<Vec<u8>>>>>;
const MAX: usize = 16 * 1024;

fn spawn(id: u16, s: TcpStream, out: mpsc::SyncSender<(u16, Vec<u8>)>, conns: &Conns) {
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(256);
    conns.lock().unwrap().insert(id, tx);
    let Ok(mut w) = s.try_clone() else { return };
    std::thread::spawn(move || {
        while let Ok(b) = rx.recv() { if b.is_empty() || w.write_all(&b).is_err() { break; } }
        let _ = w.shutdown(Shutdown::Both);
    });
    let mut s = s;
    let c2 = conns.clone();
    std::thread::spawn(move || {
        let mut b = vec![0; MAX];
        loop {
            match s.read(&mut b) {
                Ok(n) if n > 0 => if out.send((id, b[..n].to_vec())).is_err() { break },
                _ => { let _ = out.send((id, vec![])); c2.lock().unwrap().remove(&id); break }
            }
        }
    });
}
fn pump(mut r: impl Read, mut w: impl Write + Send + 'static, rx: mpsc::Receiver<(u16, Vec<u8>)>, conns: Conns, mut open: impl FnMut(u16) -> bool) -> io::Result<()> {
    std::thread::spawn(move || {
        while let Ok((id, b)) = rx.recv() {
            let mut f = Vec::with_capacity(b.len() + 4);
            f.extend(id.to_le_bytes());
            f.extend((b.len() as u16).to_le_bytes());
            f.extend(b);
            if w.write_all(&f).and_then(|_| w.flush()).is_err() { break; }
        }
    });
    let res = loop {
        let mut h = [0; 4];
        if let Err(e) = r.read_exact(&mut h) { break Err(e); }
        let (id, n) = (u16::from_le_bytes([h[0], h[1]]), u16::from_le_bytes([h[2], h[3]]) as usize);
        if n > MAX { break Err(io::ErrorKind::InvalidData.into()); }
        let mut b = vec![0; n];
        if let Err(e) = r.read_exact(&mut b) { break Err(e); }
        let tx = conns.lock().unwrap().get(&id).cloned();
        let tx = match tx {
            Some(t) => t,
            None if n > 0 && open(id) => conns.lock().unwrap()[&id].clone(),
            None => continue,
        };
        let _ = tx.send(b);
        if n == 0 { conns.lock().unwrap().remove(&id); }
    };
    conns.lock().unwrap().clear();
    res
}
/// Бік, до якого підключились: кожне нове з'єднання йде на місцевий порт khort.
pub fn serve(r: impl Read, w: impl Write + Send + 'static, to: SocketAddr) -> io::Result<()> {
    let conns: Conns = Default::default();
    let (out, rx) = mpsc::sync_channel(64);
    let c = conns.clone();
    // Дані, що запізнилися до вже закритого з'єднання, не мають відкривати нове.
    let mut seen = std::collections::HashSet::new();
    pump(r, w, rx, conns, move |id| {
        if !seen.insert(id) { return false; }
        if c.lock().unwrap().len() >= 32 { return false; }
        TcpStream::connect(to).map(|s| spawn(id, s, out.clone(), &c)).is_ok()
    })
}
/// Бік, що підключається: повертає місцеву адресу, за якою відповідає віддалений khort.
/// close рве канал, коли 15 с ніхто ним не користується: інакше радіо працювало б без кінця.
pub fn dial(r: impl Read + Send + 'static, w: impl Write + Send + 'static, close: impl Fn() + Send + 'static) -> io::Result<(SocketAddr, Arc<AtomicBool>)> { link(r, w, 0, None, close) }
/// Те саме, але через один канал з'єднання можуть відкривати обидва боки. base: 0 у того, хто дзвонив, 0x8000 у другого; to: куди вести чужі.
pub fn link(r: impl Read + Send + 'static, w: impl Write + Send + 'static, base: u16, to: Option<SocketAddr>, close: impl Fn() + Send + 'static) -> io::Result<(SocketAddr, Arc<AtomicBool>)> {
    let l = TcpListener::bind((crate::discovery::BT_BRIDGE, 0))?;
    let at = l.local_addr()?;
    let conns: Conns = Default::default();
    let (out, rx) = mpsc::sync_channel(64);
    let (c, dead) = (conns.clone(), Arc::new(AtomicBool::new(false)));
    let (d, out2) = (dead.clone(), out.clone());
    std::thread::spawn(move || {
        for (id, s) in l.incoming().enumerate() {
            if d.load(SeqCst) { break; }
            if let Ok(s) = s { spawn(base | (id as u16 & 0x7fff), s, out.clone(), &c); }
        }
    });
    let (c, end) = (conns.clone(), dead.clone());
    std::thread::spawn(move || {
        let mut idle = 0;
        while idle < 15 && !end.load(SeqCst) {
            std::thread::sleep(Duration::from_secs(1));
            idle = if c.lock().unwrap().is_empty() { idle + 1 } else { 0 };
        }
        end.store(true, SeqCst);
        close();
    });
    let gone = dead.clone();
    std::thread::spawn(move || {
        let (c, mut seen) = (conns.clone(), std::collections::HashSet::new());
        let _ = pump(r, w, rx, conns, move |id| {
            let Some(to) = to else { return false };
            if id & 0x8000 == base || c.lock().unwrap().len() >= 32 || !seen.insert(id) { return false; }
            TcpStream::connect(to).map(|s| spawn(id, s, out2.clone(), &c)).is_ok()
        });
        gone.store(true, SeqCst);
        let _ = TcpStream::connect(at);
    });
    Ok((at, dead))
}
