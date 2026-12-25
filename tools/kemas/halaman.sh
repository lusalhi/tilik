#!/bin/bash
# Rangkai halaman Tilik untuk browser serta jendela macOS dan Linux ke native/page/dist. Harus ada sebelum Tilik dikompilasi.
# Pakai: halaman.sh [quick]   (quick: jauh lebih cepat dirangkai, tapi berkasnya lebih besar)
# Butuh: rustup target add wasm32-unknown-unknown
set -euo pipefail
cd "$(dirname "$0")/../../native/page"
cara="${1:-release}"
target="${PAGE_TARGET_DIR:-$PWD/target}"
cargo build --locked --profile "$cara" --target wasm32-unknown-unknown --target-dir "$target"
# nsh.js yang menggambar halamannya diambil dari paket yang sama versinya dengan yang baru dikompilasi.
nsh=$(cargo metadata --locked --format-version 1 --filter-platform wasm32-unknown-unknown | python3 -c 'import json, os, sys; print(next(os.path.dirname(p["manifest_path"]) for p in json.load(sys.stdin)["packages"] if p["name"] == "nsh-platform-web"))')
mkdir -p dist
rm -f dist/*
cp site/* dist/
gzip -9nc "$target/wasm32-unknown-unknown/$cara/tilik_page.wasm" > dist/tilik.wasm.gz
gzip -9nc "$nsh/web/nsh.js" > dist/nsh.js.gz
gzip -9nc ../../THIRD-PARTY-LICENSES.txt > dist/LICENSES.txt.gz
ls -l dist
