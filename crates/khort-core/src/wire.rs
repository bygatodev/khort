//! Повідомлення між пристроями: довжина (u32) + JSON; шматки файлів ідуть двійковим заголовком.
use crate::DeviceId;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::{net::TcpStream, time::Duration};

pub const VERSION: u32 = 1;
/// Від довіреного: список до ~500 тис. файлів. Від незнайомого менше, щоб не з'їв пам'ять.
pub const MAX_MSG: usize = 64 * 1024 * 1024;
pub const MAX_STRANGER: usize = 4 * 1024 * 1024;
/// Найдовше повідомлення в чаті.
pub const MAX_TEXT: usize = 64 * 1024;
const MAX_HELLO: usize = 4096;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    /// Відносний шлях, розділювач завжди «/».
    pub path: String,
    pub size: u64,
    pub mtime: u64,
    pub dir: bool,
}
#[derive(Serialize, Deserialize)]
pub enum First {
    /// Керівне з'єднання. commit = хеш випадкового числа, яке відкриється пізніше.
    Hello { version: u32, name: String, commit: [u8; 32] },
    /// Додатковий потік даних уже дозволеної передачі.
    Stream { token: [u8; 32] },
    /// Тест швидкості: дані рахуються й відкидаються. Лише від довірених.
    Speed,
    /// Знайомство без надсилання: обидві людини звіряють код.
    Pair { version: u32, name: String, commit: [u8; 32], #[serde(default)] feats: u32 },
    /// Обмін адресами на потім. Лише між довіреними.
    Card(Card),
    /// Знайомство дотиком або кодом з екрана: разове слово довело, що ми поруч.
    Touch { version: u32, name: String, word: String, #[serde(default)] feats: u32 },
    /// Повідомлення в чат: далі йде сам текст. Лише від довірених. id не дає записати одне двічі.
    Say { id: [u8; 16] },
    /// Відповідь на повідомлення re, виправлення або видалення раніше надісланого. Далі йде текст. Лише від довірених і лише про власні повідомлення.
    Word { id: [u8; 16], act: Act },
    /// Подзвони мені назад на цей порт і скажи, чи вийшло. Лише від довірених, лише на адресу, з якої спитали.
    Back { port: u16 },
    /// Як тебе звати: у Bluetooth назви khort немає.
    Name,
    /// Канал для програми: далі пакети туди й назад по черзі. Лише від довірених і лише коли людина дозволила цю програму цьому ПК.
    App { app: String },
}
/// Що зробити з повідомленням у чаті.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
pub enum Act { Reply { re: [u8; 16] }, Edit, Erase }
/// Найбільший пакет каналу програми.
pub const MAX_APP: usize = 72 * 1024 * 1024;
/// Як знайти довіреного поза спільною мережею: адреси VPN, адреса Bluetooth і половина спільного секрету.
#[derive(Serialize, Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Card { pub far: Vec<std::net::SocketAddr>, pub bt: u64, pub half: [u8; 32], pub ok: bool, /// Відбиток ключа пари, який маємо зараз.
    pub keep: [u8; 32], pub feats: u32 }
#[derive(Serialize, Deserialize)]
pub struct HelloBack { pub version: u32, pub name: String, pub nonce: [u8; 32], #[serde(default)] pub feats: u32 }
#[derive(Serialize, Deserialize)]
pub struct Offer { pub reveal: [u8; 32], pub files: Vec<Entry>, pub text: Option<String>, pub clip: bool, /// Відправник розуміє Answer::Hold.
    #[serde(default)] pub hold: bool }
#[derive(Serialize, Deserialize)]
pub enum Answer {
    /// Отримувач натиснув «Пауза». Справжня відповідь прийде пізніше тим самим з'єднанням.
    Hold,
    No(String),
    /// done: які шматки вже є (файл, від, до), щоб докачати решту.
    Yes { token: [u8; 32], done: Vec<(u32, u32, u32)> },
}
#[derive(Serialize, Deserialize)]
pub enum Go { Finish, /// Пропозиція перейти з Bluetooth на точку доступу відправника.
    Join { ssid: String, pass: String },
    /// Пауза: частину збережено, продовження не питає дозволу.
    Pause,
    /// Скасовано назавжди: частину можна прибрати.
    Cancel }
#[derive(Serialize, Deserialize)]
pub struct Joined { pub addrs: Vec<std::net::IpAddr>, pub port: u16 }
#[derive(Serialize, Deserialize)]
pub struct Finished { pub error: Option<String> }

pub fn put<T: Serialize>(w: &mut impl Write, m: &T) -> io::Result<()> {
    let b = serde_json::to_vec(m)?;
    if b.len() > MAX_MSG { return Err(io::Error::other("забагато файлів в одній передачі")); }
    let mut o = (b.len() as u32).to_le_bytes().to_vec();
    o.extend(b);
    w.write_all(&o)?;
    w.flush()
}
pub fn get_max<T: DeserializeOwned>(r: &mut impl Read, max: usize) -> io::Result<T> {
    let mut l = [0; 4];
    r.read_exact(&mut l)?;
    let l = u32::from_le_bytes(l) as usize;
    if l > max { return Err(io::ErrorKind::InvalidData.into()); }
    // Пам'ять росте разом з отриманим, а не за обіцянкою чужого пристрою.
    let mut b = Vec::new();
    r.take(l as u64).read_to_end(&mut b)?;
    if b.len() != l { return Err(io::ErrorKind::UnexpectedEof.into()); }
    Ok(serde_json::from_slice(&b)?)
}
pub fn get<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> { get_max(r, MAX_MSG) }
pub fn get_small<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> { get_max(r, MAX_HELLO) }

pub struct Head { pub file: u32, pub chunk: u32, pub len: u32, pub hash: [u8; 32] }
pub const END: u32 = u32::MAX;
impl Head {
    pub fn write(&self, w: &mut impl Write) -> io::Result<()> {
        let mut b = [0; 44];
        b[..4].copy_from_slice(&self.file.to_le_bytes());
        b[4..8].copy_from_slice(&self.chunk.to_le_bytes());
        b[8..12].copy_from_slice(&self.len.to_le_bytes());
        b[12..].copy_from_slice(&self.hash);
        w.write_all(&b)
    }
    pub fn read(r: &mut impl Read) -> io::Result<Self> {
        let mut b = [0; 44];
        r.read_exact(&mut b)?;
        let n = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().unwrap());
        Ok(Self { file: n(0), chunk: n(4), len: n(8), hash: b[12..].try_into().unwrap() })
    }
}

pub fn random() -> [u8; 32] {
    let mut b = [0; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).expect("генератор випадкових чисел");
    b
}

/// Код із 6 цифр, однаковий на обох екранах. Число відправника зафіксоване commit-ом
/// ще до числа отримувача, тому підібрати код посередині не можна: 1 шанс на мільйон.
pub fn pair_code(from: &DeviceId, to: &DeviceId, a: &[u8; 32], b: &[u8; 32]) -> String {
    let mut h = blake3::Hasher::new_derive_key("khort 1 pair code");
    for x in [&from.0, &to.0, a, b] { h.update(x); }
    let n = u64::from_le_bytes(h.finalize().as_bytes()[..8].try_into().unwrap()) % 1_000_000;
    format!("{:03} {:03}", n / 1000, n % 1000)
}

pub fn tune(s: &TcpStream) -> io::Result<()> {
    // Прийняте з'єднання на Windows успадковує неблокуючий режим від слухача.
    s.set_nonblocking(false)?;
    s.set_nodelay(true)?;
    let r = socket2::SockRef::from(s);
    r.set_tcp_keepalive(&socket2::TcpKeepalive::new().with_time(Duration::from_secs(10)).with_interval(Duration::from_secs(3)))?;
    // Дані, які ніхто не підтверджує 20 секунд, уже не дійдуть: краще під'єднатись наново.
    #[cfg(any(target_os = "linux", target_os = "android"))]
    r.set_tcp_user_timeout(Some(Duration::from_secs(20)))?;
    s.set_write_timeout(Some(Duration::from_secs(25)))
}
pub fn put_raw(w: &mut impl Write, b: &[u8]) -> io::Result<()> { if b.len() > MAX_APP { return Err(io::ErrorKind::InvalidInput.into()); } w.write_all(&(b.len() as u32).to_le_bytes())?; w.write_all(b)?; w.flush() }
pub fn get_raw(r: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut l = [0; 4]; r.read_exact(&mut l)?; let l = u32::from_le_bytes(l) as usize; if l > MAX_APP { return Err(io::ErrorKind::InvalidData.into()); }
    let mut b = vec![]; r.take(l as u64).read_to_end(&mut b)?; if b.len() == l { Ok(b) } else { Err(io::ErrorKind::UnexpectedEof.into()) }
}
/// Скільки шматків у файлі. None: файл завеликий для протоколу (понад 16 ПБ).
pub fn chunks(size: u64) -> Option<u32> {
    u32::try_from(size.div_ceil(crate::CHUNK)).ok()
}
