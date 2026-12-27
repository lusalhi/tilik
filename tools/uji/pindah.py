#!/usr/bin/env python3
"""Pastikan folder data bisa dipindah dari Settings, dan satu folder tidak pernah dibuka dua komputer sekaligus. Hanya untuk Linux.

Pakai: pindah.py <berkas tilik>

Jendela pilih folder diganti program zenity tiruan, yang menjawab dengan isi berkas `jawab`.
Komputer kedua ditiru dengan folder rumah yang lain dan nama komputer yang lain di tilik.computer.
"""
import json, os, socket, subprocess, sys, tempfile, time, urllib.error, urllib.request
from pathlib import Path

BATAS = 60  # detik


def minta(port, kunci, jalur, isi=None, cara=None):
    data = None if isi is None else json.dumps(isi).encode()
    try:
        # Kuncinya berganti setiap kali Tilik menyala.
        with urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{port}{jalur}", data, {"X-Tilik": kunci.read_text(), "Content-Type": "application/json"}, method=cara), timeout=30) as r:
            return json.loads(r.read())
    except urllib.error.HTTPError as e:
        if e.code == 401:
            raise  # yang menjawab sudah Tilik berikutnya, jadi dicoba lagi
        return {"galat": e.read().decode()}


def tunggu(apa, coba):
    habis = time.monotonic() + BATAS
    while time.monotonic() < habis:
        try:
            if hasil := coba():
                return hasil
        except OSError:
            pass
        time.sleep(0.1)
    raise AssertionError(f"lewat {BATAS} detik, tapi belum {apa}")


class Komputer:
    def __init__(self, tilik, akar, nama, port):
        self.tilik, self.rumah, self.port, self.jawab = tilik, akar / nama, port, akar / f"{nama}.jawab"
        self.rumah.mkdir()
        alat = akar / f"{nama}.bin"
        alat.mkdir()
        (alat / "zenity").write_text(f'#!/bin/sh\ncase "$1" in --question) printf "%s\\n" "$@" > "{self.jawab}.tanya"; exit $(cat "{self.jawab}");; esac\ncat "{self.jawab}"\n')
        (alat / "zenity").chmod(0o755)
        self.env = {k: v for k, v in os.environ.items() if k != "TILIK_DATA_DIR"} | {"XDG_DATA_HOME": str(self.rumah), "DISPLAY": ":99", "PATH": f"{alat}:{os.environ['PATH']}"}
        self.data = self.rumah / "tilik"

    def nyala(self, *lain):
        self.proses = subprocess.Popen([self.tilik, "--no-browser", "--no-sample", "--port", str(self.port), *lain], env=self.env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)

    def minta(self, *apa):
        return minta(self.port, self.data / "tilik.key", *apa)

    def boot(self):
        return self.minta("/api/boot")

    def siap(self, lama=None):
        """Tunggu sampai menjawab, dan kalau `lama` disebut, sampai yang menjawab bukan yang lama."""
        return tunggu("menyala", lambda: self.minta("/api/update")["run"] != lama and self.boot())

    def pilih(self, folder, salin):
        self.jawab.write_text(str(folder))
        rencana = self.minta("/api/place", {"do": "choose"})
        assert "to" in rencana, rencana
        lama = self.minta("/api/update")["run"]
        hasil = self.minta("/api/place", {"do": "use", "copy": salin})
        assert "galat" not in hasil, hasil
        return rencana, self.siap(lama)

    def berhenti(self):
        self.minta("/api/quit", {})
        tunggu("berhenti", lambda: not self.menjawab())

    def menjawab(self):
        try:
            return bool(self.boot())
        except OSError:
            return False


def utama(tilik):
    with tempfile.TemporaryDirectory(prefix="tilik-pindah-", ignore_cleanup_errors=True) as akar:
        akar = Path(akar)
        ani, budi = Komputer(tilik, akar, "ani", 7411), Komputer(tilik, akar, "budi", 7412)
        kantor = akar / "kantor"
        kantor.mkdir()
        try:
            ani.nyala()
            ani.siap()
            ani.minta("/api/settings", {"currency": "ANI"}, "PUT")
            rencana, boot = ani.pilih(kantor, True)
            assert rencana["has"] is None and boot["data_dir"] == str(kantor) and boot["place"]["moved"], (rencana, boot)
            assert boot["settings"]["currency"] == "ANI", "datanya tidak ikut pindah"
            assert (ani.data / "tilik.db").is_file(), "data di folder lama harus tetap ada"
            print("  pindah ke folder bersama: ok")

            # Budi memilih folder yang sama selama Ani masih membukanya.
            nama = kantor / "tilik.computer"
            asli = nama.read_text()
            nama.write_text("KOMPUTER-ANI")
            budi.nyala()
            budi.siap()
            _, boot = budi.pilih(kantor, False)
            assert not boot["place"]["moved"] and "KOMPUTER-ANI" in boot["place"]["failed"], boot
            print("  ditolak selama masih dibuka komputer lain: ok")

            # Setelah Ani menutupnya, Budi bisa masuk dan melihat data yang sama.
            nama.write_text(asli)
            ani.berhenti()
            # Pintunya tertutup sesaat sebelum foldernya dilepas.
            tunggu("melepas foldernya", lambda: not nama.exists())
            _, boot = budi.pilih(kantor, False)
            assert boot["data_dir"] == str(kantor) and boot["settings"]["currency"] == "ANI", boot
            print("  bergantian: ok")

            # Ani membuka lagi. Tilik bertanya, dan pindah ke folder di komputernya sendiri.
            nama.write_text("KOMPUTER-BUDI")
            ani.jawab.write_text("1")
            ani.nyala()
            assert ani.proses.wait(BATAS) == 0 and "KOMPUTER-BUDI" in Path(f"{ani.jawab}.tanya").read_text()
            ani.jawab.write_text("0")
            ani.nyala()
            boot = ani.siap()
            assert boot["data_dir"] == str(ani.data) and not boot["place"]["moved"] and boot["settings"]["currency"] == "ANI", boot
            assert budi.boot()["data_dir"] == str(kantor)
            print("  jalan keluar kalau foldernya sedang dipakai: ok")

            # Di OneDrive kuncinya tidak sampai ke komputer lain, jadi yang menjaga hanya nama komputer yang ikut tersalin.
            awan = akar / "OneDrive - Kantor"
            awan.mkdir()
            rencana, boot = ani.pilih(awan, True)
            assert rencana["synced"] == "OneDrive" and boot["place"]["synced"] == "OneDrive", (rencana, boot)
            ani.berhenti()
            (awan / "tilik.computer").write_text("KOMPUTER-BUDI")
            ani.jawab.write_text("1")
            Path(f"{ani.jawab}.tanya").unlink()
            ani.nyala()
            assert ani.proses.wait(BATAS) == 0 and "KOMPUTER-BUDI" in Path(f"{ani.jawab}.tanya").read_text()
            assert (awan / "tilik.computer").read_text() == "KOMPUTER-BUDI", "nama komputer yang membukanya tidak boleh diganti kalau batal"
            ani.jawab.write_text("0")
            ani.nyala()
            assert ani.siap()["data_dir"] == str(awan)
            print("  peringatan di folder OneDrive: ok")

            # Yang gagal menyala tidak boleh tercatat masih membuka foldernya.
            ani.berhenti()
            with socket.create_server(("127.0.0.1", ani.port)):
                ani.nyala()
                assert ani.proses.wait(BATAS) == 1
            assert not (awan / "tilik.computer").exists(), "gagal menyala, tapi masih tercatat membuka foldernya"

            # Versi yang memasang pembaruan sudah bertanya, dan menunggu versi barunya menyala.
            (awan / "tilik.computer").write_text("KOMPUTER-BUDI")
            ani.jawab.write_text("1")
            ani.nyala("--updated")
            assert ani.siap()["data_dir"] == str(awan), "versi yang baru dipasang bertanya lagi"
            print("  gagal menyala tidak meninggalkan catatan: ok")
        finally:
            for k in (ani, budi):
                if k.menjawab():
                    k.berhenti()


if __name__ == "__main__":
    utama(os.path.abspath(sys.argv[1]))
