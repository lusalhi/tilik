#!/usr/bin/env python3
"""Nyalakan Tilik dengan folder data sementara, pastikan isinya bekerja, lalu tutup lagi.

Pakai: nyala.py <berkas tilik> [--jendela | --native] [--foto <berkas png>] [--devtools <pintu>] [--papan]

Dengan --jendela, Tilik harus bisa membuka jendelanya sendiri. Tanpa itu hanya mesinnya yang diuji.
Yang diuji hanya bingkai jendelanya, kecuali kalau ada --devtools: isi halamannya ikut dibaca lewat pintu itu.
WebView2 harus sudah diminta membuka pintunya lewat registry, lihat ci.yml. Variabel lingkungannya bisa diabaikan.
Dengan --foto, layar Windows dipotret sebelum Tilik ditutup, termasuk kalau ujinya gagal.
--native menguji jendela yang digambar sendiri, tanpa mesin web. Isinya hanya bisa dilihat lewat fotonya.
Di Windows, memori yang dipakai jendelanya ikut dicatat. --foto butuh salah satu jendela, --devtools butuh --jendela.
--papan membuka dashboard contoh, bukan halaman depan. Memorinya jadi memori saat grafiknya tampil.
"""
import argparse, base64, json, os, socket, struct, subprocess, sys, tempfile, time, urllib.parse, urllib.request, zlib
from pathlib import Path

NYALA, SIAP, TUTUP = 60, 240, 20  # batas tunggu dalam detik
PAPAN = 1  # nomor dashboard contoh di folder data yang baru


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
    """Alasan layarnya tidak bisa dipotret, atau None kalau berhasil."""
    foto = Path(foto).resolve()
    foto.unlink(missing_ok=True)
    pesan = powershell("Add-Type -AssemblyName System.Windows.Forms, System.Drawing; $l = [Windows.Forms.SystemInformation]::VirtualScreen;"
                       "$g = New-Object Drawing.Bitmap $l.Width, $l.Height; [Drawing.Graphics]::FromImage($g).CopyFromScreen($l.Location, [Drawing.Point]::Empty, $l.Size); $g.Save($env:FOTO)",
                       FOTO=str(foto))
    if not foto.is_file():
        return f"layarnya tidak bisa dipotret: {pesan}"
    print(f"layarnya dipotret ke {foto.name}")


def memori(induk):
    """Memori yang hanya dipakai Tilik dan anak prosesnya: seperti kolom Memory di Task Manager, lalu yang dipesan.

    Windows bisa memangkas angka pertama saat programnya diam. Angka kedua tidak berubah karena itu.
    """
    baca = lambda t: json.loads(powershell(t + " | ConvertTo-Json -Compress"))
    pakai = {p["IDProcess"]: (p["WorkingSetPrivate"], p["PrivateBytes"]) for p in baca("Get-CimInstance Win32_PerfRawData_PerfProc_Process | select IDProcess, WorkingSetPrivate, PrivateBytes")}
    semua = baca("Get-CimInstance Win32_Process | select ProcessId, ParentProcessId, Name")
    pohon, antre = {}, [induk]
    while antre:
        i = antre.pop()
        p = next((p for p in semua if p["ProcessId"] == i), None)
        if p and i not in pohon:
            pohon[i] = (p["Name"], [x / 2**20 for x in pakai.get(i, (0, 0))])
            antre += [p["ProcessId"] for p in semua if p["ParentProcessId"] == i]
    nama = {}
    for n, mb in pohon.values():
        nama.setdefault(n, []).append(mb)
    jumlah = lambda daftar: " / ".join(f"{sum(x[k] for x in daftar):.0f}" for k in (0, 1)) + " MB"
    return f"memori terpakai / dipesan: {jumlah([mb for _, mb in pohon.values()])} (" + ", ".join(f"{n} {len(v)} proses {jumlah(v)}" for n, v in nama.items()) + ")"


def titik(foto):
    """Berapa titik di foto yang warnanya persis sama dengan tiga warna logo Tilik, di tema terang atau gelap."""
    isi = Path(foto).read_bytes()
    letak, data = 8, b""
    while letak < len(isi):
        panjang, jenis = int.from_bytes(isi[letak:letak + 4], "big"), isi[letak + 4:letak + 8]
        badan = isi[letak + 8:letak + 8 + panjang]
        if jenis == b"IHDR":
            lebar, tinggi, dalam, warna = int.from_bytes(badan[:4], "big"), int.from_bytes(badan[4:8], "big"), badan[8], badan[9]
        data += badan if jenis == b"IDAT" else b""
        letak += 12 + panjang
    assert dalam == 8 and warna in (2, 6), f"jenis PNG-nya lain: {dalam} bit, warna {warna}"
    n, mentah = {2: 3, 6: 4}[warna], zlib.decompress(data)
    logo = {bytes.fromhex(x): k for k, x in enumerate(("4355c9", "d99a12", "d2512e", "637af0", "e2a730", "e4653f"))}
    jumlah, atas, baris = [0] * 6, bytearray(lebar * n), lebar * n + 1
    for y in range(tinggi):
        saring, b = mentah[y * baris], bytearray(mentah[y * baris + 1:(y + 1) * baris])
        for i in range(len(b)):
            kiri, naik = b[i - n] if i >= n else 0, atas[i]
            if saring == 1:
                b[i] = (b[i] + kiri) & 255
            elif saring == 2:
                b[i] = (b[i] + naik) & 255
            elif saring == 3:
                b[i] = (b[i] + (kiri + naik) // 2) & 255
            elif saring == 4:
                miring = atas[i - n] if i >= n else 0
                t = kiri + naik - miring
                a, c, d = abs(t - kiri), abs(t - naik), abs(t - miring)
                b[i] = (b[i] + (kiri if a <= c and a <= d else naik if c <= d else miring)) & 255
        for i in range(0, len(b), n):
            k = logo.get(bytes(b[i:i + 3]))
            if k is not None:
                jumlah[k] += 1
        atas = b
    return max(jumlah[:3], jumlah[3:], key=min)


def keadaan():
    """Jendela dan proses mesin web yang sedang ada di Windows, untuk menelusuri kegagalan."""
    return powershell("Get-Process | ? MainWindowTitle | % { 'jendela: ' + $_.ProcessName + ' | ' + $_.MainWindowTitle };"
                      "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | % { 'mesin web: ' + $_.CommandLine }")


ISI = "document.querySelector('main')?.innerText || ''"


def isi_jendela(pintu, alamat, naskah=ISI):
    """Tulisan yang tampil di jendela, dibaca lewat DevTools milik WebView2."""
    with urllib.request.urlopen(f"http://127.0.0.1:{pintu}/json/list", timeout=5) as r:
        daftar = json.load(r)
    jalur = next((h["webSocketDebuggerUrl"] for h in daftar if h["type"] == "page" and f":{alamat.rsplit(':', 1)[1]}/" in h["url"]), None)
    if not jalur:
        raise Belum(f"halaman Tilik tidak ada di antara {[h['url'] for h in daftar]}")
    # WebSocket sederhana: satu pertanyaan, satu jawaban.
    with socket.create_connection(("127.0.0.1", pintu), timeout=10) as s, s.makefile("rb") as f:
        kunci = base64.b64encode(os.urandom(16)).decode()
        s.sendall(f"GET /{jalur.split('/', 3)[3]} HTTP/1.1\r\nHost: 127.0.0.1:{pintu}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {kunci}\r\nSec-WebSocket-Version: 13\r\n\r\n".encode())
        if b" 101 " not in (jawab := f.readline()):
            raise Belum(f"DevTools menolak disambungi: {jawab!r}")
        while f.readline().strip():
            pass
        tanya = json.dumps({"id": 1, "method": "Runtime.evaluate", "params": {"expression": naskah, "returnByValue": True}}).encode()
        s.sendall(b"\x81" + (bytes([0x80 | len(tanya)]) if len(tanya) < 126 else b"\xfe" + struct.pack(">H", len(tanya))) + bytes(4) + tanya)
        while True:
            if len(awal := f.read(2)) < 2:
                raise Belum("sambungan DevTools terputus")
            panjang = awal[1]
            if panjang > 125:
                panjang = int.from_bytes(f.read(2 if panjang == 126 else 8), "big")
            jawab = json.loads(f.read(panjang))
            if jawab.get("id") == 1:
                return jawab["result"]["result"].get("value") or ""


def grafik(pintu, alamat):
    try:
        n = isi_jendela(pintu, alamat, "location.pathname.startsWith('/dashboard/') ? document.querySelectorAll('main svg[role=img]').length : 0")
    except (OSError, ValueError, KeyError) as e:
        raise Belum(f"DevTools belum bisa ditanyai: {e!r}")
    return n or None


def periksa(proses, folder, jendela, pintu, foto, papan):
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
    pustaka = json.loads(minta(alamat, "/api/library"))
    assert not papan or any(x["kind"] == "board" and x["id"] == PAPAN for x in pustaka), f"dashboard contohnya bukan nomor {PAPAN}"
    kartu = [x for x in pustaka if x["kind"] == "card"]
    assert kartu, "tidak ada pertanyaan contoh"
    for k in kartu:
        assert json.loads(minta(alamat, f"/api/cards/{k['id']}/run", {}))["rows"], f"pertanyaan \"{k['name']}\" tidak ada isinya"
    print(f"{len(kartu)} pertanyaan contoh ada jawabannya")

    # Pilihan filter cabang, disempitkan filter kota lewat tabel pesanan.
    tabel = {t["name"]: t for t in json.loads(minta(alamat, f"/api/sources/{sumber[0]['id']}/schema"))["tables"]}
    kolom = {f"{n}.{f['name']}": f["id"] for n, t in tabel.items() for f in t["fields"]}
    lewat = lambda n: {"field": kolom[n], "via": kolom["orders.branch_id"]}
    syarat = {"table": tabel["orders"]["id"], "col": lewat("branches.name"), "filters": [{"col": lewat("branches.city"), "op": "=", "args": ["Jakarta"]}]}
    pilihan = lambda **q: json.loads(minta(alamat, f"/api/fields/{kolom['branches.name']}/values?{urllib.parse.urlencode(q)}"))["values"]
    semua, jakarta = pilihan(), pilihan(within=json.dumps(syarat))
    tanya = {"ask": {"native": {"db": sumber[0]["id"], "sql": "SELECT name FROM branches WHERE city = 'Jakarta'"}}}
    benar = {r[0] for r in json.loads(minta(alamat, "/api/run", tanya))["rows"]}
    assert benar and set(jakarta) == benar < set(semua), f"pilihan cabang Jakarta {jakarta}, seharusnya {benar} dari {semua}"
    print(f"{len(jakarta)} dari {len(semua)} cabang cocok dengan kotanya")

    if jendela:
        # Kalau mesin webnya gagal, Tilik pindah ke browser dan jendelanya tercatat tertutup.
        time.sleep(5)
        assert json.loads(minta(alamat, "/api/boot"))["window"], "jendelanya tidak terbuka"
        print("jendelanya terbuka" + ("" if pintu else ", isinya tidak diperiksa"))
        if pintu:
            def tampil():
                try:
                    isi = isi_jendela(pintu, alamat)
                except (OSError, ValueError, KeyError) as e:
                    raise Belum(f"DevTools belum bisa ditanyai: {e!r}")
                if "Coffee shop overview" not in isi:
                    raise Belum(f"isinya baru {isi[:200]!r}")
                return isi

            isi = tunggu("menampilkan dashboard contohnya di jendela", NYALA, proses, tampil)
            print("isi jendelanya:", " / ".join(b for b in isi.splitlines() if b.strip())[:200])
            if papan:
                # Yang dihitung grafik yang sudah digambar, bukan bingkainya.
                isi_jendela(pintu, alamat, f"location.assign('/dashboard/{PAPAN}')")
                n = tunggu("menggambar grafik di dashboardnya", NYALA, proses, lambda: grafik(pintu, alamat))
                print(f"{n} grafik tampil di dashboardnya")
        if papan:
            time.sleep(5)
        if foto:
            gagal = potret(foto)
            assert not gagal, gagal
            ada = titik(foto)
            assert min(ada) >= 20, f"logo Tilik tidak terlihat di layar, titik warnanya hanya {ada}"
            print(f"logo Tilik terlihat di layar, titik warnanya {ada}")
            # Batang dan garis di grafiknya memakai warna yang sama dengan logonya, jadi titiknya jauh lebih banyak.
            assert not papan or max(ada) >= 5000, f"grafiknya tidak terlihat di layar, titik warnanya hanya {ada}"
        if sys.platform == "win32":
            print(("dashboard, " if papan else "halaman depan, ") + memori(proses.pid))

    minta(alamat, "/api/quit", {})
    kode = proses.wait(TUTUP)
    assert kode == 0, f"Tilik ditutup dengan kode {kode}"
    print("tertutup dengan baik")


def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("berkas")
    p.add_argument("--jendela", action="store_true")
    p.add_argument("--native", action="store_true")
    p.add_argument("--foto")
    p.add_argument("--devtools", type=int)
    p.add_argument("--papan", action="store_true")
    a = p.parse_args()
    jendela, windows = a.jendela or a.native, sys.platform == "win32"
    if a.jendela and a.native:
        p.error("pilih salah satu: --jendela atau --native")
    if a.foto and not jendela or a.devtools and not a.jendela:
        p.error("--foto butuh --jendela atau --native, --devtools butuh --jendela")
    if a.papan and not (a.native or a.devtools):
        p.error("--papan butuh --native atau --devtools")
    if a.foto and not windows:
        p.error("--foto hanya bisa di Windows")
    # Di Windows, mesin web kadang masih memegang berkasnya sebentar setelah Tilik ditutup.
    with tempfile.TemporaryDirectory(prefix="tilik-nyala-", ignore_cleanup_errors=True) as t:
        folder, catatan = Path(t) / "data", Path(t) / "keluaran.txt"
        with catatan.open("wb") as keluar:
            proses = subprocess.Popen([Path(a.berkas).resolve(), "--data-dir", folder, *(["--native"] if a.native else [] if jendela else ["--no-browser"])], stdin=subprocess.DEVNULL, stdout=keluar, stderr=keluar,
                                      env={**os.environ, "TILIK_BOARD": str(PAPAN)} if a.native and a.papan else None)
            try:
                periksa(proses, folder, jendela, a.devtools, a.foto, a.papan)
            except (AssertionError, OSError, subprocess.TimeoutExpired) as e:
                if windows and jendela:
                    print(keadaan())
                    if a.foto:
                        print(potret(a.foto) or "")
                sys.exit(f"GAGAL: {e}\n--- keluaran Tilik ---\n{catatan.read_text(errors='replace')}")
            finally:
                if proses.poll() is None:
                    proses.kill()
                    proses.wait()


if __name__ == "__main__":
    main()
