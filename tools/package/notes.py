#!/usr/bin/env python3
"""Susun catatan rilis dari CHANGES.md, ditambah tabel unduhan dan sidik jari paketnya.

Pakai: notes.py --version   cetak versinya, dan gagal kalau CHANGES.md belum punya catatannya
       notes.py <folder>    cetak catatan untuk paket di folder itu
"""
import hashlib, os, re, sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
SISTEM = [("Windows 10 or 11, 64-bit", "Windows.zip"), ("macOS 14 or newer, Apple silicon and Intel", "Mac.zip"), ("Linux, 64-bit x86", "Linux.tar.gz")]
UNDUH = "https://github.com/lusalhi/tilik/releases/download"


def baca(nama):
    with open(os.path.join(ROOT, nama), encoding="utf-8") as f:
        return f.read()


def main():
    versi = re.search(r'^version = "(.+)"', baca("Cargo.toml"), re.M)[1]
    if not re.fullmatch(r"\d+\.\d+\.\d+", versi):
        sys.exit(f"versi {versi} tidak akan ditemukan oleh pembaruan otomatis, pakai bentuk 1.2.3")
    isi = re.search(rf"^## {re.escape(versi)}\n(.*?)(?=^## |\Z)", baca("CHANGES.md"), re.M | re.S)
    if not isi or not isi[1].strip():
        sys.exit(f"CHANGES.md belum punya catatan untuk {versi}")
    if sys.argv[1] == "--version":
        return print(versi)
    paket = [(s, f"Tilik-{versi}-{ujung}") for s, ujung in SISTEM]
    sidik = []
    for _, n in paket:
        with open(os.path.join(sys.argv[1], n), "rb") as f:
            sidik.append(f"{hashlib.sha256(f.read()).hexdigest()}  {n}")
    # Di CHANGES.md judulnya satu tingkat lebih dalam, karena semua versi ada di satu berkas.
    isi = re.sub(r"^###", "##", isi[1].strip(), flags=re.M)
    print(f"""{isi}

## Download

| System | File |
| --- | --- |
{chr(10).join(f"| {s} | [{n}]({UNDUH}/v{versi}/{n}) |" for s, n in paket)}

The programs are not signed by Microsoft or Apple, so Windows and macOS show a warning the first time. On Windows, extract the zip file and start the installer inside. When the warning appears, choose **More info**, then **Run anyway**. On macOS, try to open Tilik once and close the warning. Then go to **System Settings > Privacy & Security** and choose **Open Anyway**.

Database passwords are saved in the data folder without encryption.

## SHA-256

```
{chr(10).join(sidik)}
```""")


if __name__ == "__main__":
    main()
