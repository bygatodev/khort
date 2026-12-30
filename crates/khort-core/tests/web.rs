//! Обмін через браузер: справжні запити до справжнього сервера.
use khort_core::web::Web;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;

fn dir(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("khort-web-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d }
fn ask(w: &Web, head: &str, body: &[u8]) -> (String, Vec<u8>) {
    let mut s = TcpStream::connect(("127.0.0.1", w.port())).unwrap();
    s.write_all(head.as_bytes()).unwrap();
    let _ = s.write_all(body);
    let mut v = vec![];
    let _ = s.read_to_end(&mut v);
    let i = v.windows(4).position(|x| x == b"\r\n\r\n").unwrap();
    (String::from_utf8(v[..i].to_vec()).unwrap(), v[i + 4..].to_vec())
}
#[test]
fn gives_and_takes() {
    let (src, dest) = (dir("src"), dir("dest"));
    std::fs::create_dir_all(src.join("Тека")).unwrap();
    std::fs::write(src.join("фото <b>\"1\".jpg"), b"0123456789").unwrap();
    std::fs::write(src.join("Тека/два.txt"), b"abc").unwrap();
    let w = Web::start(&[src.join("фото <b>\"1\".jpg"), src.join("Тека")], dest.clone(), "ПК <script>", false, Box::new(|_| {})).unwrap();
    let t = w.token().to_string();
    let get = |p: &str| ask(&w, &format!("GET /{p} HTTP/1.1\r\nHost: x\r\n\r\n"), b"");
    // Без разового слова немає нічого.
    for p in ["", "x/", &t[..31], &format!("{}0/", &t[..31]), "x/f/0/a"] { let r = get(p); assert!(r.0.starts_with("HTTP/1.1 404") || &p[..p.len().min(32)] == t, "{p}: {}", r.0); }
    let (h, page) = get(&format!("{t}/"));
    let page = String::from_utf8(page).unwrap();
    assert!(h.contains("Content-Security-Policy") && page.contains("&lt;b&gt;") && !page.contains("<b>") && !page.contains("ПК <script>"));
    assert_eq!(get(&format!("{t}/f/0/x")).1, b"0123456789");
    let (h, b) = ask(&w, &format!("GET /{t}/f/0/x HTTP/1.1\r\nRange: bytes=3-5\r\n\r\n"), b"");
    assert!(h.starts_with("HTTP/1.1 206") && h.contains("bytes 3-5/10") && b == b"345");
    for p in ["f/9/x", "f/../../etc/passwd", "f/-1/x", "../", "f/"] { assert!(get(&format!("{t}/{p}")).0.starts_with("HTTP/1.1 404"), "{p}"); }
    let (h, z) = get(&format!("{t}/all.zip"));
    assert!(h.contains(&format!("Content-Length: {}\r\n", z.len())), "{h} {}", z.len());
    std::fs::write(std::env::temp_dir().join("khort-web-test.zip"), z).unwrap();
    // Приймаємо: назва не виведе за межі папки, однакові не затирають одна одну.
    let up = |n: &str, b: &[u8]| ask(&w, &format!("POST /{t}/up?name={n} HTTP/1.1\r\nContent-Length: {}\r\n\r\n", b.len()), b).0;
    assert!(up("a.txt", b"one").starts_with("HTTP/1.1 200") && up("a.txt", b"two").starts_with("HTTP/1.1 200"));
    up("..%2F..%2Fevil.txt", b"x");
    up("%2e%2e", b"x");
    assert!(!dest.parent().unwrap().join("evil.txt").exists());
    assert_eq!((std::fs::read(dest.join("a.txt")).unwrap(), std::fs::read(dest.join("a (2).txt")).unwrap()), (b"one".to_vec(), b"two".to_vec()));
    // Обірване не лишає сліду.
    { let mut s = TcpStream::connect(("127.0.0.1", w.port())).unwrap(); write!(s, "POST /{t}/up?name=half.bin HTTP/1.1\r\nContent-Length: 100\r\n\r\nabc").unwrap(); }
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(!dest.join("half.bin").exists() && std::fs::read_dir(&dest).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with(".khort")));
    let port = w.port();
    drop(w);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "після закриття екрана нікого немає");
    for d in [src, dest] { let _ = std::fs::remove_dir_all(d); }
}
