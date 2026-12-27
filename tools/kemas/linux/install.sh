#!/bin/sh
# Adds Tilik to this user's applications menu. Does not need sudo.
set -eu
from=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
share="${XDG_DATA_HOME:-$HOME/.local/share}"
program="$HOME/.local/bin/tilik"
menu="$share/applications/tilik.desktop"
icon="$share/icons/hicolor/512x512/apps/tilik.png"

case "${1:-}" in
  --remove|--lepas)
    rm -f "$program" "$menu" "$icon"
    echo "Tilik was removed from the menu. Your data is still in $share/tilik."
    exit 0 ;;
  "") ;;
  *) echo "Usage: ./install.sh [--remove]"; exit 1 ;;
esac

mkdir -p "$(dirname "$program")" "$(dirname "$menu")" "$(dirname "$icon")"
# Written under a temporary name first, because a running program can't be overwritten.
cp "$from/tilik" "$program.new" && chmod 755 "$program.new" && mv -f "$program.new" "$program"
cp "$from/tilik.png" "$icon"
cat > "$menu" <<ENTRY
[Desktop Entry]
Type=Application
Name=Tilik
Comment=Explore and chart the data on your own computer
Exec="$program"
Icon=tilik
Terminal=false
StartupNotify=true
StartupWMClass=tilik
Categories=Office;Database;
ENTRY
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$share/applications" >/dev/null 2>&1 || true
echo "Done. Look for \"Tilik\" in your applications menu."
if ! { ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null; } | grep -q 'libwebkit2gtk-4\.[01]\.so'; then
  echo "WebKitGTK was not found, so Tilik will open in your browser. README.txt explains how to get its own window."
fi
