#!/bin/bash
# Kompilasi dan kemas Tilik untuk Windows, Linux, dan macOS dari satu komputer Linux.
# Pakai: bangun.sh [windows] [linux] [macos]   (tanpa pilihan berarti semuanya)
set -euo pipefail
cd "$(dirname "$0")/../.."
apa=("$@"); [ ${#apa[@]} -eq 0 ] && apa=(windows linux macos)
hasil="${CARGO_TARGET_DIR:-$PWD/target}"
pilih=()
for s in "${apa[@]}"; do
  case "$s" in
    windows)
      CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc cargo build --release --locked --target x86_64-pc-windows-gnu --target-dir "$hasil/kemas-windows"
      pilih+=(--windows "$hasil/kemas-windows/x86_64-pc-windows-gnu/release/tilik.exe") ;;
    linux)
      # glibc 2.17 supaya jalan juga di distro lama.
      cargo zigbuild --release --locked --target x86_64-unknown-linux-gnu.2.17 --target-dir "$hasil/kemas-linux"
      pilih+=(--linux "$hasil/kemas-linux/x86_64-unknown-linux-gnu/release/tilik") ;;
    macos)
      bash tools/kemas/macos/bangun-app.sh "$hasil/kemas-macos"
      pilih+=(--macos "$hasil/kemas-macos/Tilik.app") ;;
    *) echo "sistem \"$s\" tidak dikenal"; exit 1 ;;
  esac
done
python3 tools/kemas/lisensi.py
python3 tools/kemas/kemas.py "${pilih[@]}"
