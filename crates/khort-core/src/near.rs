//! Знайомство без спільної мережі: що саме khort каже в ефір через Bluetooth і Wi-Fi та як одна сторона кличе іншу у свою точку доступу.
//! Усе це лише підказка «спробуй тут». Справжність завжди перевіряє TLS, а нову людину підтверджує код.
use crate::DeviceId;

/// Мітка, за якою пристрій упізнають лише ті, хто вже знає його id. Щогодини інша, тож стежити за нею марно.
pub fn tag(id: &DeviceId, hour: u64) -> [u8; 16] {
    let h = blake3::Hasher::new_derive_key("khort 1 presence tag").update(&id.0).update(&hour.to_le_bytes()).finalize();
    h.as_bytes()[..16].try_into().unwrap()
}
pub fn hour() -> u64 { crate::engine::now() / 3600 }
/// Чия це мітка. n: скільки байтів мітки прийшло. Годинники можуть трохи розходитись.
pub fn whose(t: &[u8], ids: &[DeviceId]) -> Option<DeviceId> {
    if t.len() < 8 { return None; }
    let h = hour();
    ids.iter().copied().find(|i| [h, h.saturating_sub(1), h + 1].iter().any(|h| tag(i, *h).starts_with(t)))
}

/// Оголошення через Wi-Fi Direct: воно не займає мережу й не розриває звичайний Wi-Fi.
#[derive(Clone, PartialEq, Debug)]
pub enum Who { Open(DeviceId, String), Tag([u8; 16]) }
pub const OUI: [u8; 3] = [0x4b, 0x48, 0x52];
pub fn encode(w: &Who) -> Vec<u8> {
    match w {
        Who::Open(id, name) => {
            let mut n = name.as_str();
            while n.len() > 80 { let mut c = n.chars(); c.next_back(); n = c.as_str(); }
            [&[1, 0][..], &id.0, n.as_bytes()].concat()
        }
        Who::Tag(t) => [&[1, 1][..], t].concat(),
    }
}
pub fn decode(b: &[u8]) -> Option<Who> {
    match (b.first()?, b.get(1)?, &b[2..]) {
        (1, 0, r) if r.len() >= 32 => Some(Who::Open(DeviceId(r[..32].try_into().unwrap()), crate::names::plain(&String::from_utf8_lossy(&r[32..]), 60))),
        (1, 1, r) if r.len() == 16 => Some(Who::Tag(r.try_into().unwrap())),
        _ => None,
    }
}

const ABC: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
fn b32(b: &[u8]) -> String {
    let (mut o, mut v, mut n) = (String::new(), 0u32, 0);
    for x in b { v = v << 8 | *x as u32; n += 8; while n >= 5 { n -= 5; o.push(ABC[(v >> n & 31) as usize] as char); } }
    if n > 0 { o.push(ABC[(v << (5 - n) & 31) as usize] as char); }
    o
}
fn un32(s: &str) -> Option<Vec<u8>> {
    let (mut o, mut v, mut n) = (vec![], 0u32, 0);
    for c in s.bytes() { v = v << 5 | ABC.iter().position(|a| *a == c)? as u32; n += 5; if n >= 8 { n -= 8; o.push((v >> n) as u8); } }
    Some(o)
}
fn part(what: &str, nonce: &[u8], id: &DeviceId) -> [u8; 5] {
    let h = blake3::Hasher::new_derive_key("khort 1 call").update(what.as_bytes()).update(nonce).update(&id.0).finalize();
    h.as_bytes()[..5].try_into().unwrap()
}
fn pass(nonce: &[u8], secret: Option<&[u8; 32]>) -> String {
    let h = match secret { Some(k) => blake3::keyed_hash(k, nonce), None => blake3::Hasher::new_derive_key("khort 1 open call").update(nonce).finalize() };
    h.to_hex()[..24].to_string()
}
/// Назва й пароль точки доступу, якою `from` кличе `to`. Назва каже, кого кличуть, але лише тому, хто знає id.
/// Зі спільним секретом (довірені пристрої) пароль знають лише вони двоє.
pub fn call(from: &DeviceId, to: &DeviceId, secret: Option<&[u8; 32]>) -> (String, String) {
    let mut n: [u8; 6] = crate::wire::random()[..6].try_into().unwrap();
    n[0] = n[0] & 0xfe | secret.is_some() as u8;
    let b = [&n[..], &part("to", &n, to), &part("from", &n, from)].concat();
    (format!("khort-{}", b32(&b)), pass(&n, secret))
}
#[derive(Debug, PartialEq)]
pub struct Call { pub from: Option<DeviceId>, pub pass: String, /// Пароль зі спільного секрету: кличе справді довірений.
    pub sure: bool }
/// Чи кличе ця мережа Wi-Fi саме нас. known: усі, кого знаємо або бачимо поруч, із секретом, якщо він є.
pub fn called(ssid: &str, me: &DeviceId, known: &[(DeviceId, Option<[u8; 32]>)]) -> Option<Call> {
    let b = un32(ssid.strip_prefix("khort-").filter(|s| s.len() == 26)?)?;
    let n = &b[..6];
    if b.len() != 16 || b[6..11] != part("to", n, me) { return None; }
    let from = known.iter().find(|k| b[11..] == part("from", n, &k.0));
    if n[0] & 1 == 1 { let s = from?.1.as_ref()?; return Some(Call { from: Some(from?.0), pass: pass(n, Some(s)), sure: true }); }
    Some(Call { from: from.map(|k| k.0), pass: pass(n, None), sure: false })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_called_one_understands() {
        let id = |n| DeviceId([n; 32]);
        let k = [7; 32];
        for s in [None, Some(&k)] {
            let (ssid, p) = call(&id(1), &id(2), s);
            assert_eq!(ssid.len(), 32, "найбільша довжина назви Wi-Fi");
            assert_eq!(called(&ssid, &id(2), &[(id(9), None), (id(1), Some(k))]), Some(Call { from: Some(id(1)), pass: p, sure: s.is_some() }));
            assert!(called(&ssid, &id(3), &[(id(1), Some(k))]).is_none());
        }
        let (ssid, p) = call(&id(1), &id(2), Some(&k));
        assert!(called(&ssid, &id(2), &[(id(1), None)]).is_none(), "без секрету довіреному не вірять");
        assert_ne!(called(&ssid, &id(2), &[(id(1), Some([8; 32]))]).unwrap().pass, p);
        for bad in ["Home", "khort-ab12cd", "khort-", "khort-!!!!!!!!!!!!!!!!!!!!!!!!!!", "khort-яяяяяяяяяяяяя"] { assert!(called(bad, &id(2), &[]).is_none()); }
    }
    #[test]
    fn presence() {
        let id = DeviceId([3; 32]);
        for w in [Who::Open(id, "ПК у майстерні".into()), Who::Tag(tag(&id, hour()))] { assert_eq!(decode(&encode(&w)), Some(w)); }
        assert!(encode(&Who::Open(id, "я".repeat(300))).len() < 120);
        assert!(decode(&[]).is_none() && decode(&[1, 0, 5]).is_none() && decode(&[9; 60]).is_none());
        assert_eq!(whose(&tag(&id, hour())[..8], &[DeviceId([1; 32]), id]), Some(id));
        assert!(whose(&tag(&id, 5), &[id]).is_none() && whose(&[], &[id]).is_none());
    }
}
