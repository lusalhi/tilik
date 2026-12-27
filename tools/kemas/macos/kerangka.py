#!/usr/bin/env python3
"""Tulis ulang isi kerangka/ dari daftar simbol yang belum ketemu saat merangkai versi macOS.

Pakai: kerangka.py <berkas berisi nama simbol, satu per baris>

Isinya hanya nama fungsi dan alamat pustaka yang sudah ada di setiap Mac. Tidak ada berkas Apple yang disalin.
Simbol yang letaknya tidak pasti sengaja tidak didaftarkan: dirangkai dengan `-undefined dynamic_lookup`,
jadi macOS mencarinya sendiri di semua pustaka yang dimuat.
"""
import os, re, sys

SINI = os.path.join(os.path.dirname(os.path.abspath(__file__)), "kerangka")
KERANGKA = ["AppKit", "ApplicationServices", "Carbon", "CoreFoundation", "CoreGraphics", "CoreText", "CoreVideo", "Foundation", "IOKit", "IOSurface", "ImageIO", "Network", "QuartzCore", "SystemConfiguration", "WebKit"]
OBJC = r"_(objc_|class_|object_|sel_|protocol_|method_|ivar_|imp_|OBJC_EHTYPE_id$|__objc_personality_v0$)"
# CGImageSource dan CGImageDestination ada di ImageIO, walaupun awalannya sama dengan CoreGraphics.
ATURAN = [(r"_k?CGImage(Source|Destination|Propert)", "ImageIO"), (r"_k?CF[A-Z]", "CoreFoundation"), (r"_k?CG[A-Z]", "CoreGraphics"), (r"_k?CV[A-Z]", "CoreVideo"), (r"_k?SC[A-Z]", "SystemConfiguration"), (OBJC, "objc")]


def tulis(berkas, alamat, simbol):
    os.makedirs(os.path.dirname(berkas), exist_ok=True)
    isi = f"""--- !tapi-tbd
# Ditulis sendiri untuk merangkai dari Linux. Isinya hanya nama fungsi yang dipakai Tilik.
# Pustaka aslinya sudah ada di setiap Mac.
tbd-version: 4
targets: [ x86_64-macos, arm64-macos ]
install-name: '{alamat}'
current-version: 1
compatibility-version: 1
"""
    if simbol:
        isi += "exports:\n  - targets: [ x86_64-macos, arm64-macos ]\n    symbols: [ " + ", ".join(sorted(simbol)) + " ]\n"
    open(berkas, "w").write(isi + "...\n")


pakai = {k: set() for k in KERANGKA + ["objc"]}
sisa = []
for s in sorted({l.strip() for l in open(sys.argv[1]) if l.strip()}):
    k = next((k for p, k in ATURAN if re.match(p, s)), None)
    pakai[k].add(s) if k else sisa.append(s)
for k in KERANGKA:
    tulis(f"{SINI}/{k}.framework/{k}.tbd", f"/System/Library/Frameworks/{k}.framework/Versions/{'C' if k == 'AppKit' or k == 'Foundation' else 'A'}/{k}", pakai[k])
tulis(f"{SINI}/lib/libobjc.tbd", "/usr/lib/libobjc.A.dylib", pakai["objc"])
print({k: len(v) for k, v in pakai.items()})
print("dicari saat dijalankan:", " ".join(sisa))
