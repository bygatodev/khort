//! Окремий файл, бо сховище одне на процес.
use khort_core::{engine::*, vault, *};
use std::fs;
fn flip(b: &[u8]) -> Option<Vec<u8>> { Some(b.iter().map(|x| x ^ 0x5a).collect()) }
#[test]
fn secrets_are_sealed_and_old_files_move_over() {
    let d = std::env::temp_dir().join(format!("khort-v-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    let open = || Engine::start_on(&d, "А", d.join("got"), Box::new(NoPlatform), 0, 0).unwrap();
    let friend = DeviceId([9; 32]);
    // Версія без сховища.
    let e = open();
    let id = e.me.id;
    e.edit(friend, "Друг", |k| { k.trusted = true; k.secret = Some([1; 32]); });
    e.shutdown();
    drop(e);
    assert!(fs::read_to_string(d.join("devices.json")).unwrap().contains("Друг"));
    vault::set(vault::Vault { seal: flip, open: flip });
    let e = open();
    assert_eq!(e.me.id, id, "той самий пристрій після оновлення");
    assert!(e.trusted_ids().contains(&friend));
    assert!(vault::sealed(&fs::read(d.join("devices.json")).unwrap()), "шифрується одразу під час запуску");
    e.edit(friend, "Друг", |k| k.fav = true);
    e.send(&[friend], Payload::Text("таємниця".into()));
    e.shutdown();
    drop(e);
    for f in ["device.key", "devices.json", "queue.json"] { assert!(vault::sealed(&fs::read(d.join(f)).unwrap()), "{f}"); }
    let e = open();
    assert!(e.me.id == id && e.trusted_ids().contains(&friend) && e.queued().len() == 1);
    e.shutdown();
    let _ = fs::remove_dir_all(&d);
}
