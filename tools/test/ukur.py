#!/usr/bin/env python3
"""Percobaan sementara: bandingkan cara mengembalikan memori, dengan pengulangan. Pakai: ukur.py <tilik> <ulang mesin> <ulang jendela>"""
import json, os, subprocess, sys, tempfile, time, urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from memory import data, memori
from start import tunggu

exe, mesin, jendela = str(Path(sys.argv[1]).resolve()), int(sys.argv[2]), int(sys.argv[3])


class Tilik:
    def __init__(s, d, cara, *lain, papan=None):
        s.d = d
        (d / "tilik.port").unlink(missing_ok=True)
        s.p = subprocess.Popen([exe, "--data-dir", d, *lain], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                               env={**os.environ, "TILIK_TRIM": str(cara)} | ({"TILIK_BOARD": str(papan)} if papan else {}))
        tunggu("nyala", 60, s.p, lambda: (d / "tilik.port").exists() and (d / "tilik.port").read_text().strip() or None)
        time.sleep(1)

    def api(s, m, j, b=None):
        a = f"http://127.0.0.1:{(s.d / 'tilik.port').read_text().strip()}"
        r = urllib.request.Request(a + j, None if b is None else json.dumps(b).encode(), {"X-Tilik": (s.d / "tilik.key").read_text(), "Content-Type": "application/json"}, method=m)
        with urllib.request.urlopen(r, timeout=180) as x:
            return json.loads(x.read() or b"null")

    def isi(s, db):
        i = s.api("POST", "/api/sources", {"name": "Sales", "engine": "sqlite", "spec": {"path": str(db)}})["id"]
        tunggu("terbaca", 60, s.p, lambda: next((x for x in s.api("GET", "/api/sources") if x["id"] == i and x["status"] == "ready"), None))
        return s.api("POST", "/api/cards", {"name": "All sales", "ask": {"native": {"db": i, "sql": "SELECT * FROM sales"}}, "display": "table"})["id"]

    def salin(s, k, kali=5):
        time.sleep(3)
        out = [memori(s.p)]
        for _ in range(kali):
            s.api("POST", f"/api/cards/{k}/copy", {})
            time.sleep(2.5)
            out.append(memori(s.p))
        return " ".join(f"{a:.0f}/{b:.0f}" for a, b in out)

    def tutup(s):
        try:
            s.api("POST", "/api/quit", {})
            s.p.wait(20)
        except Exception:
            s.p.kill()
            s.p.wait()


def tanpa(cara, db):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
        s = Tilik(Path(t) / "d", cara, "--no-browser", "--no-sample")
        try:
            return f"mesin cara {cara}: {s.salin(s.isi(db))}"
        finally:
            s.tutup()


def dengan(cara, db):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
        s = Tilik(Path(t) / "d", cara, "--no-browser", "--no-sample")
        k = s.isi(db)
        b = s.api("POST", "/api/boards", {"name": "B", "tiles": [{"card_id": k, "x": 0, "y": 0, "w": 12, "h": 6}]})["id"]
        s.tutup()
        s = Tilik(Path(t) / "d", cara, "--no-sample", papan=b)
        try:
            time.sleep(5)
            buka = s.api("GET", "/api/boot")["window"]
            return f"jendela ({buka}) cara {cara}: {s.salin(k)}"
        finally:
            s.tutup()


def aman(f, *a):
    try:
        return f(*a)
    except Exception as e:
        return f"{f.__name__} {a[0]} gagal: {e!r}"


with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as t:
    db = Path(t) / "sales.db"
    data(db)
    with ThreadPoolExecutor(2) as x:
        hasil = list(x.map(lambda c: aman(tanpa, c, db), [c for _ in range(mesin) for c in (0, 1, 2, 3)]))
    print("::notice::" + "%0A".join(sorted(hasil)), flush=True)
    hasil = [aman(dengan, c, db) for _ in range(jendela) for c in (0, 2, 3)]
    print("::notice::" + "%0A".join(sorted(hasil)), flush=True)
