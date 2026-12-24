#!/usr/bin/env python3
"""Nyalakan Tilik dengan folder data sementara, pastikan isinya bekerja, lalu tutup lagi.

Pakai: nyala.py <berkas tilik> [--jendela] [--foto <berkas png>]

Dengan --jendela, Tilik harus bisa membuka jendelanya sendiri. Tanpa itu hanya mesinnya yang diuji.
Di Windows, halaman di dalam jendelanya juga dibaca, karena mesin webnya bisa ditanyai dari luar.
Dengan --foto, layar Windows dipotret sebelum Tilik ditutup, termasuk kalau ujinya gagal.
"""
import argparse, base64, json, os, socket, struct, subprocess, sys, tempfile, time, urllib.request
from pathlib import Path

NYALA, SIAP, TUTUP = 60, 240, 20  # batas tunggu dalam detik


def minta(alamat, jalur, isi=None):
    data = None if isi is None else json.dumps(isi).encode()
    kepala = {} if isi is None else {"X-Tilik": "1", "Content-Type": "application/json"}
    with urllib.request.urlopen(urllib.request.Request(alamat + jalur, data, kepala), timeout=60) as r:
        return r.read().decode()


class Belum(Exception):
    """Yang ditunggu belum ada. Isinya alasan terakhir, supaya kegagalannya bisa ditelusuri."""


def tunggu(apa, batas, proses, coba):
    habis, alasan = time.monotonic() + batas, ""
    while time.monotonic() < habis:
        if proses.poll() is not None:
            raise AssertionError(f"Tilik berhenti sendiri dengan kode {proses.returncode} sebelum {apa}")
        try:
            if (hasil := coba()) is not None:
                return hasil
        except Belum as e:
            alasan = f" ({e})"
        time.sleep(0.25)
    raise AssertionError(f"lewat {batas} detik, tapi belum {apa}{alasan}")


def powershell(perintah, **env):
    h = subprocess.run(["powershell", "-NoProfile", "-Command", perintah], capture_output=True, text=True, errors="replace", timeout=60, env={**os.environ, **env})
    return (h.stdout + h.stderr).strip()


def potret(foto):
    print(powershell("Add-Type -AssemblyName System.Windows.Forms, System.Drawing; $l = [Windows.Forms.SystemInformation]::VirtualScreen;"
                     "$g = New-Object Drawing.Bitmap $l.Width, $l.Height; [Drawing.Graphics]::FromImage($g).CopyFromScreen($l.Location, [Drawing.Point]::Empty, $l.Size); $g.Save($env:FOTO)",
                     FOTO=str(Path(foto).resolve())) or f"layarnya dipotret ke {foto}")


def keadaan():
    """Jendela dan proses mesin web yang sedang ada di Windows, untuk menelusuri kegagalan."""
    return powershell("Get-Process | ? MainWindowTitle | % { 'jendela: ' + $_.ProcessName + ' | ' + $_.MainWindowTitle };"
                      "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | % { 'mesin web: ' + $_.CommandLine }")


def isi_jendela(pintu, alamat):
    """Tulisan yang tampil di jendela, dibaca lewat DevTools milik WebView2."""
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{pintu}/json/list", timeout=5) as r:
            daftar = json.load(r)
    except OSError as e:
        raise Belum(f"DevTools tidak menjawab: {e}")
    jalur = next((h["webSocketDebuggerUrl"] for h in daftar if h["type"] == "page" and f":{alamat.rsplit(':', 1)[1]}/" in h["url"]), None)
    if not jalur:
        raise Belum(f"halaman Tilik tidak ada di antara {[h['url'] for h in daftar]}")
    # WebSocket sederhana: satu pertanyaan, satu jawaban.
    with socket.create_connection(("127.0.0.1", pintu), timeout=10) as s, s.makefile("rb") as f:
        kunci = base64.b64encode(os.urandom(16)).decode()
        s.sendall(f"GET /{jalur.split('/', 3)[3]} HTTP/1.1\r\nHost: 127.0.0.1:{pintu}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {kunci}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode())
        assert b" 101 " in f.readline(), "DevTools menolak disambungi"
        while f.readline().strip():
            pass
        tanya = json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": "document.querySelector('main')?.innerText || ''", "returnByValue": True}}).encode()
        s.sendall(b"\x81" + (bytes([0x80 | len(tanya)]) if len(tanya) < 126 else b"\xfe" + struct.pack(">H", len(tanya))) + bytes(4) + tanya)
        while True:
            panjang = f.read(2)[1]
            if panjang > 125:
                panjang = int.from_bytes(f.read(2 if panjang == 126 else 8), "big")
            jawab = json.loads(f.read(panjang))
            if jawab.get("id") == 1:
                return jawab["result"]["result"].get("value") or ""


def periksa(proses, folder, jendela, pintu, foto):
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
        if pintu:
            def tampil():
                isi = isi_jendela(pintu, alamat)
                if "Coffee shop overview" not in isi:
                    raise Belum(f"isinya baru {isi[:200]!r}")
                return isi

            isi = tunggu("menampilkan dashboard contohnya di jendela", NYALA, proses, tampil)
            print("isi jendelanya:", " / ".join(b for b in isi.splitlines() if b.strip())[:200])
        if foto:
            potret(foto)

    minta(alamat, "/api/quit", {})
    kode = proses.wait(TUTUP)
    assert kode == 0, f"Tilik ditutup dengan kode {kode}"
    print("tertutup dengan baik")


def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("berkas")
    p.add_argument("--jendela", action="store_true")
    p.add_argument("--foto")
    a = p.parse_args()
    jendela, windows = a.jendela, sys.platform == "win32"
    # Di Windows, mesin web kadang masih memegang berkasnya sebentar setelah Tilik ditutup.
    with tempfile.TemporaryDirectory(prefix="tilik-nyala-", ignore_cleanup_errors=True) as t:
        folder, catatan = Path(t) / "data", Path(t) / "keluaran.txt"
        env, pintu = dict(os.environ), None
        if jendela and windows:
            with socket.create_server(("127.0.0.1", 0)) as s:
                pintu = s.getsockname()[1]
            env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = f"--remote-debugging-port={pintu}"
        with catatan.open("wb") as keluar:
            proses = subprocess.Popen([Path(a.berkas).resolve(), "--data-dir", folder, *([] if jendela else ["--no-browser"])], stdin=subprocess.DEVNULL, stdout=keluar, stderr=keluar, env=env)
            try:
                periksa(proses, folder, jendela, pintu, a.foto)
            except (AssertionError, OSError, subprocess.TimeoutExpired) as e:
                if windows and jendela:
                    print(keadaan())
                    if a.foto:
                        potret(a.foto)
                sys.exit(f"GAGAL: {e}\n--- keluaran Tilik ---\n{catatan.read_text(errors='replace')}")
            finally:
                if proses.poll() is None:
                    proses.kill()
                    proses.wait()


if __name__ == "__main__":
    main()
