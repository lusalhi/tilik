#!/usr/bin/env python3
"""Nyalakan Tilik dengan folder data sementara, pastikan isinya bekerja, lalu tutup lagi.

Pakai: nyala.py <berkas tilik> [--jendela]

Dengan --jendela, Tilik harus bisa membuka jendelanya sendiri. Tanpa itu hanya mesinnya yang diuji.
"""
import json, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

NYALA, SIAP, TUTUP = 60, 240, 20  # batas tunggu dalam detik


def minta(alamat, jalur, isi=None):
    data = None if isi is None else json.dumps(isi).encode()
    kepala = {} if isi is None else {"X-Tilik": "1", "Content-Type": "application/json"}
    with urllib.request.urlopen(urllib.request.Request(alamat + jalur, data, kepala), timeout=60) as r:
        return r.read().decode()


def tunggu(apa, batas, proses, coba):
    habis = time.monotonic() + batas
    while time.monotonic() < habis:
        if proses.poll() is not None:
            raise AssertionError(f"Tilik berhenti sendiri dengan kode {proses.returncode} sebelum {apa}")
        if (hasil := coba()) is not None:
            return hasil
        time.sleep(0.25)
    raise AssertionError(f"lewat {batas} detik, tapi belum {apa}")


def periksa(proses, folder, jendela):
    def port():
        try:
            return int((folder / "tilik.port").read_text())
        except (OSError, ValueError):
            return None

    alamat = f"http://127.0.0.1:{tunggu('nyala', NYALA, proses, port)}"

    def siap():
        b = json.loads(minta(alamat, "/api/boot"))
        return None if b["preparing"] else b

    boot = tunggu("selesai menyiapkan data contoh", SIAP, proses, siap)
    print(f"Tilik {boot['version']} menyala di {alamat}")

    assert "<title>Tilik</title>" in minta(alamat, "/"), "halaman utamanya bukan halaman Tilik"
    assert minta(alamat, "/app/main.js"), "berkas antarmukanya kosong"

    sumber = json.loads(minta(alamat, "/api/sources"))
    assert [s["status"] for s in sumber] == ["ready"], f"data contoh tidak siap: {sumber}"
    kartu = [x for x in json.loads(minta(alamat, "/api/library")) if x["kind"] == "card"]
    assert kartu, "tidak ada pertanyaan contoh"
    for k in kartu:
        assert json.loads(minta(alamat, f"/api/cards/{k['id']}/run", {}))["rows"], f"pertanyaan \"{k['name']}\" tidak ada isinya"
    print(f"{len(kartu)} pertanyaan contoh ada jawabannya")

    if jendela:
        # Kalau mesin webnya gagal, Tilik pindah ke browser dan jendelanya tercatat tertutup.
        time.sleep(5)
        assert json.loads(minta(alamat, "/api/boot"))["window"], "jendelanya tidak terbuka"
        print("jendelanya terbuka")

    minta(alamat, "/api/quit", {})
    kode = proses.wait(TUTUP)
    assert kode == 0, f"Tilik ditutup dengan kode {kode}"
    print("tertutup dengan baik")


def main():
    jendela = "--jendela" in sys.argv[1:]
    berkas = [a for a in sys.argv[1:] if a != "--jendela"]
    if len(berkas) != 1:
        sys.exit(__doc__)
    # Di Windows, mesin web kadang masih memegang berkasnya sebentar setelah Tilik ditutup.
    with tempfile.TemporaryDirectory(prefix="tilik-nyala-", ignore_cleanup_errors=True) as t:
        folder, catatan = Path(t) / "data", Path(t) / "keluaran.txt"
        with catatan.open("wb") as keluar:
            proses = subprocess.Popen([Path(berkas[0]).resolve(), "--data-dir", folder, *([] if jendela else ["--no-browser"])], stdin=subprocess.DEVNULL, stdout=keluar, stderr=keluar)
            try:
                periksa(proses, folder, jendela)
            except (AssertionError, OSError, subprocess.TimeoutExpired) as e:
                keluar.flush()
                sys.exit(f"GAGAL: {e}\n--- keluaran Tilik ---\n{catatan.read_text(errors='replace')}")
            finally:
                if proses.poll() is None:
                    proses.kill()
                    proses.wait()


if __name__ == "__main__":
    main()
