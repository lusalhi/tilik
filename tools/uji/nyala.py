#!/usr/bin/env python3
"""Nyalakan Tilik dengan folder data sementara, pastikan isinya bekerja, lalu tutup lagi.

Pakai: nyala.py <berkas tilik> [--jendela [--foto <berkas png>] [--papan [--salin <berkas png>]]]

Dengan --jendela, Tilik harus bisa membuka jendelanya sendiri. Tanpa itu hanya mesinnya yang diuji.
Yang diuji hanya bingkai jendelanya, kecuali kalau ada --foto atau --papan.
--foto memeriksa isinya dari gambar layarnya. Di Linux butuh ImageMagick dan layar X11, misalnya lewat xvfb-run.
Layarnya dipotret sebelum Tilik ditutup, termasuk kalau ujinya gagal. Memori yang dipakai jendelanya ikut dicatat.
--papan membuka dashboard contoh, bukan halaman depan, dan memastikan jendelanya benar-benar membaca dashboard itu.
--salin menekan "Copy as image" di dashboard itu, memeriksa isi papan klipnya, lalu memperbesar tampilannya dengan Ctrl +.
"""
import argparse, gzip, json, os, subprocess, sys, tempfile, time, urllib.error, urllib.parse, urllib.request, zlib
from pathlib import Path

NYALA, SIAP, TUTUP = 60, 240, 20  # batas tunggu dalam detik
PAPAN = 1  # nomor dashboard contoh di folder data yang baru


def minta(alamat, jalur, isi=None, folder=None):
    """folder: folder data Tilik, tempat kuncinya dicatat. Tanpa itu hanya halamannya yang bisa diminta."""
    data = None if isi is None else json.dumps(isi).encode()
    kepala = ({} if folder is None else {"X-Tilik": (Path(folder) / "tilik.key").read_text()}) | ({} if isi is None else {"Content-Type": "application/json"})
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


def powershell(perintah, **env):
    h = subprocess.run(["powershell", "-NoProfile", "-Command", perintah], capture_output=True, text=True, errors="replace", timeout=60, env={**os.environ, **env})
    return (h.stdout + h.stderr).strip()


JENDELA_MAC = """
import CoreGraphics
import Foundation
let semua = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for w in semua where (w["kCGWindowOwnerName"] as? String ?? "").lowercased() == "tilik" && (w["kCGWindowLayer"] as? Int) == 0 {
    print(w["kCGWindowNumber"] as? Int ?? 0)
}
"""


def potret(foto):
    """Alasan layarnya tidak bisa dipotret, atau None kalau berhasil."""
    foto = Path(foto).resolve()
    foto.unlink(missing_ok=True)
    if sys.platform == "darwin":
        # Hanya jendelanya, supaya warna di gambar latar layarnya tidak ikut dihitung.
        cari = subprocess.run(["swift", "-"], input=JENDELA_MAC, capture_output=True, text=True, timeout=120)
        nomor = cari.stdout.split()
        print(f"jendela Tilik di layar: {nomor} {cari.stderr.strip()[-300:]}")
        subprocess.run(["screencapture", "-x", *(["-o", "-l", nomor[0]] if nomor else []), foto], timeout=30)
        if not nomor:
            return "jendelanya tidak ditemukan di layar"
        if not foto.is_file():
            return "layarnya tidak bisa dipotret"
        return print(f"layarnya dipotret ke {foto.name}")
    if sys.platform == "linux":
        h = subprocess.run(["import", "-window", "root", f"png24:{foto}"], capture_output=True, text=True, timeout=60)
        return print(f"layarnya dipotret ke {foto.name}") if foto.is_file() else f"layarnya tidak bisa dipotret: {h.stderr.strip()}"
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


# Tombolnya dicari dari namanya, seperti yang dilakukan pembaca layar, lalu diklik dengan tetikus.
TEKAN = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Windows.Forms, System.Drawing
Add-Type -Namespace U -Name T -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);'
[void][U.T]::SetProcessDPIAware()
$A = [Windows.Automation.AutomationElement]
function cari($di, $sifat, $isi, $lingkup) {
  for ($i = 0; $i -lt 40; $i++) {
    $e = $di.FindFirst($lingkup, (New-Object Windows.Automation.PropertyCondition($sifat, $isi)))
    if ($e) { return $e }
    Start-Sleep -Milliseconds 250
  }
  throw "$isi tidak ditemukan"
}
function klik($nama) {
  $r = (cari $jendela $A::NameProperty $nama 'Descendants').Current.BoundingRectangle
  [void][U.T]::SetCursorPos($r.X + $r.Width / 2, $r.Y + $r.Height / 2)
  Start-Sleep -Milliseconds 200
  [U.T]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [U.T]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 800
}
$jendela = cari $A::RootElement $A::ProcessIdProperty ([int]$env:NOMOR) 'Children'
[Windows.Forms.Clipboard]::Clear()
klik 'More'
klik 'Copy as image'
for ($i = 0; $i -lt 40 -and -not [Windows.Forms.Clipboard]::ContainsImage(); $i++) { Start-Sleep -Milliseconds 250 }
if (-not [Windows.Forms.Clipboard]::ContainsImage()) { throw 'papan klipnya tidak berisi gambar' }
$g = [Windows.Forms.Clipboard]::GetImage()
$g.Save($env:SALIN, [Drawing.Imaging.ImageFormat]::Png)
"$($g.Width) x $($g.Height)"
[Windows.Forms.SendKeys]::SendWait('^='); Start-Sleep -Milliseconds 500
[Windows.Forms.SendKeys]::SendWait('^='); Start-Sleep -Milliseconds 1500
"""


def salin(proses, folder, gambar):
    gambar = Path(gambar).resolve()
    gambar.unlink(missing_ok=True)
    pesan = powershell(TEKAN, NOMOR=str(proses.pid), SALIN=str(gambar))
    assert gambar.is_file(), f"dashboardnya tidak tersalin: {pesan}"
    ada = titik(gambar, 1500)
    assert max(ada) >= 5000, f"grafiknya tidak ada di gambar yang tersalin, titik warnanya hanya {ada}"
    print(f"dashboardnya tersalin sebagai gambar {pesan}, titik warnanya {ada}")
    besar = folder / "window" / "zoom"
    isi = besar.read_text() if besar.is_file() else "tidak ada"
    assert isi == "1.25", f"Ctrl + tidak memperbesar tampilannya, yang tersimpan: {isi}"
    print("tampilannya membesar jadi 125%")


def titik(foto, batas=10**9):
    """Berapa titik di foto yang warnanya sama dengan tiga warna logo Tilik, di tema terang atau gelap.

    Di macOS warnanya sedikit bergeser mengikuti layarnya, jadi yang mirip ikut dihitung. batas: banyaknya baris yang dibaca.
    """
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
    beda, dikenal = 40 if sys.platform == "darwin" else 0, {}
    def warna_logo(t):
        if t not in dikenal:
            dekat = min(logo, key=lambda x: max(abs(a - b) for a, b in zip(x, t)))
            dikenal[t] = logo[dekat] if max(abs(a - b) for a, b in zip(dekat, t)) <= beda else None
        return dikenal[t]
    jumlah, atas, baris = [0] * 6, bytearray(lebar * n), lebar * n + 1
    for y in range(min(tinggi, batas)):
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
            k = warna_logo(bytes(b[i:i + 3]))
            if k is not None:
                jumlah[k] += 1
        atas = b
    return max(jumlah[:3], jumlah[3:], key=min)


def keadaan():
    """Jendela yang sedang ada di Windows, untuk menelusuri kegagalan."""
    return powershell("Get-Process | ? MainWindowTitle | % { 'jendela: ' + $_.ProcessName + ' | ' + $_.MainWindowTitle }")


def periksa(proses, folder, jendela, foto, papan, gambar):
    def port():
        try:
            return int((folder / "tilik.port").read_text())
        except (OSError, ValueError):
            return None

    alamat = f"http://127.0.0.1:{tunggu('nyala', NYALA, proses, port)}"
    api = lambda jalur, isi=None: minta(alamat, jalur, isi, folder)

    # Akun lain di komputer ini bisa menyambung ke port yang sama, tapi tidak bisa membaca kuncinya.
    for jalur, isi in [("/api/boot", None), ("/api/quit", {})]:
        try:
            minta(alamat, jalur, isi)
            raise AssertionError(f"{jalur} menjawab tanpa kunci")
        except urllib.error.HTTPError as e:
            assert e.code in (401, 403), f"{jalur} tanpa kunci: {e.code}"

    def siap():
        b = json.loads(api("/api/boot"))
        return None if b["preparing"] else b

    boot = tunggu("selesai menyiapkan data contoh", SIAP, proses, siap)
    print(f"Tilik {boot['version']} menyala di {alamat}")

    assert "<title>Tilik</title>" in api("/"), "halaman utamanya bukan halaman Tilik"
    # Isi halamannya dikirim padat, dan harus utuh setelah dibuka.
    with urllib.request.urlopen(alamat + "/tilik.wasm", timeout=60) as r:
        jenis, isi = r.headers["Content-Type"], gzip.decompress(r.read())
    assert jenis == "application/wasm" and isi[:4] == b"\0asm", f"antarmukanya rusak: {jenis}, {isi[:4]}"

    sumber = json.loads(api("/api/sources"))
    assert [s["status"] for s in sumber] == ["ready"], f"data contoh tidak siap: {sumber}"
    pustaka = json.loads(api("/api/library"))
    assert not papan or any(x["kind"] == "board" and x["id"] == PAPAN for x in pustaka), f"dashboard contohnya bukan nomor {PAPAN}"
    kartu = [x for x in pustaka if x["kind"] == "card"]
    assert kartu, "tidak ada pertanyaan contoh"
    for k in kartu:
        assert json.loads(api(f"/api/cards/{k['id']}/run", {}))["rows"], f"pertanyaan \"{k['name']}\" tidak ada isinya"
    print(f"{len(kartu)} pertanyaan contoh ada jawabannya")

    # Pilihan filter cabang, disempitkan filter kota lewat tabel pesanan.
    tabel = {t["name"]: t for t in json.loads(api(f"/api/sources/{sumber[0]['id']}/schema"))["tables"]}
    kolom = {f"{n}.{f['name']}": f["id"] for n, t in tabel.items() for f in t["fields"]}
    lewat = lambda n: {"field": kolom[n], "via": kolom["orders.branch_id"]}
    syarat = {"table": tabel["orders"]["id"], "col": lewat("branches.name"), "filters": [{"col": lewat("branches.city"), "op": "=", "args": ["Jakarta"]}]}
    pilihan = lambda **q: json.loads(api(f"/api/fields/{kolom['branches.name']}/values?{urllib.parse.urlencode(q)}"))["values"]
    semua, jakarta = pilihan(), pilihan(within=json.dumps(syarat))
    tanya = {"ask": {"native": {"db": sumber[0]["id"], "sql": "SELECT name FROM branches WHERE city = 'Jakarta'"}}}
    benar = {r[0] for r in json.loads(api("/api/run", tanya))["rows"]}
    assert benar and set(jakarta) == benar < set(semua), f"pilihan cabang Jakarta {jakarta}, seharusnya {benar} dari {semua}"
    print(f"{len(jakarta)} dari {len(semua)} cabang cocok dengan kotanya")

    if jendela:
        # Kalau jendelanya gagal, Tilik berhenti atau pindah ke browser, dan jendelanya tercatat tertutup.
        time.sleep(5)
        assert json.loads(api("/api/boot"))["window"], "jendelanya tidak terbuka"
        print("jendelanya terbuka" + ("" if foto else ", isinya tidak diperiksa"))
        if papan:
            dilihat = lambda: next(x["seen_at"] for x in json.loads(api("/api/library")) if x["kind"] == "board" and x["id"] == PAPAN)
            print(f"jendelanya membaca dashboard contoh pada {tunggu('membaca dashboard contohnya', 30, proses, dilihat)}")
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
        if gambar:
            try:
                salin(proses, folder, gambar)
            finally:
                if foto:
                    print(potret(Path(foto).with_stem(Path(foto).stem + "-besar")) or "")

    api("/api/quit", {})
    kode = proses.wait(TUTUP)
    assert kode == 0, f"Tilik ditutup dengan kode {kode}"
    print("tertutup dengan baik")


def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("berkas")
    p.add_argument("--jendela", action="store_true")
    p.add_argument("--foto")
    p.add_argument("--papan", action="store_true")
    p.add_argument("--salin")
    a = p.parse_args()
    windows = sys.platform == "win32"
    if (a.foto or a.papan) and not a.jendela:
        p.error("--foto dan --papan butuh --jendela")
    if a.salin and not a.papan:
        p.error("--salin butuh --papan")
    # Di Windows, berkasnya kadang masih dipegang sebentar setelah Tilik ditutup.
    with tempfile.TemporaryDirectory(prefix="tilik-nyala-", ignore_cleanup_errors=True) as t:
        folder, catatan = Path(t) / "data", Path(t) / "keluaran.txt"
        with catatan.open("wb") as keluar:
            proses = subprocess.Popen([Path(a.berkas).resolve(), "--data-dir", folder, *([] if a.jendela else ["--no-browser"])], stdin=subprocess.DEVNULL, stdout=keluar, stderr=keluar,
                                      env={**os.environ, "TILIK_BOARD": str(PAPAN)} if a.papan else None)
            try:
                periksa(proses, folder, a.jendela, a.foto, a.papan, a.salin)
            except (AssertionError, OSError, subprocess.TimeoutExpired) as e:
                if windows and a.jendela:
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
