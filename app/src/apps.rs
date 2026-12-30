//! Інші програми на цьому ПК, яким Хорт дає канал до довірених. Зараз це лише Потік.
use khort_bridge::{deliver, host, Call, Host, Peer};
use khort_core::{engine::Engine, DeviceId};
use std::sync::{atomic::{AtomicBool, Ordering::SeqCst}, Arc};

pub const POTIK: &str = "potik";
/// Потік обізвався від часу запуску. Доки ні, у вікні про нього жодної згадки.
static HERE: AtomicBool = AtomicBool::new(false);
pub fn here() -> bool { HERE.load(SeqCst) }

struct Bridge(Arc<Engine>);
impl Host for Bridge {
    fn peers(&self, app: &str) -> Vec<Peer> {
        if app != POTIK { return vec![]; } HERE.store(true, SeqCst);
        self.0.devices().into_iter().filter(|d| d.trusted && !d.localsend).map(|d| Peer { id: d.id.to_string(), online: d.online() && d.addrs.iter().any(|a| !khort_core::discovery::is_bluetooth(a)), allowed: self.0.app_ok(d.id, app), name: d.name }).collect()
    }
    fn open(&self, app: &str, to: &str) -> Result<Call, String> {
        if app != POTIK { return Err("цієї програми Хорт не знає".into()); }
        let id = DeviceId::parse(to).ok_or("такого ПК Хорт не знає")?; let e = self.0.clone(); let mut c = e.app_open(id, app)?;
        // Заборона на цьому ПК теж діє посеред розмови.
        Ok(Box::new(move |q| { if !e.app_ok(id, POTIK) { return Err(std::io::ErrorKind::PermissionDenied.into()); } c(q) }))
    }
}
pub fn start(e: &Arc<Engine>) {
    // Ім'я вже зайняте: працює інша копія Хорта, їй і відповідати.
    let _ = host(Arc::new(Bridge(e.clone())));
    e.on_app(Arc::new(|id, name, app| if app == POTIK { deliver(app, &Peer { id: id.to_string(), name: name.into(), online: true, allowed: true }).ok() } else { None }));
}
