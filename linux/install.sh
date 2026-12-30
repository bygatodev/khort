#!/bin/sh
# Ставить khort для поточного користувача, без прав адміністратора. ./install.sh --remove прибирає.
set -eu
cd "$(dirname "$0")"
B="$HOME/.local/bin"; S="${XDG_DATA_HOME:-$HOME/.local/share}"
if [ "${1:-}" = --remove ]; then
  rm -f "$B/khort" "$S/applications/khort.desktop" "$S/icons/hicolor/scalable/apps/khort.svg" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/khort.desktop"
  echo "khort прибрано. Налаштування лишились у ${XDG_CONFIG_HOME:-$HOME/.config}/khort"; exit
fi
mkdir -p "$B" "$S/applications" "$S/icons/hicolor/scalable/apps"
cp khort "$B/khort.new"; chmod 755 "$B/khort.new"; mv "$B/khort.new" "$B/khort"
sed "s|^Exec=khort|Exec=\"$B/khort\"|" khort.desktop > "$S/applications/khort.desktop"
cp khort.svg "$S/icons/hicolor/scalable/apps/khort.svg"
echo "Готово. khort є в меню програм."
