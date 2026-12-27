#!/usr/bin/env python3
"""Kumpulkan teks lisensi semua pustaka yang ikut di dalam program ke THIRD-PARTY-LICENSES.txt."""
import glob, json, os, subprocess, hashlib

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
# Program itu sendiri di tiap sistem, dan halaman untuk browser yang dibawanya.
ASAL = [(".", t) for t in ("x86_64-pc-windows-gnu", "x86_64-unknown-linux-gnu", "aarch64-apple-darwin", "x86_64-apple-darwin")] + [("native/page", "wasm32-unknown-unknown")]
paket, pakai = {}, set()
for asal, t in ASAL:
    m = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", t], cwd=os.path.join(ROOT, asal)))
    paket.update({p["id"]: p for p in m["packages"]})
    simpul = {n["id"]: n for n in m["resolve"]["nodes"]}
    # Dicatat per sistem, karena pustaka yang sama bisa membawa pustaka lain di sistem lain.
    antre, sudah = [m["resolve"]["root"]], set()
    while antre:
        i = antre.pop()
        if i in sudah:
            continue
        sudah.add(i)
        pakai.add(i)
        # Hanya yang benar-benar ikut ke program, bukan alat untuk membangun atau menguji.
        antre += [d["pkg"] for d in simpul[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
teks, kurang = {}, []
for i in sorted(pakai, key=lambda i: (paket[i]["name"], paket[i]["version"], i)):
    p = paket[i]
    if p["name"] in ("tilik", "tilik-native", "tilik-page"):
        continue
    d = os.path.dirname(p["manifest_path"])
    f = sorted({x for pola in ("LICEN[SC]E*", "COPYING*", "NOTICE*", "license*", "COPYRIGHT*") for x in glob.glob(os.path.join(d, pola)) if os.path.isfile(x)})
    nama = f'{p["name"]} {p["version"]} ({p.get("license") or "see its text"})'
    if not f:
        kurang.append(nama + (f' - {p["repository"]}' if p.get("repository") else ""))
    for x in f:
        s = open(x, encoding="utf-8", errors="replace").read().strip()
        teks.setdefault(hashlib.sha256(" ".join(s.split()).encode()).hexdigest(), [s, []])[1].append(nama)
with open(os.path.join(ROOT, "THIRD-PARTY-LICENSES.txt"), "w", encoding="utf-8") as o:
    o.write("LICENSES OF THE LIBRARIES INSIDE TILIK\n\nTilik uses the open source libraries below.\nEach license text is preceded by the list of libraries that use it.\n")
    if kurang:
        o.write("\nThese libraries do not ship a license file in their package, so only the license type is listed:\n" + "".join(f"  - {k}\n" for k in kurang))
    for s, n in sorted(teks.values(), key=lambda v: v[1][0]):
        o.write("\n" + "=" * 78 + "\n" + "".join(f"{x}\n" for x in sorted(set(n))) + "-" * 78 + "\n\n" + s + "\n")
    # DuckDB membawa pustaka lain di dalam kodenya. Kalau DuckDB dinaikkan, berkas ini ikut diperbarui.
    o.write("\n" + "=" * 78 + "\nInside DuckDB\n" + "-" * 78 + "\n\n" + open(os.path.join(ROOT, "vendor/duckdb-licenses.txt"), encoding="utf-8").read())
    o.write("\n" + "=" * 78 + "\nFonts, icons and maps\n" + "-" * 78 + "\n\n" + open(os.path.join(ROOT, "native/assets/licenses.txt"), encoding="utf-8").read())
print(len({(paket[i]["name"], paket[i]["version"]) for i in pakai}), "pustaka,", len(teks), "teks lisensi,", len(kurang), "tanpa berkas")
