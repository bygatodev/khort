//! Захищений режим: як довірені впізнають одне одного, нічого не кажучи стороннім.
//! Усе тримається на спільному ключі пари, який обидва отримали під час знайомства. Забутий пристрій ключа вже не має.
use crate::DeviceId;
use std::{collections::HashMap, sync::Mutex};

/// Що вміє пристрій. Старі версії цього поля не надсилають, тож у них нуль.
pub const KNOCK: u32 = 1;
pub const CHAT: u32 = 2;
/// Уміє подзвонити назад і сказати, чи пускає нас брандмауер.
pub const BACK: u32 = 4;
/// Уміє виправляти й видаляти повідомлення та відповідати на конкретне.
pub const AMEND: u32 = 8;
pub const FEATS: u32 = KNOCK | CHAT | BACK | AMEND;

/// Стукіт, яким починається з'єднання. Для стороннього це 56 випадкових байтів.
pub const LEN: usize = 56;
/// Перший байт TLS. Стукіт із нього ніколи не починається, тож їх не сплутати.
pub const TLS: u8 = 0x16;
/// На скільки можуть розходитись годинники.
const SKEW: u64 = 2 * 3600;

/// Ключ із разового слова в QR-коді: постукати може лише той, хто код бачив.
pub fn word(w: &str) -> [u8; 32] { *blake3::Hasher::new_derive_key("khort 2 invite").update(w.as_bytes()).finalize().as_bytes() }
/// Відбиток ключа: порівняти, чи він однаковий, не показуючи самого ключа.
pub fn print(k: &[u8; 32]) -> [u8; 32] { *blake3::Hasher::new_derive_key("khort 2 pair key print").update(k).finalize().as_bytes() }
fn mac(k: &[u8; 32], nonce: &[u8], time: &[u8; 8], to: &DeviceId) -> blake3::Hash { let mut h = blake3::Hasher::new_keyed(k); for x in [&b"knock"[..], nonce, time, &to.0] { h.update(x); } h.finalize() }
fn veil(k: &[u8; 32], nonce: &[u8], t: [u8; 8]) -> [u8; 8] { let mut h = blake3::Hasher::new_keyed(k); h.update(b"time").update(nonce); let m = h.finalize(); std::array::from_fn(|i| t[i] ^ m.as_bytes()[i]) }
fn knock_at(k: &[u8; 32], to: &DeviceId, time: u64) -> [u8; LEN] {
    let mut n: [u8; 16] = crate::wire::random()[..16].try_into().unwrap();
    while n[0] == TLS { n[0] = crate::wire::random()[0]; }
    let t = time.to_le_bytes();
    let mut o = [0; LEN];
    o[..16].copy_from_slice(&n);
    o[16..24].copy_from_slice(&veil(k, &n, t));
    o[24..].copy_from_slice(mac(k, &n, &t, to).as_bytes());
    o
}
pub fn knock(k: &[u8; 32], to: &DeviceId) -> [u8; LEN] { knock_at(k, to, crate::engine::now()) }

/// Хто стукає. Підслуханий стукіт удруге не діє.
#[derive(Default)]
pub struct Door(Mutex<HashMap<[u8; 16], u64>>);
impl Door {
    pub fn open<T: Copy>(&self, f: &[u8; LEN], me: &DeviceId, keys: &[(T, [u8; 32])]) -> Option<T> {
        let n: [u8; 16] = f[..16].try_into().unwrap();
        for (who, k) in keys {
            let t = veil(k, &n, f[16..24].try_into().unwrap());
            // Порівняння хешів у blake3 не залежить від вмісту за часом.
            if mac(k, &n, &t, me) != *<&[u8; 32]>::try_from(&f[24..]).unwrap() { continue; }
            let (t, now) = (u64::from_le_bytes(t), crate::engine::now());
            if t.abs_diff(now) > SKEW { return None; }
            let mut g = self.0.lock().unwrap();
            g.retain(|_, at| at.abs_diff(now) <= 2 * SKEW);
            return g.insert(n, t).is_none().then_some(*who);
        }
        None
    }
}

/// Мітка пристрою `from` для одного знайомого. Без ключа пари її не обчислити й не впізнати, щогодини вона інша.
pub fn tag(k: &[u8; 32], from: &DeviceId, hour: u64) -> [u8; 16] {
    let mut h = blake3::Hasher::new_keyed(k);
    h.update(b"tag").update(&from.0).update(&hour.to_le_bytes());
    h.finalize().as_bytes()[..16].try_into().unwrap()
}
pub fn whose(t: &[u8], keys: &[(DeviceId, [u8; 32])]) -> Option<DeviceId> {
    if t.len() < 8 { return None; }
    let h = crate::near::hour();
    keys.iter().find(|(i, k)| [h, h.saturating_sub(1), h + 1].iter().any(|h| tag(k, i, *h).starts_with(t))).map(|x| x.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_right_key_opens_once() {
        let (me, other) = (DeviceId([1; 32]), DeviceId([2; 32]));
        let keys = [('а', [3; 32]), ('б', [4; 32])];
        let d = Door::default();
        for _ in 0..600 { assert_ne!(knock(&[4; 32], &me)[0], TLS); }
        let f = knock(&[4; 32], &me);
        assert_eq!(d.open(&f, &me, &keys), Some('б'));
        assert_eq!(d.open(&f, &me, &keys), None, "підслухане вдруге");
        assert_eq!(d.open(&knock(&[4; 32], &other), &me, &keys), None, "стукали не до нас");
        assert_eq!(d.open(&knock(&[5; 32], &me), &me, &keys), None);
        assert_eq!(d.open(&knock_at(&[3; 32], &me, crate::engine::now() - SKEW - 60), &me, &keys), None, "старе");
        assert_eq!(d.open(&knock_at(&[3; 32], &me, crate::engine::now() + 3000), &me, &keys), Some('а'), "годинники розходяться");
        for i in 0..LEN { let mut f = knock(&[3; 32], &me); f[i] ^= 1; assert_eq!(d.open(&f, &me, &keys), None); }
    }
    #[test]
    fn tags_need_the_pair_key() {
        let (a, b, h) = (DeviceId([1; 32]), DeviceId([2; 32]), crate::near::hour());
        assert_eq!(whose(&tag(&[7; 32], &a, h)[..8], &[(b, [9; 32]), (a, [7; 32])]), Some(a));
        assert_eq!(whose(&tag(&[7; 32], &a, h), &[(a, [8; 32])]), None);
        assert_eq!(whose(&tag(&[7; 32], &a, h - 3), &[(a, [7; 32])]), None);
        assert_ne!(tag(&[7; 32], &a, h), tag(&[7; 32], &b, h), "двоє в парі звучать по-різному");
    }
}
