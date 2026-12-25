#!/usr/bin/env python3
"""Pastikan Tilik bisa memperbarui dirinya sendiri dari sebuah folder, dan kembali ke versi lama kalau yang baru gagal menyala.

Pakai: perbarui.py <berkas tilik>

Versi barunya dibuat dari berkas yang sama dengan mengganti nomornya, jadi tidak perlu dikompilasi dua kali.
Dicoba tiga kali: lewat tombol restart, dengan menutup lalu membuka lagi, dan dengan versi yang rusak.
Yang rusak menghapus pengaturan lalu berhenti saat membuka datanya, setelah lolos pemeriksaan pertamanya.
"""
import io, json, os, re, shutil, socket, sqlite3, subprocess, sys, tarfile, tempfile, time, urllib.request, zipfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

WINDOWS = sys.platform == "win32"
BATAS = 90  # detik
RUSAK = {b"UPDATE source SET status = 'new' WHERE status = 'syncing'": b"DELETE FROM setting", b"INSERT INTO setting(key, value) SELECT 'last_card'": b"INSERT INTO gone_01(key, value) SELECT 'last_card'"}


def minta(port, jalur, isi=None):
    data = None if isi is None else json.dumps(isi).encode()
    with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{port}{jalur}", data, {"X-Tilik": "1", "Content-Type": "application/json"}), timeout=30) as r:
        return json.loads(r.read())


def tunggu(apa, coba):
    habis = time.monotonic() + BATAS
    while time.monotonic() < habis:
        try:
            if hasil := coba():
                return hasil
        except OSError:
            pass
        time.sleep(0.2)
    raise AssertionError(f"lewat {BATAS} detik, tapi belum {apa}")


def ganti(isi, dari, ke):
    assert dari in isi, f"{dari} tidak ada di programnya"
    return isi.replace(dari, ke.ljust(len(dari)))


def bungkus(folder, versi, program):
    if WINDOWS:
        with zipfile.ZipFile(folder / f"Tilik-{versi}-Windows.zip", "w", zipfile.ZIP_DEFLATED, compresslevel=1) as z:
            z.writestr("Tilik/Tilik.exe", program)
    else:
        with tarfile.open(folder / f"Tilik-{versi}-Linux.tar.gz", "w:gz", compresslevel=1) as z:
            i = tarfile.TarInfo("Tilik/tilik")
            i.size, i.mode = len(program), 0o755
            z.addfile(i, io.BytesIO(program))


def coba(nama, lama, versi, baru, program, induk):
    """Satu kali pembaruan, dari menyala sampai menyala lagi."""
    d = induk / nama
    data, paket, rumah = d / "data", d / "paket", d / "program folder"
    for x in (data, paket, rumah):
        x.mkdir(parents=True)
    exe = rumah / ("Tilik.exe" if WINDOWS else "tilik")
    exe.write_bytes(lama)
    exe.chmod(0o755)
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    catatan = (d / "keluaran.txt").open("wb")
    nyala = lambda: subprocess.Popen([exe, "--no-browser", "--no-sample", "--port", str(port), "--data-dir", data], stdin=subprocess.DEVNULL, stdout=catatan, stderr=catatan)
    siap = lambda: minta(port, "/api/boot")
    try:
        p = nyala()
        tunggu("menyala", siap)
        minta(port, "/api/quit", {})
        assert p.wait(20) == 0
        # Foldernya hanya bisa dipilih lewat jendela milik sistem, jadi di sini langsung dicatat.
        with sqlite3.connect(data / "tilik.db") as c:
            c.executemany("INSERT OR REPLACE INTO setting(key, value) VALUES(?, ?)", [("update", "folder"), ("update_folder", str(paket)), ("currency", "UJI")])
        c.close()
        p = nyala()
        tunggu("menyala lagi", siap)
        periksa = lambda ingin: (minta(port, "/api/update", {"do": "check"}), tunggu(ingin, lambda: (s := minta(port, "/api/update"))["state"] not in ("checking", "getting") and s["checked" if ingin == "idle" else "state"] and s))[1]
        assert periksa("idle")["state"] == "idle", "folder yang kosong tidak punya versi baru"
        (paket / f"Tilik-{baru}{'-Windows.zip' if WINDOWS else '-Linux.tar.gz'}").write_bytes(b"belum selesai disalin")
        s = periksa("failed")
        assert s["state"] == "failed" and "damaged" in s["message"], s
        bungkus(paket, baru, program)
        s = periksa("ready")
        assert s["state"] == "ready" and s["version"] == baru, s
        if nama == "dibuka lagi":
            minta(port, "/api/quit", {})
            assert p.wait(20) == 0
            p = nyala()
        else:
            minta(port, "/api/update", {"do": "restart"})
            assert p.wait(30) == 0
        if nama != "rusak":
            # Nomor di /api/boot tidak dipakai, karena di versi rilis kompilernya menyimpannya dengan cara yang tidak ikut terganti.
            tunggu("berganti versi", lambda: f"Tilik {baru} is running" in (d / "keluaran.txt").read_text(errors="replace") and siap())
            assert exe.read_bytes() == program, "programnya belum terganti"
        else:
            s = tunggu("kembali ke versi lama", lambda: siap()["version"] == versi and minta(port, "/api/update"))
            assert s["back"] == baru and s["state"] == "idle", s
            assert exe.read_bytes() == lama, "program lamanya tidak kembali"
        assert siap()["settings"]["currency"] == "UJI", "datanya berubah"
        tunggu("membersihkan sisanya", lambda: [x.name for x in rumah.iterdir()] == [exe.name])
        sisa = {x.name for x in (data / "update").iterdir()}
        assert sisa == ({"failed"} if nama == "rusak" else set()), f"sisanya {sisa}"
        minta(port, "/api/quit", {})
        tunggu("tertutup", lambda: not (data / "tilik.port").exists())
        return f"{nama}: {versi} ke {baru} beres"
    except Exception as e:
        catatan.flush()
        raise AssertionError(f"GAGAL {nama}: {e!r}\n--- keluaran Tilik ---\n{(d / 'keluaran.txt').read_text(errors='replace')}")
    finally:
        try:
            minta(port, "/api/quit", {})
        except OSError:
            pass


def main():
    lama = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="tilik-perbarui-", ignore_cleanup_errors=True) as t:
        t = Path(t)
        if not WINDOWS and shutil.which("strip"):
            # Versi uji membawa keterangan debug yang besar.
            subprocess.run(["strip", "-o", t / "tilik", lama], check=True)
            lama = t / "tilik"
        versi = re.search(r"tilik (\S+)", subprocess.run([lama, "--version"], capture_output=True, text=True, timeout=60).stdout)[1]
        baru = re.sub(r"\d", "9", versi)
        isi = lama.read_bytes()
        program = ganti(isi, versi.encode(), baru.encode())
        rusak = program
        for dari, ke in RUSAK.items():
            rusak = ganti(rusak, dari, ke)
        with ThreadPoolExecutor() as e:
            semua = [e.submit(coba, n, isi, versi, baru, x, t) for n, x in (("restart", program), ("dibuka lagi", program), ("rusak", rusak))]
        for x in semua:
            print(x.exception() or x.result())
        sys.exit(any(x.exception() for x in semua))


if __name__ == "__main__":
    main()
