#!/bin/bash
# Kompilasi dan kemas Tilik untuk Windows, Linux, dan macOS dari satu komputer Linux.
# Pakai: build.sh [windows] [linux] [macos]   (tanpa pilihan berarti semuanya)
# PAGE=ready: native/page/dist sudah dirangkai, jadi tidak dirangkai lagi.
set -euo pipefail
cd "$(dirname "$0")/../.."
apa=("$@"); [ ${#apa[@]} -eq 0 ] && apa=(windows linux macos)
hasil="${CARGO_TARGET_DIR:-$PWD/target}"
python3 tools/package/licenses.py
[ "${PAGE:-}" = ready ] || bash tools/package/page.sh
pilih=()
for s in "${apa[@]}"; do
  case "$s" in
    windows)
      # DuckDB butuh kompiler C++ dengan utas POSIX dan berkas objek ukuran besar.
      export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc-posix CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++-posix AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar
      export CXXFLAGS_x86_64_pc_windows_gnu="-Wa,-mbig-obj" CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc-posix
      cargo build --release --locked --target x86_64-pc-windows-gnu --target-dir "$hasil/package-windows"
      pilih+=(--windows "$hasil/package-windows/x86_64-pc-windows-gnu/release/tilik.exe") ;;
    linux)
      # glibc 2.17 supaya jalan juga di distro lama.
      cargo zigbuild --release --locked --target x86_64-unknown-linux-gnu.2.17 --target-dir "$hasil/package-linux"
      pilih+=(--linux "$hasil/package-linux/x86_64-unknown-linux-gnu/release/tilik") ;;
    macos)
      bash tools/package/macos/build-app.sh "$hasil/package-macos"
      pilih+=(--macos "$hasil/package-macos/Tilik.app") ;;
    *) echo "sistem \"$s\" tidak dikenal"; exit 1 ;;
  esac
done
python3 tools/package/pack.py "${pilih[@]}"
