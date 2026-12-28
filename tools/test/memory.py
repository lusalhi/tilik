#!/usr/bin/env python3
"""Perbarui satu salinan yang besar berkali-kali, lalu pastikan memorinya dikembalikan ke sistem. Untuk Windows dan Linux.

Pakai: memory.py <berkas tilik> [--catat]

Sekali di antaranya dihentikan di tengah jalan. Yang diperiksa memori yang dipesan Tilik sendiri, karena Windows bisa
memangkas memori yang terpakai saat programnya diam. Dengan --catat, angkanya hanya dicatat.
"""
import argparse, json, os, sqlite3, subprocess, sys, tempfile, threading, time, urllib.error, urllib.request
from pathlib import Path

from start import tunggu

BARIS, KALI = 1_000_000, 5
LEBIH = 15  # MB di atas keadaan awal yang masih wajar. Tanpa `release_memory`, lebihnya 20 sampai 60 MB.


def memori(proses):
    """MB yang terpakai dan yang dipesan, hanya milik Tilik."""
    if sys.platform != "win32":
        isi = dict(b.split(":", 1) for b in Path(f"/proc/{proses.pid}/status").read_text().splitlines())
        return [int(isi[k].split()[0]) / 1024 for k in ("RssAnon", "RssAnon")]
    import ctypes
    from ctypes import wintypes

    class Hitungan(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD)] + [(n, ctypes.c_size_t) for n in (
            "PeakWorkingSetSize", "WorkingSetSize", "QuotaPeakPagedPoolUsage", "QuotaPagedPoolUsage", "QuotaPeakNonPagedPoolUsage",
            "QuotaNonPagedPoolUsage", "PagefileUsage", "PeakPagefileUsage", "PrivateUsage", "PrivateWorkingSetSize")] + [("SharedCommitUsage", ctypes.c_uint64)]

    h = Hitungan(cb=ctypes.sizeof(Hitungan))
    tanya = ctypes.WinDLL("kernel32", use_last_error=True).K32GetProcessMemoryInfo
    tanya.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
    if not tanya(int(proses._handle), ctypes.byref(h), h.cb):
        raise ctypes.WinError(ctypes.get_last_error())
    return [h.PrivateWorkingSetSize / 2**20, h.PrivateUsage / 2**20]


def data(berkas):
    """Tabel dengan angka, tanggal, dan teks, seperti isi database pada umumnya."""
    db = sqlite3.connect(berkas)
    db.execute("CREATE TABLE sales(id INTEGER PRIMARY KEY, day TEXT, city TEXT, customer TEXT, amount REAL, qty INTEGER)")
    db.execute("""WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?)
        INSERT INTO sales SELECT i, date('2020-01-01', (i % 2000) || ' days'), 'City ' || (i % 300), 'Customer number ' || (i * 7919 % 250000), i * 1.25, i % 40 FROM n""", (BARIS,))
    db.commit()
    db.close()


def periksa(proses, folder, berkas, catat):
    def port():
        try:
            return int((folder / "tilik.port").read_text())
        except (OSError, ValueError):
            return None

    alamat = f"http://127.0.0.1:{tunggu('nyala', 60, proses, port)}"

    def api(cara, jalur, isi=None):
        r = urllib.request.Request(alamat + jalur, None if isi is None else json.dumps(isi).encode(), {"X-Tilik": (folder / "tilik.key").read_text(), "Content-Type": "application/json"}, method=cara)
        with urllib.request.urlopen(r, timeout=180) as j:
            return json.loads(j.read() or b"null")

    sumber = api("POST", "/api/sources", {"name": "Sales", "engine": "sqlite", "spec": {"path": str(berkas)}})["id"]
    tunggu("membaca databasenya", 60, proses, lambda: next((s for s in api("GET", "/api/sources") if s["id"] == sumber and s["status"] == "ready"), None))
    kartu = api("POST", "/api/cards", {"name": "All sales", "ask": {"native": {"db": sumber, "sql": "SELECT * FROM sales"}}, "display": "table"})["id"]

    def diam():
        """Angka setelah pekerjaannya benar-benar selesai: yang terkecil dalam dua detik."""
        angka = []
        for _ in range(8):
            time.sleep(0.25)
            angka.append(memori(proses))
        return [min(a[k] for a in angka) for k in (0, 1)]

    puncak, jalan = [0.0], [True]

    def awasi():
        while jalan[0] and proses.poll() is None:
            puncak[0] = max(puncak[0], memori(proses)[1])
            time.sleep(0.05)

    awal = diam()
    print(f"terpakai / dipesan sebelum menyalin: {awal[0]:.0f} / {awal[1]:.0f} MB")
    threading.Thread(target=awasi, daemon=True).start()
    akhir = []
    for n in range(1, KALI + 1):
        puncak[0], mulai, henti = 0.0, time.monotonic(), n == KALI
        if henti:
            def salin():
                try:
                    api("POST", f"/api/cards/{kartu}/copy", {})
                except urllib.error.HTTPError:
                    pass
            t = threading.Thread(target=salin)
            t.start()
            time.sleep(lama / 2)
            api("POST", f"/api/cards/{kartu}/copy/stop", {})
            t.join()
        else:
            hasil = api("POST", f"/api/cards/{kartu}/copy", {})
            assert hasil["rows"] == BARIS, f"salinannya tidak lengkap: {hasil}"
            lama = time.monotonic() - mulai
        akhir.append(diam())
        print(f"  {'dihentikan' if henti else f'salinan {n}, {lama:.1f} detik'}: puncak {puncak[0]:.0f}, lalu {akhir[-1][0]:.0f} / {akhir[-1][1]:.0f} MB")
    jalan[0] = False
    # Salinan pertama juga memuat hal yang dipakai terus, jadi yang dibandingkan dengan keadaan awal diberi kelonggaran.
    assert catat or max(a[1] for a in akhir) <= awal[1] + LEBIH, f"memorinya tidak dikembalikan: dari {awal[1]:.0f} MB jadi {max(a[1] for a in akhir):.0f} MB"
    api("POST", "/api/quit", {})
    proses.wait(20)


def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("berkas")
    p.add_argument("--catat", action="store_true")
    a = p.parse_args()
    with tempfile.TemporaryDirectory(prefix="tilik-memori-", ignore_cleanup_errors=True) as t:
        folder, catatan, berkas = Path(t) / "data", Path(t) / "keluaran.txt", Path(t) / "sales.db"
        data(berkas)
        with catatan.open("wb") as keluar:
            proses = subprocess.Popen([Path(a.berkas).resolve(), "--data-dir", folder, "--no-browser", "--no-sample"], stdin=subprocess.DEVNULL, stdout=keluar, stderr=keluar)
            try:
                periksa(proses, folder, berkas, a.catat)
            except (AssertionError, OSError, subprocess.TimeoutExpired) as e:
                sys.exit(f"GAGAL: {e}\n--- keluaran Tilik ---\n{catatan.read_text(errors='replace')}")
            finally:
                if proses.poll() is None:
                    proses.kill()
                    proses.wait()


if __name__ == "__main__":
    main()
