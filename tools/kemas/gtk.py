#!/usr/bin/env python3
"""Susun ulang daftar fungsi GTK di native/src/gtk.rs. Dipakai setelah versi nsh atau gtk4 berganti, di Linux, tanpa perlu GTK.

Pakai: gtk.py

Jendelanya dirangkai dengan daftar kosong, lalu semua fungsi yang dikeluhkan perangkainya dicatat.
"""
import os, re, subprocess, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
BERKAS = os.path.join(ROOT, "native/src/gtk.rs")
AWAL = "\nlate! {\n"


def tulis(kepala, nama):
    baris = [""]
    for n in nama:
        if len(baris[-1]) + len(n) > 190:
            baris.append("")
        baris[-1] += " " + n
    with open(BERKAS, "w") as f:
        f.write(kepala + AWAL + "".join(f"   {b}\n" for b in baris if b) + "}\n")


def main():
    lama = open(BERKAS).read()
    kepala = lama.split(AWAL)[0]
    try:
        tulis(kepala, [])
        h = subprocess.run(["cargo", "rustc", "--locked", "--manifest-path", "native/Cargo.toml", "--example", "jendela", "--", "-Clink-arg=-Wl,--error-limit=0"], cwd=ROOT, capture_output=True, text=True)
        nama = sorted(set(re.findall(r"undefined symbol: (\w+)", h.stderr)))
        aneh = [n for n in nama if not re.match(r"(g|gtk|gdk|gsk|pango|cairo|graphene|hb)_|Fc", n)]
        if not nama or aneh:
            sys.exit(f"daftarnya tidak bisa disusun, yang tidak dikenal: {aneh}\n{h.stderr[-3000:]}")
    except BaseException:
        with open(BERKAS, "w") as f:
            f.write(lama)
        raise
    tulis(kepala, nama)
    print(f"{len(nama)} fungsi")


if __name__ == "__main__":
    main()
