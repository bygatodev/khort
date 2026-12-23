//! Ядро khort: пошук пристроїв і шифрована передача. Без вікон.
//!
//! Захист: лише TLS 1.3, обидві сторони показують сертифікат. Пристрій = відбиток
//! сертифіката. При першому знайомстві обидва екрани показують однаковий код (SAS).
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
pub mod wire;

pub use identity::{DeviceId, Identity};
pub use recv::{Choice, Handler, Offered, Receiver};
pub use send::{send, Ap, Limiter, Payload, Progress, SendError, SendOpts};

/// Порт khort. Не 53317, щоб не заважати LocalSend.
pub const PORT: u16 = 53318;
pub const CHUNK: u64 = 4 * 1024 * 1024;

/// Назви адаптерів і їхні адреси IPv4, без внутрішніх.
pub fn addresses() -> Vec<(String, std::net::IpAddr)> {
    if_addrs::get_if_addrs().unwrap_or_default().into_iter().filter(|i| i.ip().is_ipv4() && !i.is_loopback()).map(|i| { let ip = i.ip(); (i.name, ip) }).collect()
}
