#!/bin/bash
# Bangun Tilik.app untuk Apple Silicon dan Intel dari Linux. Pakai: bangun-app.sh <folder hasil>
# Butuh cargo-zigbuild, zig, dan rcodesign (cargo install apple-codesign).
set -euo pipefail
hasil=$(mkdir -p "$1" && cd "$1" && pwd)
cd "$(dirname "$0")/../../.."
sini="$PWD/tools/kemas/macos"
export MACOSX_DEPLOYMENT_TARGET=11.0
export CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER="$sini/perangkai.sh" CARGO_TARGET_X86_64_APPLE_DARWIN_LINKER="$sini/perangkai.sh"
for t in aarch64-apple-darwin x86_64-apple-darwin; do
  cargo zigbuild --release --locked --target "$t" --target-dir "$hasil"
done
app="$hasil/Tilik.app"
rm -rf "$app"; mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
rcodesign macho-universal-create -o "$app/Contents/MacOS/tilik" "$hasil"/{aarch64,x86_64}-apple-darwin/release/tilik
chmod 755 "$app/Contents/MacOS/tilik"
versi=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
sed "s/@VERSI@/$versi/g" "$sini/Info.plist" > "$app/Contents/Info.plist"
cp assets/tilik.icns "$app/Contents/Resources/tilik.icns"
# Tanda tangan ad-hoc: tanpa ini Mac dengan Apple Silicon menolak menjalankannya.
rcodesign sign "$app"
