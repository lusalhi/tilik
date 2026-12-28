#!/usr/bin/env python3
"""Taruh paket rilis di tempat cadangan, https://tilik.lusalhi.dev, untuk orang yang jaringannya memblokir GitHub.

Pakai: mirror.py --check     pastikan kuncinya cocok dengan update-key.txt, dan berkas kecil bisa diunggah lalu diunduh lagi
       mirror.py <folder>    unggah paket di folder itu, lalu pastikan bisa diunduh lagi

Isinya bucket R2: paket di <versi>/, dan latest.txt yang menyebut versi terbaru. Baris pertamanya tanda tangan Ed25519 untuk sisanya.
Yang membacanya src/update.rs. Rahasianya dari lingkungan: UPDATE_KEY (kunci PEM), R2_ACCOUNT_ID, AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY.
"""
import hashlib, json, os, secrets, subprocess, sys, tempfile, time, urllib.request

SINI = os.path.dirname(os.path.abspath(__file__))
ALAMAT = "https://tilik.lusalhi.dev"
BUCKET = "tilik-releases"
PERLU = ("UPDATE_KEY", "R2_ACCOUNT_ID", "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY")


def openssl(kunci, *pilihan):
    """Jalankan openssl dengan kunci rahasianya di berkas yang langsung dibuang."""
    with tempfile.TemporaryDirectory() as t:
        p = os.path.join(t, "key.pem")
        with open(os.open(p, os.O_WRONLY | os.O_CREAT, 0o600), "w") as f:
            f.write(kunci.strip() + "\n")
        return subprocess.run(["openssl", *(p if x == "KUNCI" else x for x in pilihan)], check=True, capture_output=True).stdout


def publik(kunci):
    # 32 byte terakhir dari bentuk DER adalah kuncinya sendiri.
    return openssl(kunci, "pkey", "-in", "KUNCI", "-pubout", "-outform", "DER")[-32:].hex()


def tanda(kunci, isi):
    with tempfile.NamedTemporaryFile() as f:
        f.write(isi)
        f.flush()
        return openssl(kunci, "pkeyutl", "-sign", "-inkey", "KUNCI", "-rawin", "-in", f.name).hex()


def daftar(kunci, versi, folder, paket):
    berkas = {}
    for n in paket:
        with open(os.path.join(folder, n), "rb") as f:
            isi = f.read()
        berkas[n] = {"size": len(isi), "sha256": hashlib.sha256(isi).hexdigest()}
    isi = json.dumps({"version": versi, "files": berkas}, separators=(",", ":")) + "\n"
    return f"{tanda(kunci, isi.encode())}\n{isi}", berkas


def periksa():
    if kurang := [n for n in PERLU if not os.environ.get(n)]:
        sys.exit(f"::error::Missing secrets for the backup server: {', '.join(kurang)}")
    with open(os.path.join(SINI, "update-key.txt")) as f:
        if publik(os.environ["UPDATE_KEY"]) != f.read().strip():
            sys.exit("::error::UPDATE_KEY doesn't match tools/package/update-key.txt")


def unggah(dari, ke, simpan):
    lingkungan = {**os.environ, "AWS_DEFAULT_REGION": "auto", "AWS_REQUEST_CHECKSUM_CALCULATION": "when_required", "AWS_RESPONSE_CHECKSUM_VALIDATION": "when_required"}
    subprocess.run(["aws", "s3", "cp", dari, f"s3://{BUCKET}/{ke}", "--endpoint-url", f"https://{os.environ['R2_ACCOUNT_ID']}.r2.cloudflarestorage.com", "--cache-control", simpan, "--only-show-errors"], check=True, env=lingkungan)


def unduh(jalur):
    with urllib.request.urlopen(urllib.request.Request(f"{ALAMAT}/{jalur}", headers={"User-Agent": "Tilik"}), timeout=120) as r:
        return r.read()


def tulis(isi, ke):
    """Unggah teks yang sering berganti, lalu tunggu sampai alamat umumnya menampilkannya."""
    with tempfile.TemporaryDirectory() as t:
        p = os.path.join(t, "isi.txt")
        with open(p, "w", newline="\n") as f:
            f.write(isi)
        unggah(p, ke, "no-cache")
    for i in range(12):
        if i:
            time.sleep(10)
        try:
            if unduh(ke) == isi.encode():
                return
        except OSError as e:
            print(f"{ALAMAT}/{ke}: {e}", file=sys.stderr)
    sys.exit(f"::error::{ALAMAT}/{ke} doesn't show what was uploaded")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    periksa()
    if sys.argv[1] == "--check":
        # Dicoba sungguhan sebelum rilisnya terbit: isi rahasia yang salah baru ketahuan saat dipakai.
        tulis(f"{secrets.token_hex(16)}\n", "check.txt")
        return print(f"{ALAMAT} can be updated")
    folder = sys.argv[1]
    versi = subprocess.run([sys.executable, os.path.join(SINI, "notes.py"), "--version"], check=True, capture_output=True, text=True).stdout.strip()
    paket = [f"Tilik-{versi}-{ujung}" for ujung in ("Windows.zip", "Linux.tar.gz", "Mac.zip")]
    isi, berkas = daftar(os.environ["UPDATE_KEY"], versi, folder, paket)
    # Paketnya lebih dulu, supaya daftarnya tidak pernah menyebut yang belum ada.
    for n in paket:
        unggah(os.path.join(folder, n), f"{versi}/{n}", "public, max-age=31536000, immutable")
    for n in paket:
        if hashlib.sha256(unduh(f"{versi}/{n}")).hexdigest() != berkas[n]["sha256"]:
            sys.exit(f"::error::{ALAMAT}/{versi}/{n} is not the package that was uploaded")
    tulis(isi, "latest.txt")
    print(f"{ALAMAT} has Tilik {versi}")


if __name__ == "__main__":
    main()
