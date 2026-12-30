#!/usr/bin/env bash
# Пакети для Linux: .deb, AppImage і .tar.gz. Потрібні: rust, cargo-zigbuild із zig, squashfs-tools, dpkg-deb.
#   ARCH=x86_64 (звичайно) або aarch64; RUNTIME - файл type2-runtime для AppImage (github.com/AppImage/type2-runtime)
# Збираємо проти glibc 2.31: працює на Debian 11, Ubuntu 20.04 і новіших.
set -euo pipefail
cd "$(dirname "$0")/.."
ARCH="${ARCH:-x86_64}"; T="$ARCH-unknown-linux-gnu"; D=amd64; [ "$ARCH" = aarch64 ] && D=arm64
V="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo zigbuild --release --target "$T.2.31" -p khort
B="$CARGO_TARGET_DIR/$T/release/khort"; O="$PWD/out"; W="$(mktemp -d)"; mkdir -p "$O"; trap 'rm -r "$W"' EXIT
R="$W/root"
install -Dm755 "$B" "$R/usr/bin/khort"
install -Dm644 linux/khort.desktop "$R/usr/share/applications/khort.desktop"
install -Dm644 assets/logo.svg "$R/usr/share/icons/hicolor/scalable/apps/khort.svg"
install -Dm644 linux/ufw "$R/etc/ufw/applications.d/khort"
install -Dm644 linux/firewalld.xml "$R/usr/lib/firewalld/services/khort.xml"
install -Dm644 LICENSE "$R/usr/share/doc/khort/copyright"
install -Dm644 LICENSES.txt "$R/usr/share/doc/khort/LICENSES.txt"
# .deb
mkdir -p "$R/DEBIAN"
cat > "$R/DEBIAN/control" <<C
Package: khort
Version: $V
Architecture: $D
Maintainer: gato <noreply@github.com>
Installed-Size: $(du -sk "$R/usr" | cut -f1)
Section: net
Priority: optional
Depends: libc6 (>= 2.31), libgl1, libx11-6, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: xdg-desktop-portal, pkexec | policykit-1
Homepage: https://github.com/bygatodev/khort
Description: Send files between your devices
 Encrypted transfer of files, folders and messages between computers and
 phones over the local network. No servers, no accounts.
C
echo /etc/ufw/applications.d/khort > "$R/DEBIAN/conffiles"
dpkg-deb --root-owner-group -Zxz -b "$R" "$O/khort_${V}_$D.deb" >/dev/null
# .tar.gz
P="$W/khort-$V-linux-$ARCH"; mkdir -p "$P"
cp "$B" linux/khort.desktop linux/install.sh LICENSE LICENSES.txt "$P/"; cp assets/logo.svg "$P/khort.svg"; chmod 755 "$P/install.sh"
tar -C "$W" --owner=0 --group=0 -czf "$O/khort-$V-linux-$ARCH.tar.gz" "$(basename "$P")"
# AppImage: готовий запускач і стиснута тека
if [ -n "${RUNTIME:-}" ]; then
  A="$W/app"; mkdir -p "$A/usr/bin"; cp "$B" "$A/usr/bin/"; cp linux/khort.desktop "$A/"; cp assets/logo.svg "$A/khort.svg"; ln -s khort.svg "$A/.DirIcon"; cp LICENSES.txt "$A/"
  printf '#!/bin/sh\nexec "$(dirname "$(readlink -f "$0")")/usr/bin/khort" "$@"\n' > "$A/AppRun"; chmod 755 "$A/AppRun"
  mksquashfs "$A" "$W/fs" -root-owned -noappend -comp zstd -quiet -no-progress >/dev/null
  cat "$RUNTIME" "$W/fs" > "$O/khort-$V-$ARCH.AppImage"; chmod 755 "$O/khort-$V-$ARCH.AppImage"
fi
ls -la "$O"
