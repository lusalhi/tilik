#!/usr/bin/env python3
"""Coba installer Tilik di Windows: pasang, buka, pasang ulang, lalu hapus.

Pakai: pasang.py <installer> [--foto <berkas png>]   pasang lewat jendelanya, dan biarkan terpasang untuk uji berikutnya
       pasang.py <installer> --hapus [--foto <png>]  hapus lagi, dulu tanpa datanya, lalu bersama datanya

Yang dipakai folder dan daftar aplikasi yang sebenarnya, jadi hanya boleh dijalankan di mesin uji.
"""
import argparse, json, os, subprocess, sys, tempfile, time
from pathlib import Path

from nyala import keadaan, minta, potret, powershell

BATAS = 90  # detik
KUNCI = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Tilik"

# Tombolnya dicari dari namanya dan ditunggu sampai bisa ditekan, lalu diklik dengan tetikus.
TEKAN = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace U -Name T -MemberDefinition '[DllImport("user32.dll")] public static extern bool SetProcessDPIAware(); [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y); [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, UIntPtr e);'
[void][U.T]::SetProcessDPIAware()
$A = [Windows.Automation.AutomationElement]
$nama = New-Object Windows.Automation.AndCondition((New-Object Windows.Automation.PropertyCondition($A::NameProperty, $env:TOMBOL)), (New-Object Windows.Automation.PropertyCondition($A::IsEnabledProperty, $true)))
for ($i = 0; $i -lt 160; $i++) {
  $w = $A::RootElement.FindFirst('Children', (New-Object Windows.Automation.PropertyCondition($A::NameProperty, $env:JENDELA)))
  $e = if ($w) { $w.FindFirst('Descendants', $nama) }
  if ($e) { break }
  Start-Sleep -Milliseconds 250
}
if (-not $e) { throw "$env:TOMBOL tidak ditemukan" }
if ($env:KLIK) {
  $r = $e.Current.BoundingRectangle
  [void][U.T]::SetCursorPos($r.X + $r.Width / 2, $r.Y + $r.Height / 2)
  Start-Sleep -Milliseconds 200
  [U.T]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [U.T]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
  Start-Sleep -Milliseconds 500
}
'beres'
"""


def tombol(jendela, nama, klik=True):
    hasil = powershell(TEKAN, JENDELA=jendela, TOMBOL=nama, KLIK="ya" if klik else "")
    assert hasil == "beres", f"tombol {nama} di jendela {jendela}: {hasil}"


def tunggu(apa, coba):
    habis = time.monotonic() + BATAS
    while time.monotonic() < habis:
        try:
            if hasil := coba():
                return hasil
        except OSError:
            pass
        time.sleep(0.25)
    raise AssertionError(f"lewat {BATAS} detik, tapi belum {apa}")


def daftar():
    """Isi Tilik di daftar aplikasi Windows, atau None kalau tidak terdaftar."""
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, KUNCI) as k:
            return {n: v for n, v, _ in (winreg.EnumValue(k, i) for i in range(winreg.QueryInfoKey(k)[1]))}
    except FileNotFoundError:
        return None


def tujuan(pintasan):
    return powershell("(New-Object -ComObject WScript.Shell).CreateShortcut($env:P).TargetPath", P=str(pintasan))


def pasang(installer, versi, foto, lokal, rumah, data, pintasan):
    assert daftar() is None and not rumah.exists() and not data.exists(), "mesinnya sudah punya Tilik"
    p = subprocess.Popen([installer])
    tombol("Tilik Setup", "Install", klik=False)
    if foto:
        print(potret(foto) or "")
    tombol("Tilik Setup", "Install")
    tombol("Tilik Setup", "Add an icon to the desktop")
    if foto:
        print(potret(foto.with_stem(foto.stem + "-selesai")) or "")
    tombol("Tilik Setup", "Finish")
    assert p.wait(BATAS) == 0, "installernya gagal"
    isi = {x.name for x in rumah.iterdir()}
    assert isi == {"Tilik.exe", "uninstall.exe", "LICENSE-MIT.txt", "LICENSE-APACHE.txt", "THIRD-PARTY-LICENSES.txt"}, f"isi foldernya {isi}"
    d = daftar()
    assert d and d["DisplayName"] == "Tilik" and d["DisplayVersion"] == versi and d["InstallLocation"] == str(rumah), f"yang terdaftar {d}"
    assert d["EstimatedSize"] > 50_000, f"ukurannya tercatat {d['EstimatedSize']} KB"
    for x in pintasan:
        assert tujuan(x).lower() == str(rumah / "Tilik.exe").lower(), f"{x} membuka {tujuan(x)!r}"
    print(f"Tilik {versi} terpasang di {rumah}")

    # Tombol Finish membuka Tilik, dengan folder data yang sebenarnya.
    port = tunggu("terbuka sendiri", lambda: int((data / "tilik.port").read_text()))
    alamat = f"http://127.0.0.1:{port}"
    tunggu("membuka jendelanya", lambda: json.loads(minta(alamat, "/api/boot"))["window"])
    print("Tilik terbuka setelah dipasang")

    # Selagi Tilik terbuka, programnya tidak boleh rusak setengah jalan.
    waktu = (rumah / "Tilik.exe").stat().st_mtime_ns
    kode = subprocess.run([installer, "/S"], timeout=BATAS).returncode
    assert kode == 3 and (rumah / "Tilik.exe").stat().st_mtime_ns == waktu, f"dipasang selagi terbuka: kode {kode}"
    minta(alamat, "/api/quit", {})
    tunggu("tertutup", lambda: not (data / "tilik.port").exists())
    # Programnya masih dipegang sebentar setelah Tilik berhenti.
    tunggu("terpasang ulang", lambda: subprocess.run([installer, "/S"], timeout=BATAS).returncode == 0)
    print("bisa dipasang ulang setelah Tilik ditutup")

    # Setelah Tilik memperbarui dirinya, versi di daftar aplikasi ikut berganti.
    import winreg
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, KUNCI, 0, winreg.KEY_SET_VALUE) as k:
        winreg.SetValueEx(k, "DisplayVersion", 0, winreg.REG_SZ, "0.0.1")
    with tempfile.TemporaryDirectory(prefix="tilik-pasang-", ignore_cleanup_errors=True) as t:
        p = subprocess.Popen([rumah / "Tilik.exe", "--no-browser", "--no-sample", "--data-dir", t], stdin=subprocess.DEVNULL)
        port = tunggu("menyala", lambda: int((Path(t) / "tilik.port").read_text()))
        tunggu("mencatat versinya", lambda: daftar()["DisplayVersion"] == versi)
        minta(f"http://127.0.0.1:{port}", "/api/quit", {})
        assert p.wait(BATAS) == 0
    print("versi di daftar aplikasi mengikuti programnya")


def hapus(installer, foto, lokal, rumah, data, pintasan):
    hilang = lambda: daftar() is None and not rumah.exists() and not any(x.exists() for x in pintasan)
    d = daftar()
    assert (data / "tilik.db").is_file(), "belum ada datanya"
    (data / "update").mkdir(exist_ok=True)
    # Yang menghapus salinannya di folder sementara, jadi perintahnya selesai lebih dulu.
    assert subprocess.run(d["QuietUninstallString"], timeout=BATAS).returncode == 0
    tunggu("terhapus", hilang)
    assert (data / "tilik.db").is_file() and not (data / "update").exists(), "datanya harus tetap ada, kecuali versi yang menunggu dipasang"
    print("Tilik terhapus, dan datanya tetap ada")

    assert subprocess.run([installer, "/S"], timeout=BATAS).returncode == 0
    subprocess.Popen([rumah / "uninstall.exe"])
    tombol("Tilik Uninstall", "Delete all of that too. This can't be undone.")
    if foto:
        print(potret(foto) or "")
    tombol("Tilik Uninstall", "Remove")
    tombol("Tilik Uninstall", "Close")
    tunggu("terhapus", hilang)
    assert not data.parent.exists(), "datanya masih ada"
    print("Tilik terhapus bersama datanya")


def main():
    p = argparse.ArgumentParser(usage=__doc__)
    p.add_argument("installer")
    p.add_argument("--hapus", action="store_true")
    p.add_argument("--foto", type=Path)
    a = p.parse_args()
    if sys.platform != "win32" or not os.environ.get("CI"):
        p.error("hanya untuk mesin uji Windows, karena Tilik yang sudah terpasang dan datanya ikut terhapus")
    installer = Path(a.installer).resolve()
    versi = installer.name.removeprefix("Tilik-").removesuffix("-Windows-Setup.exe")
    lokal = Path(os.environ["LOCALAPPDATA"])
    rumah, data = lokal / "Programs/Tilik", lokal / "Tilik/data"
    pintasan = [Path(os.environ["APPDATA"]) / "Microsoft/Windows/Start Menu/Programs/Tilik.lnk", Path(powershell("[Environment]::GetFolderPath('Desktop')")) / "Tilik.lnk"]
    try:
        if a.hapus:
            hapus(installer, a.foto, lokal, rumah, data, pintasan)
        else:
            pasang(installer, versi, a.foto, lokal, rumah, data, pintasan)
    except (AssertionError, OSError, subprocess.TimeoutExpired) as e:
        print(keadaan())
        if a.foto:
            print(potret(a.foto.with_stem(a.foto.stem + "-gagal")) or "")
        sys.exit(f"GAGAL: {e}")


if __name__ == "__main__":
    main()
