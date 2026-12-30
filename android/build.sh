#!/usr/bin/env bash
# Збирає Khort.apk. Потрібні: Rust із ціллю Android, NDK r28, SDK build-tools 35, платформа 35, JDK 17+.
#   ANDROID_NDK_ROOT, BUILD_TOOLS, PLATFORM - теки NDK, build-tools і platforms/android-35
#   ABI=arm64-v8a (звичайно) або x86_64; TRIAL=1 - пробна версія поруч зі звичайною
#   KHORT_KEY, KHORT_KEY_PASS - сховище ключів і пароль; без них APK непідписаний
set -euo pipefail
cd "$(dirname "$0")"
: "${ANDROID_NDK_ROOT:?}" "${BUILD_TOOLS:?}" "${PLATFORM:?}"
ABI="${ABI:-arm64-v8a}"; T=aarch64-linux-android; [ "$ABI" = x86_64 ] && T=x86_64-linux-android
B="$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin"; U="${T//-/_}"
export "CC_$U=$B/${T}26-clang" "CXX_$U=$B/${T}26-clang++" "AR_$U=$B/llvm-ar" "CARGO_TARGET_${U^^}_LINKER=$B/${T}26-clang"
[ -n "${TRIAL:-}" ] && export KHORT_TRIAL=1
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --release --target "$T"
O="$CARGO_TARGET_DIR/apk-$ABI"; rm -rf "$O"; mkdir -p "$O/classes" "$O/gen" "$O/lib/$ABI"
VER="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"; IFS=. read -r a b c <<< "$VER"
cp AndroidManifest.xml "$O/"; cp -r res "$O/res"
if [ -n "${TRIAL:-}" ]; then sed -i 's/dev\.bygato\.khort\.files/dev.bygato.khort.proba.files/' "$O/AndroidManifest.xml"; sed -i 's/>khort</>khort проба</' "$O/res/values/app.xml"; sed -i 's/>khort</>khort trial</' "$O/res/values-en/app.xml"; fi
"$BUILD_TOOLS/aapt2" compile --dir "$O/res" -o "$O/res.zip"
"$BUILD_TOOLS/aapt2" link -o "$O/raw.apk" -I "$PLATFORM/android.jar" --java "$O/gen" --manifest "$O/AndroidManifest.xml" ${TRIAL:+--rename-manifest-package dev.bygato.khort.proba} --version-name "$VER" --version-code "$((a * 10000 + b * 100 + c))${BUILD:-00}" "$O/res.zip"
javac -nowarn -Xlint:-options -source 11 -target 11 -classpath "$PLATFORM/android.jar" -d "$O/classes" java/dev/bygato/khort/*.java $(find "$O/gen" -name '*.java')
"$BUILD_TOOLS/d8" --release --min-api 26 --lib "$PLATFORM/android.jar" --output "$O" $(find "$O/classes" -name '*.class')
cp "$CARGO_TARGET_DIR/$T/release/libkhort.so" "$O/lib/$ABI/"
(cd "$O" && zip -q -9 raw.apk classes.dex "lib/$ABI/libkhort.so")
"$BUILD_TOOLS/zipalign" -f -P 16 4 "$O/raw.apk" "$O/aligned.apk"
if [ -z "${KHORT_KEY:-}" ]; then mv "$O/aligned.apk" "$O/Khort-unsigned.apk"; echo "$O/Khort-unsigned.apk"; exit; fi
"$BUILD_TOOLS/apksigner" sign --ks "$KHORT_KEY" --ks-pass env:KHORT_KEY_PASS --out "$O/Khort.apk" "$O/aligned.apk"
"$BUILD_TOOLS/apksigner" verify "$O/Khort.apk"; echo "$O/Khort.apk"
