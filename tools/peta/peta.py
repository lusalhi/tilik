#!/usr/bin/env python3
"""Rangkai peta yang dibawa Tilik: negara di dunia, provinsi Indonesia, dan negara bagian Amerika Serikat.

Pakai: peta.py [folder unduhan]   (bawaannya target/peta)

Hasilnya sudah ada di native/assets/maps, jadi ini hanya dijalankan kalau batas atau nama wilayahnya berubah.
Butuh Node, karena bentuknya disederhanakan dengan mapshaper. Unduhannya sekitar 400 MB.

Asal datanya:
- Negara dan negara bagian: Natural Earth 5.1, domain publik. Batas negaranya mengikuti daftar ISO 3166.
- Provinsi Indonesia: batas kabupaten dan kota dari BPS lewat OCHA, CC BY 3.0 IGO. Digabung jadi 38 provinsi menurut
  UU 14, 15, 16, dan 29 tahun 2022, karena datanya sendiri masih memakai 34 provinsi.

Isi tiap berkas, semua angkanya varint: banyaknya langkah per derajat, banyaknya wilayah, lalu untuk tiap wilayah panjang
teksnya, teksnya, banyaknya garis keliling, dan tiap garis berupa banyaknya titik lalu selisih bujur dan lintang dari titik
sebelumnya. Teksnya "kode|nama|nama daerahnya|sebutan lain|...". Nama daerahnya kosong kalau sama dengan namanya.
"""
import json, math, os, subprocess, sys, unicodedata, urllib.request, zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
KE = ROOT / "native/assets/maps"
SHAPER = "mapshaper@0.8.32"
NE = "https://naciscdn.org/naturalearth/10m/cultural/"
OCHA = "https://data.humdata.org/dataset/84a1d98a-790b-4d66-9d14-bbfa48500802/resource/54b70ea8-1606-45b3-8f71-fbfb22734559/download/idn_admin_boundaries.geojson.zip"

# Kode ISO 3166-2, nomor provinsi, nama Inggris, nama Indonesia, dan sebutan lain. Nomor provinsi di Papua tidak dipakai,
# karena BPS dan Kemendagri memberi nomor yang berbeda untuk provinsi yang sama.
PROVINSI = """
AC 11|Aceh|Aceh|Nanggroe Aceh Darussalam|NAD|Daerah Istimewa Aceh
SU 12|North Sumatra|Sumatera Utara|Sumatra Utara|Sumut|North Sumatera
SB 13|West Sumatra|Sumatera Barat|Sumatra Barat|Sumbar|West Sumatera
RI 14|Riau|Riau
JA 15|Jambi|Jambi
SS 16|South Sumatra|Sumatera Selatan|Sumatra Selatan|Sumsel|South Sumatera
BE 17|Bengkulu|Bengkulu
LA 18|Lampung|Lampung
BB 19|Bangka Belitung Islands|Kepulauan Bangka Belitung|Bangka Belitung|Kep. Bangka Belitung|Babel
KR 21|Riau Islands|Kepulauan Riau|Kep. Riau|Kepri
JK 31|Jakarta|DKI Jakarta|Daerah Khusus Ibukota Jakarta|Daerah Khusus Jakarta|DK Jakarta|DKJ|DKI|Jakarta Raya|Special Capital Region of Jakarta|Jakarta Special Capital Region
JB 32|West Java|Jawa Barat|Jabar
JT 33|Central Java|Jawa Tengah|Jateng
YO 34|Yogyakarta|DI Yogyakarta|Daerah Istimewa Yogyakarta|DIY|Jogja|Jogjakarta|Special Region of Yogyakarta|Yogyakarta Special Region
JI 35|East Java|Jawa Timur|Jatim
BT 36|Banten|Banten
BA 51|Bali|Bali
NB 52|West Nusa Tenggara|Nusa Tenggara Barat|NTB
NT 53|East Nusa Tenggara|Nusa Tenggara Timur|NTT
KB 61|West Kalimantan|Kalimantan Barat|Kalbar
KT 62|Central Kalimantan|Kalimantan Tengah|Kalteng
KS 63|South Kalimantan|Kalimantan Selatan|Kalsel
KI 64|East Kalimantan|Kalimantan Timur|Kaltim
KU 65|North Kalimantan|Kalimantan Utara|Kaltara
SA 71|North Sulawesi|Sulawesi Utara|Sulut
ST 72|Central Sulawesi|Sulawesi Tengah|Sulteng
SN 73|South Sulawesi|Sulawesi Selatan|Sulsel
SG 74|Southeast Sulawesi|Sulawesi Tenggara|Sultra|South East Sulawesi
GO 75|Gorontalo|Gorontalo
SR 76|West Sulawesi|Sulawesi Barat|Sulbar
MA 81|Maluku|Maluku|Moluccas
MU 82|North Maluku|Maluku Utara|Malut
PB -|West Papua|Papua Barat|Pabar
PD -|Southwest Papua|Papua Barat Daya|PBD|South West Papua
PA -|Papua|Papua
PS -|South Papua|Papua Selatan
PT -|Central Papua|Papua Tengah
PE -|Highland Papua|Papua Pegunungan|Papua Highlands
"""
# Kabupaten dan kota dari dua provinsi lama yang sekarang masuk provinsi lain.
PINDAH = {
    "PD": "Sorong|Kota Sorong|Sorong Selatan|Raja Ampat|Tambrauw|Maybrat",
    "PS": "Merauke|Boven Digoel|Mappi|Asmat",
    "PT": "Nabire|Puncak Jaya|Paniai|Mimika|Puncak|Dogiyai|Intan Jaya|Deiyai",
    "PE": "Jayawijaya|Pegunungan Bintang|Yahukimo|Tolikara|Mamberamo Tengah|Yalimo|Lanny Jaya|Nduga",
}
# Sebutan negara yang sering dipakai tapi tidak ada di Natural Earth.
NEGARA = """
US|United States|USA|U.S.|America|AS
GB|UK|Great Britain|Britain|England|Inggris|Inggris Raya|Britania Raya
AE|UAE|UEA|Emirates|Uni Emirat Arab
KR|South Korea|Korea, Republic of|Korea, South|Korea
KP|North Korea|Korea, Democratic People's Republic of|Korea, North
CN|China|PRC|Tiongkok|Cina|RRC|RRT|Mainland China
TW|Taiwan|Taiwan, Province of China|Chinese Taipei
HK|Hong Kong|Hongkong|Hong Kong SAR
MO|Macau|Macao|Makau
RU|Russia|Russian Federation|Rusia
VN|Vietnam|Viet Nam
LA|Laos|Lao People's Democratic Republic|Lao PDR
IR|Iran|Iran, Islamic Republic of
SY|Syria|Syrian Arab Republic|Suriah
TR|Turkey|Türkiye|Turki
CZ|Czech Republic|Czechia|Ceko
MK|North Macedonia|Macedonia|Makedonia Utara
SZ|Eswatini|Swaziland
MM|Myanmar|Burma
CI|Ivory Coast|Côte d'Ivoire|Cote d'Ivoire|Pantai Gading
CD|DR Congo|DRC|Congo, Democratic Republic of the|Congo (Kinshasa)|Democratic Republic of Congo|Kongo-Kinshasa
CG|Congo|Republic of Congo|Congo (Brazzaville)|Congo, Republic of the
TZ|Tanzania|Tanzania, United Republic of
BO|Bolivia|Bolivia, Plurinational State of
VE|Venezuela|Venezuela, Bolivarian Republic of
MD|Moldova|Moldova, Republic of
PS|Palestine|Palestine, State of|Palestinian Territories|State of Palestine|Palestina
FM|Micronesia|Micronesia, Federated States of
BN|Brunei|Brunei Darussalam
TL|Timor-Leste|East Timor|Timor Leste|Timor Timur
CV|Cape Verde|Cabo Verde
NL|Netherlands|The Netherlands|Holland|Belanda
GM|Gambia|The Gambia
BS|Bahamas|The Bahamas
IE|Ireland|Republic of Ireland|Irlandia
VA|Vatican City|Vatican|Holy See
SA|Saudi Arabia|KSA|Arab Saudi|Saudi
NZ|New Zealand|Selandia Baru
BA|Bosnia and Herzegovina|Bosnia
TT|Trinidad and Tobago|Trinidad
SJ|Svalbard and Jan Mayen|Svalbard
CC|Cocos Islands|Cocos (Keeling) Islands
VI|US Virgin Islands|U.S. Virgin Islands|Virgin Islands, U.S.
VG|British Virgin Islands|Virgin Islands, British
ST|São Tomé and Príncipe|Sao Tome and Principe
"""


def sederhana(s):
    """Sama dengan `plain` di atlas.rs."""
    # Huruf tanpa padanan ASCII, misalnya ø, dibuang di sana, jadi di sini juga.
    s = unicodedata.normalize("NFKD", s).lower()
    return "".join(c for c in s if c.isascii() and c.isalnum())


def unduh(dari, ke):
    if not ke.exists():
        print("mengunduh", dari)
        sementara = ke.with_suffix(".tmp")
        with urllib.request.urlopen(dari) as r, open(sementara, "wb") as f:
            while potong := r.read(1 << 20):
                f.write(potong)
        sementara.rename(ke)
    return ke


def shaper(*isi):
    subprocess.run(["npx", "--yes", SHAPER, *map(str, isi)], check=True, env={**os.environ, "NODE_OPTIONS": "--max-old-space-size=8000"})


def varint(n):
    out = bytearray()
    while n > 127:
        out.append(n & 127 | 128)
        n >>= 7
    out.append(n)
    return bytes(out)


def tulis(nama, rapat, wilayah):
    """wilayah: daftar (sebutan, garis). Tiga sebutan pertamanya kode, nama, dan nama daerahnya. Sebutan yang dimiliki dua wilayah hanya dipakai kalau itu nama utamanya."""
    pemilik = {}
    for i, (nama_nama, _) in enumerate(wilayah):
        for k, s in enumerate(nama_nama):
            pemilik.setdefault(sederhana(s), []).append((k > 1, i))
    isi, titik = bytearray(varint(rapat) + varint(len(wilayah))), 0
    for i, (nama_nama, garis) in enumerate(wilayah):
        sudah = {sederhana(nama_nama[1])}
        pakai = [*nama_nama[:2], nama_nama[2] if sederhana(nama_nama[2]) not in sudah else ""]
        sudah.add(sederhana(nama_nama[2]))
        for s in nama_nama[3:]:
            p = sederhana(s)
            if p and p not in sudah and min(pemilik[p])[1] == i:
                sudah.add(p)
                pakai.append(s)
        teks = "|".join(pakai).encode()
        isi += varint(len(teks)) + teks
        bulat = []
        for g in garis:
            # Titik terakhirnya sama dengan yang pertama, jadi tidak ditulis.
            b = [(round(x * rapat), round(y * rapat)) for x, y in g[:-1]]
            b = [p for k, p in enumerate(b) if p != b[k - 1]]
            if len(b) > 2:
                bulat.append(b)
        if not bulat:
            # Negara sekecil Vatikan jadi satu titik setelah dibulatkan, jadi diberi kotak kecil.
            x, y = round(garis[0][0][0] * rapat), round(garis[0][0][1] * rapat)
            bulat = [[(x, y), (x, y + 1), (x + 1, y + 1), (x + 1, y)]]
        isi += varint(len(bulat))
        for b in bulat:
            isi += varint(len(b))
            x = y = 0
            for p in b:
                for beda in (p[0] - x, p[1] - y):
                    isi += varint(beda * 2 if beda >= 0 else -beda * 2 - 1)
                x, y = p
            titik += len(b)
    KE.mkdir(parents=True, exist_ok=True)
    (KE / nama).write_bytes(isi)
    print(f"{nama}: {len(wilayah)} wilayah, {titik} titik, {len(isi) / 1024:.0f} KB")


def luas(r):
    """Luas satu garis keliling, dalam km persegi."""
    tengah = math.cos(math.radians(sum(p[1] for p in r) / len(r)))
    return abs(sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(r, r[1:]))) / 2 * 111.3**2 * tengah


def garis(f, kecil):
    """Garis keliling sebuah wilayah. Pulau yang lebih kecil dari `kecil` tidak ikut, kecuali itu pulau terbesarnya."""
    g = f["geometry"]
    pulau = g["coordinates"] if g["type"] == "MultiPolygon" else [g["coordinates"]]
    besar = max(luas(p[0]) for p in pulau)
    return [r for p in pulau if luas(p[0]) >= min(kecil, besar) for i, r in enumerate(p) if i == 0 or luas(r) >= kecil / 4]


def main():
    di = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/peta").resolve()
    di.mkdir(parents=True, exist_ok=True)

    def buka(alamat):
        zip_ = unduh(alamat, di / alamat.rsplit("/", 1)[1])
        folder = di / zip_.stem
        if not folder.exists():
            with zipfile.ZipFile(zip_) as z:
                z.extractall(folder, [n for n in z.namelist() if "geojson" not in n or n == "idn_admin2.geojson"])
        return folder

    def baca(nama):
        return json.loads((di / nama).read_text(encoding="utf-8"))["features"]

    # Negara. Antartika tidak pernah punya data dan memakan seperlima petanya.
    shaper(next(buka(NE + "ne_10m_admin_0_countries_iso.zip").glob("*.shp")), "-filter", "ADM0_A3 != 'ATA'",
           "-simplify", "interval=5km", "keep-shapes", "-clean", "-o", di / "dunia.json", "format=geojson", "precision=0.0001", "force")
    lain = {b.split("|")[0]: b.split("|")[1:] for b in NEGARA.strip().splitlines()}
    dunia = []
    for f in baca("dunia.json"):
        p = f["properties"]
        kode = p["ISO_A2_EH"]
        utama = lain[kode][0] if kode in lain and len(lain[kode][0]) > 4 else p["NAME_EN"]
        # Wilayah seberang laut Prancis juga bernama "France" di kolom ADMIN, jadi kolom itu tidak dipakai.
        dunia.append(([kode, utama, "", p["ISO_A3_EH"], p["NAME_EN"], p["NAME_LONG"], p["NAME"], p["NAME_ID"], *([p["FORMAL_EN"]] if kode != "FR" else ["French Republic"]), *lain.pop(kode, [])], garis(f, 100)))
    assert not lain, lain
    tulis("world.bin", 100, sorted(dunia, key=lambda w: w[0][0]))

    # Provinsi Indonesia.
    daftar = [b.split("|") for b in PROVINSI.strip().splitlines()]
    nomor = {b[0].split()[1]: b[0].split()[0] for b in daftar}
    baru = {k: v for v, isi in PINDAH.items() for k in isi.split("|")}
    lama = json.dumps({**nomor, "91": "PB", "94": "PA"})
    shaper(next(buka(OCHA).glob("*.geojson")), "-each", f"kode = {json.dumps(baru)}[/^ID9[14]/.test(adm2_srcid) ? adm2_name : ''] || {lama}[adm2_srcid.slice(2, 4)]",
           "-dissolve", "kode", "calc=isi = collect(adm2_name)", "gap-fill-area=20km2",
           "-simplify", "interval=1.5km", "keep-shapes", "-clean", "-o", di / "indonesia.json", "format=geojson", "precision=0.0001", "force")
    bentuk = {f["properties"]["kode"]: f for f in baca("indonesia.json")}
    for v, isi in PINDAH.items():
        dapat = set(bentuk[v]["properties"]["isi"])
        assert dapat == set(isi.split("|")), (v, dapat ^ set(isi.split("|")))
    assert len(bentuk) == len(daftar) == 38, sorted(bentuk)
    indonesia = []
    for b in daftar:
        kode, no = b[0].split()
        indonesia.append((["ID-" + kode, *b[1:], *([no] if no != "-" else [])], garis(bentuk[kode], 15)))
    tulis("indonesia.bin", 500, indonesia)

    # Negara bagian Amerika Serikat.
    shaper(next(buka(NE + "ne_10m_admin_1_states_provinces.zip").glob("*.shp")), "-filter", "iso_a2 == 'US'",
           "-simplify", "interval=4km", "keep-shapes", "-clean", "-o", di / "amerika.json", "format=geojson", "precision=0.0001", "force")
    amerika = [([f["properties"]["iso_3166_2"], f["properties"]["name"], "", f["properties"]["postal"], *(["Washington DC", "Washington, D.C.", "D.C."] if f["properties"]["postal"] == "DC" else [])], garis(f, 100)) for f in baca("amerika.json")]
    assert len(amerika) == 51, len(amerika)
    tulis("states.bin", 200, sorted(amerika, key=lambda w: w[0][0]))


main()
