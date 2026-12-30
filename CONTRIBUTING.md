# Contributing

Bug reports are welcome in English and Ukrainian. Before sending code, run `cargo test --release --workspace`; every Ukrainian string needs an English pair in `app/src/words.rs`.

# Як випустити нову версію

Ключі підпису є лише в автора: ні в коді, ні на GitHub їх немає. `assets/update.pub` містить лише відкриті ключі: основний і запасний.

1. Змінити версію в `Cargo.toml`, `crates/setup/Cargo.toml` і `android/Cargo.toml`, оновити `assets/news.txt` і `CHANGELOG.md`. Якщо змінилися бібліотеки, запустити `python3 tools/licenses.py`.
2. Зібрати все: `build.sh` (Windows), `android/build.sh` (без ключа виходить непідписаний APK), `linux/build.sh` для `x86_64` і `aarch64`, а тоді `python3 tools/release.py vX.Y.Z`. Усе складеться в `out/release`.
3. Підписати теку `out/release` програмою підпису автора. Вона читає `release.txt` і додає `khort-android.apk`, `khort-setup.sig`, `khort-files.sig` і `SHA256SUMS.txt`. Ключ Android завжди той самий, інакше телефони не приймуть оновлення.
4. Перевірити інсталятор на своєму ПК.
5. Надіслати код на GitHub і створити випуск `vX.Y.Z` з текстом із `out/notes.md`. Додати всі файли з теки, крім `release.txt` і `khort-android-unsigned.apk`. Встановлені програми побачать нову версію протягом доби.

Без `khort-setup.sig` про нову версію не дізнається Windows, без `khort-files.sig` - Linux і Android.

**Actions → Release → Run workflow** збирає ті самі файли для Windows і Linux на GitHub у чернетку, щоб перевірити збірку без свого ПК.
