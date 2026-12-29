#!/bin/sh
# Adds Tilik to this user's applications menu. Does not need sudo.
set -eu
from=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
share="${XDG_DATA_HOME:-$HOME/.local/share}"
program="$HOME/.local/bin/tilik"
menu="$share/applications/tilik.desktop"
icon="$share/icons/hicolor/512x512/apps/tilik.png"

# Tells the desktop what Tilik can open: the tilik:// links of shared slides.
refresh() {
  command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$share/applications" >/dev/null 2>&1 || true
}

case "${1:-}" in
  --remove|--lepas)
    rm -f "$program" "$menu" "$icon"
    refresh
    echo "Tilik was removed from the menu. Your data is still in $share/tilik."
    exit 0 ;;
  "") ;;
  *) echo "Usage: ./install.sh [--remove]"; exit 1 ;;
esac

mkdir -p "$(dirname "$program")" "$(dirname "$menu")" "$(dirname "$icon")"
# Written under a temporary name first, because a running program can't be overwritten.
cp "$from/tilik" "$program.new" && chmod 755 "$program.new" && mv -f "$program.new" "$program"
cp "$from/tilik.png" "$icon"
# Desktops without GNOME, KDE and the like can't open links with a quoted program.
case "$program" in
  *[!A-Za-z0-9/._-]*) run="\"$program\"" ;;
  *) run="$program" ;;
esac
cat > "$menu" <<ENTRY
[Desktop Entry]
Type=Application
Name=Tilik
Comment=Explore and chart the data on your own computer
Exec=$run %u
MimeType=x-scheme-handler/tilik;
Icon=tilik
Terminal=false
StartupNotify=true
StartupWMClass=tilik
Categories=Office;Database;
ENTRY
refresh
echo "Done. Look for \"Tilik\" in your applications menu."
if ! { ldconfig -p 2>/dev/null || /sbin/ldconfig -p 2>/dev/null; } | grep -q 'libgtk-4\.so\.1'; then
  echo "GTK 4 was not found, so Tilik will open in your browser. README.txt explains how to get its own window."
fi
