//! Показати номер пристрою з теки даних: для проб двох Хортів на одному ПК.
fn main() { let d = std::env::args().nth(1).expect("тека даних"); println!("{}", khort_core::engine::Engine::start_on(d.as_ref(), "x", std::env::temp_dir(), Box::new(khort_core::engine::NoPlatform), 0, 0).unwrap().me.id); }
