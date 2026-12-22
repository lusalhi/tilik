#!/bin/bash
# Perangkai untuk versi macOS. cargo-zigbuild membuang "-force_load" kalau berkasnya ditulis di opsi berikutnya,
# padahal DuckDB memakainya. Di sini keduanya disatukan dulu, baru diteruskan.
set -euo pipefail
pilih=(); muat=
for a in "$@"; do
  if [ -n "$muat" ]; then
    pilih+=("-Wl,-force_load,${a#-Wl,}"); muat=
  elif [ "$a" = "-Wl,-force_load" ]; then
    muat=1
  else
    pilih+=("$a")
  fi
done
case " $* " in
  *" arm64 "*) sasaran=aarch64-macos.11.0-none ;;
  *) sasaran=x86_64-macos.11.0-none ;;
esac
exec cargo-zigbuild zig cc -- -g -fno-sanitize=all -target "$sasaran" "${pilih[@]}"
