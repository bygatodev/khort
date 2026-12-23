//! Захист файлів на диску. Операційна система шифрує їх для облікового запису користувача:
//! скопійовані на інший ПК вони нічого не дадуть. Без сховища (портативна версія, Linux) файли лишаються звичайними.
use std::{io, path::Path, sync::OnceLock};

#[derive(Clone, Copy)]
pub struct Vault { pub seal: fn(&[u8]) -> Option<Vec<u8>>, pub open: fn(&[u8]) -> Option<Vec<u8>> }
static VAULT: OnceLock<Vault> = OnceLock::new();
/// Викликати до запуску рушія.
pub fn set(v: Vault) { let _ = VAULT.set(v); }
const MARK: &[u8] = b"KHORT-SEALED-1\n";

pub fn seal(b: &[u8]) -> Vec<u8> {
    // Не вдалося зашифрувати: краще зберегти як є, ніж загубити довірені пристрої.
    match VAULT.get().and_then(|v| (v.seal)(b)) { Some(s) => [MARK, &s].concat(), None => b.to_vec() }
}
pub fn open(b: Vec<u8>) -> io::Result<Vec<u8>> {
    let Some(s) = b.strip_prefix(MARK) else { return Ok(b) };
    VAULT.get().and_then(|v| (v.open)(s)).ok_or_else(|| io::Error::new(io::ErrorKind::PermissionDenied, "файл зашифровано для іншого облікового запису"))
}
pub fn read(p: &Path) -> io::Result<Vec<u8>> { open(std::fs::read(p)?) }
pub fn sealed(b: &[u8]) -> bool { b.starts_with(MARK) }
pub fn active() -> bool { VAULT.get().is_some() }
