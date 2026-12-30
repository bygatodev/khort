//! Сусід для проб: peer <теку даних> <назва> [файл | text:… для надсилання першому знайденому | chat: розмова для перевірки вікна чату] [МБ/с] [назва отримувача]. Усе приймає й довіряє.
use khort_core::{engine::*, Payload};
use std::{path::PathBuf, time::Duration};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = PathBuf::from(&a[1]);
    let e = Engine::start_on(&d, &a[2], d.join("got"), Box::new(NoPlatform), 0, 0).unwrap();
    if let Some(l) = a.get(4) { e.set(Settings { limit: true, limit_mb: l.parse().unwrap(), localsend: false, ..e.settings() }); }
    let (mut sent, mut said) = (false, 0);
    loop {
        std::thread::sleep(Duration::from_millis(300));
        if e.meeting().is_some_and(|m| matches!(m.state, Pair::Code(_))) { e.meeting_answer(true); }
        while let Some(u) = e.with_request(|r| r.uid) { e.answer(u, Reply::yes(true)); }
        if a.get(3).is_some_and(|w| w == "chat") {
            for id in e.trusted_ids() {
                let c = e.chat(id);
                if said == 0 && e.device(id).is_some_and(|d| d.online()) { for t in ["Привіт! Креслення готові, забирай: https://example.com/krip.pdf", "Кріплення друкуємо завтра о 9", "це зайве"] { e.say(id, t); } said = 1; }
                if said == 1 && c.iter().filter(|m| m.out && m.ok).count() == 3 { e.amend(id, &c[1].id, "Кріплення друкуємо завтра о 10"); e.erase(id, &c[2].id); said = 2; }
                if let (2, Some(m)) = (said, c.iter().find(|m| !m.out && m.file.is_none())) { e.say_to(id, "Так, саме воно", Some(m.id.clone())); said = 3; }
            }
        } else if let (false, Some(w)) = (sent, a.get(3).filter(|w| *w != "-")) {
            if let Some(x) = e.devices().iter().find(|x| x.online() && !x.localsend && a.get(5).is_none_or(|n| x.name == *n)) {
                sent = true;
                e.send(&[x.id], match w.strip_prefix("text:") { Some(t) => Payload::Text(t.into()), None => Payload::Files(vec![w.into()]) });
            }
        }
        for t in e.transfers() { eprintln!("{} {:?} {}/{} {}", t.name, t.state, t.done, t.total, t.why); }
    }
}
