//! Ядро khort: пошук пристроїв і шифрована передача. Без вікон.
//!
//! Захист: лише TLS 1.3, обидві сторони показують сертифікат. Пристрій = відбиток
//! сертифіката. При першому знайомстві обидва екрани показують однаковий код (SAS).
pub mod air;
pub mod guard;
pub mod discovery;
pub mod engine;
pub mod identity;
pub mod localsend;
pub mod mux;
pub mod names;
pub mod near;
pub mod recv;
pub mod send;
pub mod vault;
pub mod watch;
pub mod web;
pub mod wire;

pub use identity::{DeviceId, Identity};
pub use recv::{Choice, Handler, Offered, Receiver};
pub use send::{send, Ap, Limiter, Payload, Progress, SendError, SendOpts};

/// Порт khort. Не 53317, щоб не заважати LocalSend.
pub const PORT: u16 = 53318;
pub const CHUNK: u64 = 4 * 1024 * 1024;

/// Назви адаптерів і їхні адреси IPv4, без внутрішніх.
/// Адаптери цього пристрою. Повний список у Windows коштує дорого, а питають його кілька разів щотри секунди, тож тримаємо відповідь.
/// Коли система сама каже про зміни (`watched`), вона дійсна довше.
pub fn adapters() -> Vec<if_addrs::Interface> {
    let mut g = ADAPTERS.lock().unwrap();
    let keep = std::time::Duration::from_secs(if WATCHED.load(std::sync::atomic::Ordering::SeqCst) { 30 } else { 2 });
    if let Some((t, v)) = g.as_ref().filter(|x| x.0.elapsed() < keep) { let _ = t; return v.clone(); }
    let v = if_addrs::get_if_addrs().unwrap_or_default();
    *g = Some((std::time::Instant::now(), v.clone()));
    v
}
static ADAPTERS: std::sync::Mutex<Option<(std::time::Instant, Vec<if_addrs::Interface>)>> = std::sync::Mutex::new(None);
static WATCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Мережі змінились: старий список забути. on: система й далі казатиме про зміни.
pub fn stir(on: bool) { WATCHED.store(on, std::sync::atomic::Ordering::SeqCst); *ADAPTERS.lock().unwrap() = None; discovery::forget_kinds(); }
pub fn addresses() -> Vec<(String, std::net::IpAddr)> {
    adapters().into_iter().filter(|i| i.ip().is_ipv4() && !i.is_loopback()).map(|i| { let ip = i.ip(); (i.name, ip) }).collect()
}
/// Чи є хоч одна мережа, крім внутрішньої: адреса IPv4 або сусіди через IPv6.
pub fn online() -> bool { adapters().iter().any(|i| !i.is_loopback()) }
