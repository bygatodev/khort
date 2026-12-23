# Contributing

Bug reports are welcome in English and Ukrainian. Before sending code, run `cargo test --release --workspace`; every Ukrainian string needs an English pair in `app/src/words.rs`.

# Як випустити нову версію

Разово: запустити `khort-key.exe` (тека `crates/key`), створений `update.pub` покласти в `assets/update.pub`. Файл `khort-update.key` лишається тільки в автора.

1. Змінити версію в `Cargo.toml` і `crates/setup/Cargo.toml`, оновити `assets/news.txt` і `CHANGELOG.md`. Якщо змінилися бібліотеки, запустити `python3 tools/licenses.py`.
2. Надіслати зміни на GitHub, відкрити **Actions → Release** і натиснути **Run workflow**. Через 15-30 хвилин з'явиться чернетка випуску.
3. Завантажити з чернетки `khort-setup.exe` і `khort-setup.txt` в одну теку, перевірити інсталятор на своєму ПК.
4. Перетягнути `khort-setup.exe` на `khort-key.exe`. Поруч з'явиться `khort-setup.sig`.
5. Додати `khort-setup.sig` до чернетки й натиснути **Publish release**. Встановлені програми побачать нову версію протягом доби.

Без `khort-setup.sig` програми про нову версію не дізнаються.
