#!/usr/bin/env python3
"""Pastikan Tilik tetap menyala dan membuka browser di Linux yang tidak punya GTK 4.14.

Pakai: without_gtk.py <berkas tilik>

GTK yang ada disembunyikan dengan pustaka kosong bernama sama, jadi hasilnya sama di komputer yang punya GTK maupun tidak.
Browsernya diganti skrip yang hanya mencatat alamatnya.
"""
import json, os, subprocess, sys, tempfile
from pathlib import Path

from start import NYALA, TUTUP, minta, tunggu


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    exe = Path(sys.argv[1]).resolve()
    butuh = subprocess.run(["readelf", "-d", exe], capture_output=True, text=True, check=True).stdout
    assert "NEEDED" in butuh and "libgtk" not in butuh and "libglib" not in butuh, f"Tilik tidak bisa menyala tanpa GTK:\n{butuh}"
    with tempfile.TemporaryDirectory(prefix="tilik-tanpa-gtk-") as t:
        t = Path(t)
        (t / "lib").mkdir()
        (t / "bin").mkdir()
        # Seperti GTK yang terlalu lama: pustakanya ada, tapi fungsinya tidak.
        subprocess.run(["cc", "-shared", "-nostdlib", "-Wl,-soname,libgtk-4.so.1", "-o", t / "lib/libgtk-4.so.1", "-x", "c", "/dev/null"], check=True)
        for n in ["xdg-open", "gio", "gnome-open", "kde-open", "wslview"]:
            (t / "bin" / n).write_text(f'#!/bin/sh\nfor a; do :; done\necho "$a" >> "{t}/dibuka"\n')
            (t / "bin" / n).chmod(0o755)
        catatan = t / "keluaran.txt"
        with catatan.open("wb") as keluar:
            proses = subprocess.Popen([exe, "--data-dir", t / "data", "--no-sample"], stdin=subprocess.DEVNULL, stdout=keluar, stderr=keluar,
                                      env={**os.environ, "LD_LIBRARY_PATH": str(t / "lib"), "PATH": f"{t}/bin:{os.environ['PATH']}", "DISPLAY": ":99"})
        try:
            dibuka = tunggu("membuka browser", NYALA, proses, lambda: (t / "dibuka").read_text() if (t / "dibuka").is_file() else None)
            assert "ticket=" in dibuka, f"yang dibuka bukan alamat Tilik: {dibuka}"
            alamat = f"http://127.0.0.1:{int((t / 'data/tilik.port').read_text())}"
            boot = json.loads(minta(alamat, "/api/boot", folder=t / "data"))
            assert not boot["window"], "Tilik mengira jendelanya terbuka"
            assert "GTK 4.14 or newer" in catatan.read_text(), "alasannya tidak disebut"
            minta(alamat, "/api/quit", {}, t / "data")
            kode = proses.wait(TUTUP)
            assert kode == 0, f"Tilik ditutup dengan kode {kode}"
        except (AssertionError, OSError, subprocess.TimeoutExpired) as e:
            sys.exit(f"GAGAL: {e}\n--- keluaran Tilik ---\n{catatan.read_text(errors='replace')}")
        finally:
            if proses.poll() is None:
                proses.kill()
                proses.wait()
    print("tanpa GTK 4.14, Tilik terbuka di browser")


if __name__ == "__main__":
    main()
