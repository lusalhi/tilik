#!/usr/bin/env python3
"""Bungkus hasil kompilasi jadi arsip siap unduh di folder dist/.

Pakai: kemas.py [--windows tilik.exe] [--linux tilik] [--macos Tilik.app]
"""
import argparse, os, re, shutil, stat, tarfile, tempfile, zipfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "../.."))
SINI = os.path.join(ROOT, "tools/kemas")
DIST = os.path.join(ROOT, "dist")
VERSI = re.search(r'^version = "(.+)"', open(os.path.join(ROOT, "Cargo.toml")).read(), re.M).group(1)


def salin(dari, ke, mode, crlf=False):
    data = open(dari, "rb").read()
    if crlf:
        data = data.replace(b"\r\n", b"\n").replace(b"\n", b"\r\n")
    with open(ke, "wb") as f:
        f.write(data)
    os.chmod(ke, mode)


def bungkus_zip(folder, hasil):
    induk = os.path.dirname(folder)
    with zipfile.ZipFile(hasil, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for d, _, isi in sorted(os.walk(folder)):
            for n in sorted(isi):
                p = os.path.join(d, n)
                i = zipfile.ZipInfo.from_file(p, os.path.relpath(p, induk))
                i.create_system, i.compress_type = 3, zipfile.ZIP_DEFLATED
                i.external_attr = (stat.S_IFREG | stat.S_IMODE(os.stat(p).st_mode)) << 16
                with open(p, "rb") as f:
                    z.writestr(i, f.read())


def main():
    a = argparse.ArgumentParser()
    for n in ("windows", "linux", "macos"):
        a.add_argument("--" + n)
    a = a.parse_args()
    os.makedirs(DIST, exist_ok=True)
    lisensi = [os.path.join(ROOT, "LICENSE-MIT"), os.path.join(ROOT, "LICENSE-APACHE"), os.path.join(ROOT, "THIRD-PARTY-LICENSES.txt")]
    with tempfile.TemporaryDirectory() as t:
        def siap(sistem, crlf=False):
            f = os.path.join(t, sistem, "Tilik")
            os.makedirs(f)
            salin(os.path.join(SINI, sistem, "README.txt"), os.path.join(f, "README.txt"), 0o644, crlf)
            for x in lisensi:
                salin(x, os.path.join(f, os.path.basename(x) + (".txt" if "." not in os.path.basename(x) else "")), 0o644, crlf)
            return f
        if a.windows:
            f = siap("windows", crlf=True)
            salin(a.windows, os.path.join(f, "Tilik.exe"), 0o755)
            bungkus_zip(f, os.path.join(DIST, f"Tilik-{VERSI}-Windows.zip"))
        if a.macos:
            f = siap("macos")
            shutil.copytree(a.macos, os.path.join(f, "Tilik.app"))
            bungkus_zip(f, os.path.join(DIST, f"Tilik-{VERSI}-Mac.zip"))
        if a.linux:
            f = siap("linux")
            salin(a.linux, os.path.join(f, "tilik"), 0o755)
            salin(os.path.join(SINI, "linux/install.sh"), os.path.join(f, "install.sh"), 0o755)
            salin(os.path.join(ROOT, "assets/tilik.png"), os.path.join(f, "tilik.png"), 0o644)
            with tarfile.open(os.path.join(DIST, f"Tilik-{VERSI}-Linux.tar.gz"), "w:gz", compresslevel=9) as z:
                def polos(i):
                    i.uid = i.gid = 0
                    i.uname = i.gname = "root"
                    return i
                z.add(f, "Tilik", filter=polos)
    for n in sorted(os.listdir(DIST)):
        print(f"{os.path.getsize(os.path.join(DIST, n)) / 1e6:6.1f} MB  dist/{n}")


if __name__ == "__main__":
    main()
