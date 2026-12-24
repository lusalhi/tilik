#!/usr/bin/env python3
"""Nyalakan Tilik dengan folder data sementara, pastikan isinya bekerja, lalu tutup lagi.

Pakai: nyala.py <berkas tilik> [--jendela]

Dengan --jendela, Tilik harus bisa membuka jendelanya sendiri. Tanpa itu hanya mesinnya yang diuji.
Di Windows, halaman di dalam jendelanya juga dibaca, karena mesin webnya bisa ditanyai dari luar.
"""
import base64, json, os, socket, struct, subprocess, sys, tempfile, time, urllib.request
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


def isi_jendela(pintu, alamat):
    """Tulisan yang tampil di jendela, dibaca lewat DevTools milik WebView2. None kalau halamannya belum ada."""
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{pintu}/json/list", timeout=5) as r:
            jalur = next((h["webSocketDebuggerUrl"] for h in json.load(r) if h["type"] == "page" and f":{alamat.rsplit(':', 1)[1]}/" in h["url"]), None)
    except OSError:
        return None
    if not jalur:
        return None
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
                return jawab["result"]["result"].get("value") or None


def periksa(proses, folder, jendela, pintu):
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
                return isi if isi and "Coffee shop overview" in isi else None

            isi = tunggu("menampilkan dashboard contohnya di jendela", NYALA, proses, tampil)
            print("isi jendelanya:", " / ".join(b for b in isi.splitlines() if b.strip())[:200])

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
        env, pintu = dict(os.environ), None
        if jendela and sys.platform == "win32":
            with socket.create_server(("127.0.0.1", 0)) as s:
                pintu = s.getsockname()[1]
            env["WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"] = f"--remote-debugging-port={pintu}"
        with catatan.open("wb") as keluar:
            proses = subprocess.Popen([Path(berkas[0]).resolve(), "--data-dir", folder, *([] if jendela else ["--no-browser"])], stdin=subprocess.DEVNULL, stdout=keluar, stderr=keluar, env=env)
            try:
                periksa(proses, folder, jendela, pintu)
            except (AssertionError, OSError, subprocess.TimeoutExpired) as e:
                keluar.flush()
                sys.exit(f"GAGAL: {e}\n--- keluaran Tilik ---\n{catatan.read_text(errors='replace')}")
            finally:
                if proses.poll() is None:
                    proses.kill()
                    proses.wait()


if __name__ == "__main__":
    main()
