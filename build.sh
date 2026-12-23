#!/bin/bash
# Збірка для Windows на Linux: rustup target x86_64-pc-windows-gnu, mingw-w64. Результат у out/.
set -e
cd "$(dirname "$0")"
T=x86_64-pc-windows-gnu
cargo build --release --locked --target $T -p khort
(cd crates/setup && cargo build --release --locked --target $T)
mkdir -p out && cp target/$T/release/khort.exe crates/setup/target/$T/release/khort-setup.exe out/
