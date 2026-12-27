#!/usr/bin/env python3
"""Pastikan Tilik bisa memperbarui dirinya sendiri dari sebuah folder, dan kembali ke versi lama kalau yang baru gagal menyala.

Pakai: perbarui.py <berkas tilik> [<folder>]
       perbarui.py --siapkan <berkas tilik> <folder>

Versi barunya dibuat dari berkas yang sama dengan mengganti nomornya, jadi tidak perlu dikompilasi dua kali.
Untuk Windows, paketnya sebuah installer. Itu dibuat lebih dulu di Linux dengan --siapkan, lalu foldernya disebut saat menguji.
Dicoba tiga kali: lewat tombol restart, dengan menutup lalu membuka lagi, dan dengan versi yang rusak.
Yang rusak menghapus pengaturan lalu berhenti saat membuka datanya, setelah lolos pemeriksaan pertamanya.
"""
import errno, io, json, random, re, shutil, socket, sqlite3, subprocess, sys, tarfile, tempfile, time, urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

WINDOWS = sys.platform == "win32"
UJUNG = "-Windows-Setup.exe" if WINDOWS else "-Linux.tar.gz"
BATAS = 90  # detik
RUSAK = {b"UPDATE source SET status = 'new' WHERE status = 'syncing'": b"DELETE FROM setting", b"INSERT INTO setting(key, value) SELECT 'last_card'": b"INSERT INTO gone_01(key, value) SELECT 'last_card'"}


def minta(port, folder, jalur, isi=None, cara=None):
    data = None if isi is None else json.dumps(isi).encode()
    # Kuncinya berganti setiap kali Tilik menyala.
    with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{port}{jalur}", data, {"X-Tilik": (folder / "tilik.key").read_text(), "Content-Type": "application/json"}, method=cara), timeout=30) as r:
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


def naik(versi):
    return re.sub(r"\d", "9", versi)


def bungkus(berkas, program):
    with tarfile.open(berkas, "w:gz", compresslevel=1) as z:
        i = tarfile.TarInfo("Tilik/tilik")
        i.size, i.mode = len(program), 0o755
        z.addfile(i, io.BytesIO(program))


def siapkan(berkas, folder):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "kemas"))
    import kemas
    baru, folder = naik(kemas.VERSI), Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="tilik-siapkan-") as t:
        program = Path(t) / "Tilik.exe"
        program.write_bytes(ganti(Path(berkas).read_bytes(), kemas.VERSI.encode(), baru.encode()))
        kemas.pemasang(program, baru, folder / f"Tilik-{baru}-Windows-Setup.exe", cepat=True)


# Di luar jangkauan yang dibagikan sistem ke sambungan lain, supaya tidak direbut selagi Tilik dinyalakan ulang.
PORT = iter(random.sample(range(20000, 30000), 1000))


def kosong(port):
    with socket.socket() as s:
        try:
            s.bind(("127.0.0.1", port))
            return True
        except OSError:
            return False


def coba(nama, lama, versi, baru, program, rusak, kiriman, induk):
    """Satu kali pembaruan, dari menyala sampai menyala lagi. kiriman: paket versi barunya."""
    d = induk / nama
    data, paket, rumah = d / "data", d / "paket", d / "program folder"
    for x in (data, paket, rumah):
        x.mkdir(parents=True)
    exe = rumah / ("Tilik.exe" if WINDOWS else "tilik")
    exe.write_bytes(lama)
    exe.chmod(0o755)
    port = next(p for p in PORT if kosong(p))
    catatan = (d / "keluaran.txt").open("wb")

    def nyala():
        # Percobaan lain yang sedang memulai proses bisa ikut memegang programnya sesaat setelah ditulis, dan Linux menolak menjalankannya.
        for lagi in range(50):
            try:
                return subprocess.Popen([exe, "--no-browser", "--no-sample", "--port", str(port), "--data-dir", data], stdin=subprocess.DEVNULL, stdout=catatan, stderr=catatan)
            except OSError as e:
                if e.errno != errno.ETXTBSY or lagi == 49:
                    raise
                time.sleep(0.1)
    siap = lambda: minta(port, data, "/api/boot")
    p = None
    try:
        p = nyala()
        tunggu("menyala", siap)
        minta(port, data, "/api/quit", {})
        assert p.wait(20) == 0
        # Foldernya hanya bisa dipilih lewat jendela milik sistem, jadi di sini langsung dicatat.
        with sqlite3.connect(data / "tilik.db") as c:
            c.executemany("INSERT OR REPLACE INTO setting(key, value) VALUES(?, ?)", [("update", "folder"), ("update_folder", str(paket)), ("currency", "UJI")])
        c.close()
        p = nyala()
        tunggu("menyala lagi", siap)
        periksa = lambda ingin: (minta(port, data, "/api/update", {"do": "check"}), tunggu(ingin, lambda: (s := minta(port, data, "/api/update"))["state"] not in ("checking", "getting") and s["checked" if ingin == "idle" else "state"] and s))[1]
        assert siap()["unseen"] is False, "yang baru dipasang tidak perlu diberi tahu apa yang baru"
        assert periksa("idle")["state"] == "idle", "folder yang kosong tidak punya versi baru"
        (paket / kiriman.name).write_bytes(b"belum selesai disalin")
        s = periksa("failed")
        assert s["state"] == "failed" and "damaged" in s["message"], s
        shutil.copyfile(kiriman, paket / kiriman.name)
        s = periksa("ready")
        assert s["state"] == "ready" and s["version"] == baru, s
        # Yang sudah siap langsung dibuang kalau pembaruannya dimatikan, jadi tidak terpasang waktu Tilik dibuka lagi.
        minta(port, data, "/api/settings", {"update": "off"}, "PUT")
        assert not list((data / "update").iterdir()), "versi barunya masih menunggu dipasang"
        minta(port, data, "/api/settings", {"update": "folder"}, "PUT")
        assert periksa("ready")["state"] == "ready"
        assert [x.read_bytes() == program for x in (data / "update").iterdir()] == [True], "yang disiapkan bukan program dari paketnya"
        if nama == "rusak":
            # Rusaknya baru ketahuan saat membuka data, jadi ditukar setelah lolos pemeriksaan pertama.
            next((data / "update").iterdir()).write_bytes(rusak)
        if nama == "dibuka lagi":
            minta(port, data, "/api/quit", {})
            assert p.wait(20) == 0
            p = nyala()
        else:
            minta(port, data, "/api/update", {"do": "restart"})
            assert p.wait(30) == 0
        if nama != "rusak":
            # Nomor di /api/boot tidak dipakai, karena di versi rilis kompilernya menyimpannya dengan cara yang tidak ikut terganti.
            tunggu("berganti versi", lambda: f"Tilik {baru} is running" in (d / "keluaran.txt").read_text(errors="replace") and siap())
            assert exe.read_bytes() == program, "programnya belum terganti"
        else:
            s = tunggu("kembali ke versi lama", lambda: siap()["version"] == versi and minta(port, data, "/api/update"))
            assert s["back"] == baru and s["state"] == "idle", s
            assert exe.read_bytes() == lama, "program lamanya tidak kembali"
        assert siap()["settings"]["currency"] == "UJI", "datanya berubah"
        # Catatan rilisnya menunggu dibaca hanya kalau versinya memang berganti.
        c = minta(port, data, "/api/notes")
        assert (c["unseen"], c["all"][0]["version"]) == ((0, versi) if nama == "rusak" else (1, baru)), (c["unseen"], c["all"][0]["version"])
        minta(port, data, "/api/notes", {})
        assert siap()["unseen"] is False, "catatan rilisnya akan muncul lagi"
        tunggu("membersihkan sisanya", lambda: [x.name for x in rumah.iterdir()] == [exe.name])
        sisa = {x.name for x in (data / "update").iterdir()}
        assert sisa == ({"failed"} if nama == "rusak" else set()), f"sisanya {sisa}"
        minta(port, data, "/api/quit", {})
        tunggu("tertutup", lambda: not (data / "tilik.port").exists())
        return f"{nama}: {versi} ke {baru} beres"
    except Exception as e:
        catatan.flush()
        raise AssertionError(f"GAGAL {nama}: {e!r}\n--- keluaran Tilik ---\n{(d / 'keluaran.txt').read_text(errors='replace')}")
    finally:
        try:
            minta(port, data, "/api/quit", {})
        except OSError:
            pass
        # Yang macet sebelum bisa menjawab tetap harus berhenti.
        try:
            p and p.wait(10)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()


def main():
    if sys.argv[1] == "--siapkan":
        return siapkan(*sys.argv[2:4])
    lama = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory(prefix="tilik-perbarui-", ignore_cleanup_errors=True) as t:
        t = Path(t)
        if not WINDOWS and shutil.which("strip"):
            # Versi uji membawa keterangan debug yang besar.
            subprocess.run(["strip", "-o", t / "tilik", lama], check=True)
            lama = t / "tilik"
        versi = re.search(r"tilik (\S+)", subprocess.run([lama, "--version"], capture_output=True, text=True, timeout=60).stdout)[1]
        baru = naik(versi)
        isi = lama.read_bytes()
        program = ganti(isi, versi.encode(), baru.encode())
        rusak = program
        for dari, ke in RUSAK.items():
            rusak = ganti(rusak, dari, ke)
        kiriman = (Path(sys.argv[2]) if WINDOWS else t) / f"Tilik-{baru}{UJUNG}"
        if not WINDOWS:
            bungkus(kiriman, program)
        with ThreadPoolExecutor() as e:
            semua = [e.submit(coba, n, isi, versi, baru, program, rusak, kiriman, t) for n in ("restart", "dibuka lagi", "rusak")]
        for x in semua:
            print(x.exception() or x.result())
        sys.exit(any(x.exception() for x in semua))


if __name__ == "__main__":
    main()
