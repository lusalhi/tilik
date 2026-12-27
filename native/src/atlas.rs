//! Peta yang dibawa aplikasi, supaya tidak perlu internet: negara, provinsi Indonesia, dan negara bagian Amerika Serikat.
//! Berkasnya dibuat oleh tools/peta/peta.py.
use crate::data::{Col, Res};
use crate::model::{extra, key_of};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::rc::Rc;

/// Kiri, atas, kanan, bawah.
pub type Room = (f64, f64, f64, f64);
pub type Ring = Vec<(f64, f64)>;

pub struct Region {
    pub code: String,
    pub name: String,
    /// Nama dalam bahasa daerahnya sendiri, misalnya "Jawa Barat".
    pub own: String,
    /// Garis batasnya dalam bujur dan lintang. Yang pertama pulau terbesarnya.
    pub rings: Vec<Ring>,
}
pub struct Area {
    pub id: &'static str,
    pub regions: Vec<Region>,
    names: HashMap<String, usize>,
}
pub const AREAS: [(&str, &str); 3] = [("world", "Countries"), ("id", "Indonesian provinces"), ("us", "US states")];

/// Angka pertama di sisa berkasnya. Tujuh bit per bita, yang kecil dulu.
fn next(data: &mut &[u8]) -> i64 {
    let (mut v, mut by) = (0, 0);
    while let Some((b, rest)) = data.split_first() {
        *data = rest;
        v |= ((b & 127) as i64) << by;
        by += 7;
        if *b < 128 {
            break;
        }
    }
    v
}
fn read(id: &'static str, mut data: &[u8]) -> Area {
    let d = &mut data;
    let (per, n) = (next(d) as f64, next(d));
    let (mut regions, mut names) = (Vec::new(), HashMap::new());
    for i in 0..n as usize {
        let long = next(d) as usize;
        let (text, rest) = d.split_at(long);
        *d = rest;
        let text = String::from_utf8_lossy(text);
        let all: Vec<&str> = text.split('|').collect();
        for t in all.iter().filter(|t| !t.is_empty()) {
            names.entry(plain(t)).or_insert(i);
        }
        let step = |v: i64| if v % 2 == 0 { v / 2 } else { -(v + 1) / 2 };
        let mut rings: Vec<Ring> = (0..next(d)).map(|_| {
            let (mut x, mut y) = (0, 0);
            (0..next(d)).map(|_| {
                x += step(next(d));
                y += step(next(d));
                (x as f64 / per, y as f64 / per)
            }).collect()
        }).collect();
        rings.sort_by(|a, b| span(b).total_cmp(&span(a)));
        let [code, name, own] = [0, 1, 2].map(|k| all.get(k).copied().unwrap_or_default());
        regions.push(Region { code: code.into(), name: name.into(), own: if own.is_empty() { name } else { own }.into(), rings });
    }
    Area { id, regions, names }
}
thread_local! { static READY: RefCell<HashMap<&'static str, &'static Area>> = RefCell::default(); }
/// Baru dibaca saat pertama kali dipakai, lalu diingat.
pub fn area(id: &str) -> &'static Area {
    let id = AREAS.iter().map(|a| a.0).find(|a| *a == id).unwrap_or("world");
    READY.with(|r| *r.borrow_mut().entry(id).or_insert_with(|| Box::leak(Box::new(read(id, match id {
        "id" => include_bytes!("../assets/maps/indonesia.bin"),
        "us" => include_bytes!("../assets/maps/states.bin"),
        _ => include_bytes!("../assets/maps/world.bin"),
    })))))
}

/// Huruf kecil tanpa aksen, spasi, dan tanda baca. Harus sama dengan `sederhana` di tools/peta/peta.py.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'a'..='z' | '0'..='9' => out.push(c),
            'à'..='å' | 'ā' | 'ă' | 'ą' | 'ạ' | 'ả' | 'ấ'..='ặ' => out.push('a'),
            'ç' | 'ć' | 'č' => out.push('c'),
            'è'..='ë' | 'ē' | 'ė' | 'ę' | 'ě' | 'ẹ'..='ệ' => out.push('e'),
            'ì'..='ï' | 'ī' | 'į' | 'ị' => out.push('i'),
            'ñ' | 'ń' | 'ň' => out.push('n'),
            'ò'..='ö' | 'ō' | 'ő' | 'ọ'..='ợ' => out.push('o'),
            'ù'..='ü' | 'ū' | 'ů' | 'ű' | 'ụ'..='ự' => out.push('u'),
            'ý' | 'ÿ' => out.push('y'),
            'š' | 'ś' | 'ş' | 'ș' => out.push('s'),
            'ž' | 'ź' | 'ż' => out.push('z'),
            'ğ' => out.push('g'),
            'ţ' | 'ț' => out.push('t'),
            'ř' => out.push('r'),
            _ => {}
        }
    }
    out
}
impl Area {
    /// Wilayah yang disebut sebuah nama, kode, atau singkatan. "Provinsi Jawa Barat" sama dengan "West Java".
    pub fn find(&self, s: &str) -> Option<usize> {
        let s = plain(s);
        let at = |s: &str| self.names.get(s).copied();
        const MORE: [&str; 7] = ["provinsi", "propinsi", "province", "prov", "stateof", "state", "the"];
        at(&s).or_else(|| MORE.iter().find_map(|w| s.strip_prefix(w).and_then(at).or_else(|| s.strip_suffix(w).and_then(at))))
    }
    pub fn of(&self, v: &Value) -> Option<usize> {
        match v {
            Value::String(s) => self.find(s),
            Value::Number(n) => self.find(&n.to_string()),
            _ => None,
        }
    }
    /// Apakah tulisan ini hanya kode, jadi nama wilayahnya lebih enak dibaca.
    pub fn is_code(&self, i: usize, s: &str) -> bool {
        plain(s).len() <= 3 || s.eq_ignore_ascii_case(&self.regions[i].code) || s.bytes().all(|b| b.is_ascii_digit())
    }
}

// Kolom mana yang berisi letak

/// Isi sebuah hasil yang bisa digambar di peta.
#[derive(Clone, Copy)]
pub enum Plan {
    /// Kolom lintang dan bujur.
    Spots(usize, usize),
    /// Kolom nama wilayah, dan peta yang memuatnya.
    Lands(usize, &'static Area),
}
fn named(res: &Res, viz: &Value, k: &str) -> Option<usize> {
    let n = viz[k].as_str()?;
    res.cols.iter().position(|c| c.name == n)
}
/// Kolom lintang dan bujur. Di hasil SQL artinya tidak dikenal, jadi dilihat dari namanya.
pub fn spots(res: &Res, viz: &Value) -> Option<(usize, usize)> {
    let find = |k: &str, means: &str, words: &[&str]| {
        let nums = || (0..res.cols.len()).filter(|&i| res.cols[i].is_num() && !extra(&res.cols[i]));
        let called = |c: &Col| [&c.name, &c.label].iter().any(|s| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| words.contains(&w)));
        named(res, viz, k).filter(|&i| res.cols[i].is_num()).or_else(|| nums().find(|&i| res.cols[i].means(means))).or_else(|| nums().find(|&i| called(&res.cols[i])))
    };
    let lat = find("lat", "latitude", &["lat", "latitude", "lintang"])?;
    let lon = find("lon", "longitude", &["lon", "lng", "long", "longitude", "bujur"])?;
    (lat != lon).then_some((lat, lon))
}
/// Kolom tulisan yang bisa berisi nama wilayah.
pub fn texts(res: &Res) -> impl Iterator<Item = usize> + '_ {
    (0..res.cols.len()).filter(|&i| res.cols[i].ty == "text" && !res.cols[i].role("metric") && !extra(&res.cols[i]))
}
/// Kolom nama wilayah dan petanya. Dipilih yang paling banyak cocok. Kalau sama banyak, misalnya "Georgia", arti kolomnya yang menentukan.
pub fn lands(res: &Res, viz: &Value) -> Option<(usize, &'static Area)> {
    let (x, want) = (named(res, viz, "x"), viz["area"].as_str().filter(|a| AREAS.iter().any(|b| b.0 == *a)));
    let mut best: Option<((usize, bool), usize, &'static Area)> = None;
    for i in x.map_or_else(|| texts(res).collect(), |x| vec![x]) {
        let mut seen = HashSet::new();
        let all: Vec<&Value> = res.rows.iter().map(|r| &r[i]).filter(|v| !v.is_null() && seen.insert(key_of(v))).take(300).collect();
        for (id, _) in AREAS.iter().filter(|a| want.is_none_or(|w| w == a.0)) {
            let area = area(id);
            let hit = all.iter().filter(|v| area.of(v).is_some()).count();
            let fits = res.cols[i].means(if *id == "world" { "country" } else { "state" });
            // Beberapa nama yang kebetulan sama belum berarti kolomnya berisi wilayah.
            if (hit * 3 >= all.len() && hit > 0 || x.is_some() && (want.is_some() || hit > 0)) && best.as_ref().is_none_or(|b| (hit, fits) > b.0) {
                best = Some(((hit, fits), i, area));
            }
        }
    }
    best.map(|b| (b.1, b.2)).or_else(|| x.map(|x| (x, area(want.unwrap_or("world")))))
}
/// Wilayah hanya bisa diwarnai kalau ada angkanya, dan satu wilayah hanya punya satu angka.
fn colorable(res: &Res) -> Result<(), &'static str> {
    let dims = res.cols.iter().filter(|c| c.role("dim")).count();
    let grouped = dims > 0 || res.cols.iter().any(|c| c.role("metric"));
    if !res.cols.iter().any(|c| c.is_num() && !extra(c) && if grouped { c.role("metric") } else { !crate::model::is_key(c) }) {
        Err("Coloring regions on a map needs at least one number column.")
    } else if dims > 1 {
        Err("Coloring regions on a map needs exactly one group.")
    } else {
        Ok(())
    }
}
/// Titik kalau letaknya diketahui, kalau tidak wilayah.
pub fn plan(res: &Res, viz: &Value) -> Result<Plan, &'static str> {
    let spots = spots(res, viz).map(|(a, b)| Plan::Spots(a, b));
    let lands = || lands(res, viz).ok_or("Needs latitude and longitude, or names of countries, Indonesian provinces, or US states.").and_then(|(x, a)| colorable(res).map(|_| Plan::Lands(x, a)));
    match spots {
        Some(s) if viz["map"] == "regions" => Ok(lands().unwrap_or(s)),
        Some(s) => Ok(s),
        None => lands(),
    }
}

// Dari bujur dan lintang ke bidang datar

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Flat {
    /// Seluruh dunia. Luas tiap negara sebanding dengan luas aslinya.
    Globe,
    /// Sebagian dunia. Bentuknya tidak miring di mana pun letaknya.
    Near,
    /// Amerika Serikat. Alaska dan Hawaii dipindah ke pojok kiri bawah.
    States,
}
impl Flat {
    pub fn id(self) -> &'static str {
        match self {
            Flat::Globe => "globe",
            Flat::Near => "near",
            Flat::States => "states",
        }
    }
}
fn cone(lon: f64, lat: f64, (lon0, lat0, a, b): (f64, f64, f64, f64)) -> (f64, f64) {
    let r = |v: f64| v.to_radians();
    let n = (r(a).sin() + r(b).sin()) / 2.0;
    let c = r(a).cos().powi(2) + 2.0 * n * r(a).sin();
    let far = |lat: f64| (c - 2.0 * n * r(lat).sin()).max(0.0).sqrt() / n;
    // Ujung Kepulauan Aleut ada di seberang garis tanggal.
    let turn = n * r((lon - lon0 + 540.0).rem_euclid(360.0) - 180.0);
    ((far(lat) * turn.sin()).to_degrees(), (far(lat0) - far(lat) * turn.cos()).to_degrees())
}
impl Flat {
    /// Letaknya di bidang datar. Satuannya kira-kira derajat, dan y mengarah ke bawah.
    pub fn at(self, lon: f64, lat: f64) -> (f64, f64) {
        match self {
            // Equal Earth: B. Šavrič, T. Patterson, dan B. Jenny, 2018.
            Flat::Globe => {
                const A: [f64; 4] = [1.340264, -0.081106, 0.000893, 0.003796];
                let m = 3f64.sqrt() / 2.0;
                let t = (m * lat.to_radians().sin()).asin();
                let (t2, t6) = (t * t, t.powi(6));
                let x = lon * t.cos() / (m * (A[0] + 3.0 * A[1] * t2 + t6 * (7.0 * A[2] + 9.0 * A[3] * t2)));
                (x, -(t * (A[0] + A[1] * t2 + t6 * (A[2] + A[3] * t2))).to_degrees())
            }
            Flat::Near => (lon, -(45.0 + lat.clamp(-85.0, 85.0) / 2.0).to_radians().tan().ln().to_degrees()),
            Flat::States => {
                // Alaska, Hawaii, lalu sisanya.
                let (x, y) = if lat > 50.0 {
                    let (x, y) = cone(lon, lat, (-154.0, 50.0, 55.0, 65.0));
                    (x * 0.35 - 17.6, y * 0.35 - 11.2)
                } else if lon < -140.0 {
                    let (x, y) = cone(lon, lat, (-157.0, 20.0, 8.0, 18.0));
                    (x - 9.0, y - 11.3)
                } else {
                    cone(lon, lat, (-96.0, 37.5, 29.5, 45.5))
                };
                (x, -y)
            }
        }
    }
}

pub fn span(r: &[(f64, f64)]) -> f64 {
    let n = r.len();
    (0..n).map(|i| (r[i], r[(i + 1) % n])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>().abs() / 2.0
}
pub fn room(pts: impl IntoIterator<Item = (f64, f64)>) -> Option<Room> {
    pts.into_iter().fold(None, |r: Option<Room>, (x, y)| Some(r.map_or((x, y, x, y), |r| (r.0.min(x), r.1.min(y), r.2.max(x), r.3.max(y)))))
}
pub fn holds(ring: &[(f64, f64)], x: f64, y: f64) -> bool {
    let (mut on, mut j) = (false, ring.len().wrapping_sub(1));
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[j]);
        if (a.1 > y) != (b.1 > y) && x < (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0 {
            on = !on;
        }
        j = i;
    }
    on
}
/// Titik di dalam sebuah bentuk yang enak ditulisi: titik beratnya, atau tengah potongan terlebar kalau titik beratnya di luar.
fn middle(r: &[(f64, f64)]) -> (f64, f64) {
    let (mut a, mut x, mut y) = (0.0, 0.0, 0.0);
    let o = r.first().copied().unwrap_or_default();
    for i in 0..r.len() {
        let ((x0, y0), (x1, y1)) = (r[i], r[(i + 1) % r.len()]);
        let (x0, y0, x1, y1) = (x0 - o.0, y0 - o.1, x1 - o.0, y1 - o.1);
        let k = x0 * y1 - x1 * y0;
        (a, x, y) = (a + k, x + (x0 + x1) * k, y + (y0 + y1) * k);
    }
    if a.abs() < 1e-9 {
        return o;
    }
    let (x, y) = (o.0 + x / (3.0 * a), o.1 + y / (3.0 * a));
    if holds(r, x, y) {
        return (x, y);
    }
    let mut cuts: Vec<f64> = (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])).filter(|(a, b)| (a.1 > y) != (b.1 > y)).map(|(a, b)| (b.0 - a.0) * (y - a.1) / (b.1 - a.1) + a.0).collect();
    cuts.sort_by(f64::total_cmp);
    cuts.chunks_exact(2).max_by(|a, b| (a[1] - a[0]).total_cmp(&(b[1] - b[0]))).map_or((x, y), |c| ((c[0] + c[1]) / 2.0, y))
}
/// Potong sebuah bentuk di tepi kotaknya (Sutherland-Hodgman).
fn trim(ring: Ring, (l, t, r, b): Room) -> Ring {
    let Some(at) = room(ring.iter().copied()) else { return ring };
    if at.0 >= l && at.1 >= t && at.2 <= r && at.3 <= b {
        return ring;
    }
    if at.2 < l || at.3 < t || at.0 > r || at.1 > b {
        return Vec::new();
    }
    let mut now = ring;
    for (up, sign, edge) in [(false, 1.0, l), (false, -1.0, -r), (true, 1.0, t), (true, -1.0, -b)] {
        let deep = |p: (f64, f64)| (if up { p.1 } else { p.0 }) * sign - edge;
        let mut next = Vec::with_capacity(now.len());
        for i in 0..now.len() {
            let (a, b) = (now[(i + now.len() - 1) % now.len()], now[i]);
            let (da, db) = (deep(a), deep(b));
            if (da >= 0.0) != (db >= 0.0) {
                let k = da / (da - db);
                next.push((a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k));
            }
            if db >= 0.0 {
                next.push(b);
            }
        }
        now = next;
    }
    now
}

/// Letak bidang datar di layar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub flat: Flat,
    pub by: f64,
    pub x: f64,
    pub y: f64,
}
impl View {
    /// Muatkan sebuah kotak di tengah tempat selebar w dan setinggi h.
    pub fn fit(flat: Flat, r: Room, w: f64, h: f64, pad: f64) -> View {
        let by = ((w - pad * 2.0).max(1.0) / (r.2 - r.0).max(1e-6)).min((h - pad * 2.0).max(1.0) / (r.3 - r.1).max(1e-6));
        View { flat, by, x: w / 2.0 - (r.0 + r.2) / 2.0 * by, y: h / 2.0 - (r.1 + r.3) / 2.0 * by }
    }
    pub fn at(&self, lon: f64, lat: f64) -> (f64, f64) {
        self.on(self.flat.at(lon, lat))
    }
    pub fn on(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (x * self.by + self.x, y * self.by + self.y)
    }
}

/// Satu wilayah yang sudah di layar. Yang seluruhnya di luar tempatnya tidak ikut.
pub struct Land {
    pub i: usize,
    pub d: String,
    pub rings: Vec<Ring>,
    /// Kotak tiap pulaunya dan kotak semuanya, supaya yang jauh cepat dilewati.
    boxes: Vec<Room>,
    wide: Room,
    /// Kotak dan tengah pulau terbesarnya, sebelum dipotong di tepi.
    pub room: Room,
    pub mid: (f64, f64),
}
impl Land {
    pub fn has(&self, x: f64, y: f64) -> bool {
        self.rings.iter().zip(&self.boxes).filter(|(r, b)| x >= b.0 && x <= b.2 && y >= b.1 && y <= b.3 && holds(r, x, y)).count() % 2 == 1
    }
    /// Apakah kotaknya bersinggungan dengan r.
    pub fn near(&self, r: &Room) -> bool {
        self.wide.0 <= r.2 && self.wide.2 >= r.0 && self.wide.1 <= r.3 && self.wide.3 >= r.1
    }
}
type Key = (&'static str, Flat, [u64; 5]);
thread_local! { static DRAWN: RefCell<Vec<(Key, Rc<Vec<Land>>)>> = RefCell::default(); }
/// Wilayah-wilayah sebuah peta di tempat selebar w dan setinggi h. Diingat, karena digambar ulang setiap kali yang ditunjuk berganti.
pub fn drawn(area: &'static Area, v: &View, w: f64, h: f64) -> Rc<Vec<Land>> {
    let key: Key = (area.id, v.flat, [v.by, v.x, v.y, w, h].map(f64::to_bits));
    if let Some(l) = DRAWN.with(|d| d.borrow().iter().find(|l| l.0 == key).map(|l| l.1.clone())) {
        return l;
    }
    let all = Rc::new(area.regions.iter().enumerate().filter_map(|(i, r)| put(i, r, v, w, h)).collect::<Vec<_>>());
    DRAWN.with(|d| {
        let mut d = d.borrow_mut();
        if d.len() >= 24 {
            d.remove(0);
        }
        d.push((key, all.clone()));
    });
    all
}
fn put(i: usize, r: &Region, v: &View, w: f64, h: f64) -> Option<Land> {
    let (mut d, mut rings, mut main) = (String::new(), Vec::new(), None);
    for ring in &r.rings {
        // Titik yang jatuh di piksel yang sama tidak kelihatan bedanya.
        let mut on: Ring = Vec::with_capacity(ring.len());
        for (lon, lat) in ring {
            let p = v.at(*lon, *lat);
            if on.last().is_none_or(|q: &(f64, f64)| (p.0 - q.0).abs() + (p.1 - q.1).abs() >= 0.8) {
                on.push(p);
            }
        }
        if main.is_none() {
            main = Some((room(on.iter().copied())?, middle(&on)));
        }
        let on = trim(on, (0.0, 0.0, w, h));
        if on.len() < 3 {
            continue;
        }
        for (k, (x, y)) in on.iter().enumerate() {
            let _ = write!(d, "{}{x:.1} {y:.1}", if k == 0 { "M" } else { "L" });
        }
        d.push('Z');
        rings.push(on);
    }
    let (room, mid) = main?;
    let inside = mid.0 >= 0.0 && mid.1 >= 0.0 && mid.0 <= w && mid.1 <= h;
    let boxes: Vec<Room> = rings.iter().filter_map(|r| self::room(r.iter().copied())).collect();
    let wide = self::room(boxes.iter().flat_map(|b| [(b.0, b.1), (b.2, b.3)])).unwrap_or(room);
    (!rings.is_empty() || inside).then_some(Land { i, d, rings, boxes, wide, room, mid })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn res(cols: Value, rows: Value) -> Res {
        serde_json::from_value(json!({ "cols": cols, "rows": rows })).unwrap()
    }
    fn name(area: &str, s: &str) -> Option<&'static str> {
        let a = super::area(area);
        a.find(s).map(|i| a.regions[i].name.as_str())
    }

    #[test]
    fn every_map_is_complete() {
        assert_eq!(AREAS.map(|a| area(a.0).regions.len()), [248, 38, 51]);
        for r in AREAS.iter().flat_map(|a| &area(a.0).regions) {
            assert!(!r.name.is_empty() && !r.rings.is_empty() && r.rings.iter().flatten().all(|p| p.0.abs() <= 180.0 && p.1.abs() <= 90.0), "{}", r.code);
        }
    }

    #[test]
    fn names_are_found_however_they_are_written() {
        for t in ["DKI Jakarta", "Jakarta", "ID-JK", "id-jk", "Daerah Khusus Ibukota Jakarta"] {
            assert_eq!(name("id", t), Some("Jakarta"), "{t}");
        }
        for s in ["West Java", "Jawa Barat", "JAWA BARAT", "Provinsi Jawa Barat", "jabar", "ID-JB", "32", "west-java"] {
            assert_eq!(name("id", s), Some("West Java"), "{s}");
        }
        assert_eq!((name("id", "DKI Jakarta"), name("id", "D.I. Yogyakarta"), name("id", "Papua Selatan")), (Some("Jakarta"), Some("Yogyakarta"), Some("South Papua")));
        assert_eq!((name("world", "Amerika Serikat"), name("world", "USA"), name("world", "gb")), (Some("United States"), Some("United States"), Some("United Kingdom")));
        assert_eq!((name("world", "Côte d'Ivoire"), name("world", "T\u{fc}rkiye"), name("world", "Kosovo")), (name("world", "CI"), name("world", "TR"), None));
        assert_eq!((name("us", "CA"), name("us", "State of Texas"), name("us", "")), (Some("California"), Some("Texas"), None));
    }

    #[test]
    fn the_map_follows_the_names_in_the_result() {
        let cols = |means: &str| json!([{ "name": "a", "ty": "text", "role": "dim", "semantic": means }, { "name": "n", "ty": "int", "role": "metric" }]);
        let of = |means: &str, rows: Value| lands(&res(cols(means), rows), &Value::Null).map(|l| l.1.id);
        assert_eq!(of("", json!([["Bali", 1], ["Banten", 2], ["Lainnya", 3]])), Some("id"));
        assert_eq!(of("", json!([["Malaysia", 1], ["Singapore", 2]])), Some("world"));
        assert_eq!((of("state", json!([["Georgia", 1]])), of("country", json!([["Georgia", 1]])), of("", json!([["Georgia", 1]]))), (Some("us"), Some("world"), Some("world")));
        assert_eq!(of("", json!([["Latte", 1], ["Mocha", 2], ["Turkey", 3], ["Tea", 4]])), None);
        // Pilihan pengguna tetap dipakai walau tidak ada yang cocok.
        let r = res(cols(""), json!([["Latte", 1]]));
        assert_eq!(lands(&r, &json!({ "x": "a", "area": "id" })).map(|l| (l.0, l.1.id)), Some((0, "id")));
        assert!(matches!(plan(&r, &Value::Null), Err(e) if e.starts_with("Needs latitude")));
        let two = res(json!([{ "name": "a", "ty": "text", "role": "dim" }, { "name": "b", "ty": "text", "role": "dim" }, { "name": "n", "ty": "int", "role": "metric" }]), json!([["Bali", "x", 1]]));
        assert!(matches!(plan(&two, &Value::Null), Err(e) if e.ends_with("exactly one group.")));
    }

    #[test]
    fn coordinates_win_over_names_unless_regions_are_chosen() {
        let r = res(json!([{ "name": "province", "ty": "text" }, { "name": "branch_lat", "ty": "float" }, { "name": "Lng", "ty": "float" }, { "name": "sales", "ty": "int" }]), json!([["Bali", -8.6, 115.2, 4]]));
        assert!(matches!(plan(&r, &Value::Null), Ok(Plan::Spots(1, 2))));
        assert!(matches!(plan(&r, &json!({ "map": "regions" })), Ok(Plan::Lands(0, a)) if a.id == "id"));
        // "flat" dan "belong" bukan lintang dan bujur.
        assert!(spots(&res(json!([{ "name": "flat", "ty": "float" }, { "name": "belong", "ty": "float" }]), json!([])), &Value::Null).is_none());
    }

    #[test]
    fn projections_keep_north_up_and_everything_in_view() {
        for f in [Flat::Globe, Flat::Near] {
            assert!(f.at(0.0, 0.0).0.abs() < 1e-9 && f.at(0.0, 0.0).1.abs() < 1e-9);
            assert!(f.at(10.0, 50.0).1 < f.at(10.0, 10.0).1 && f.at(20.0, 5.0).0 > f.at(10.0, 5.0).0);
        }
        // Alaska dan Hawaii tidak menimpa negara bagian lain.
        let us = area("us");
        let at = |code: &str| room(us.regions.iter().filter(|r| r.code == code).flat_map(|r| &r.rings).flatten().map(|p| Flat::States.at(p.0, p.1))).unwrap();
        let (ak, hi, ca, tx) = (at("US-AK"), at("US-HI"), at("US-CA"), at("US-TX"));
        assert!(ak.2 < hi.0 && hi.2 < tx.2 && ak.1 > ca.3 && ak.3 - ak.1 < 12.0, "{ak:?} {hi:?} {ca:?} {tx:?}");
        let all = room(us.regions.iter().flat_map(|r| &r.rings).flatten().map(|p| Flat::States.at(p.0, p.1))).unwrap();
        let v = View::fit(Flat::States, all, 400.0, 200.0, 4.0);
        assert!(drawn(us, &v, 400.0, 200.0).iter().all(|l| l.room.0 >= 3.9 && l.room.2 <= 396.1 && l.room.1 >= 3.9 && l.room.3 <= 196.1));
        assert_eq!(drawn(us, &v, 400.0, 200.0).len(), 51);
    }

    #[test]
    fn shapes_are_cut_at_the_edge() {
        let cut = trim(vec![(-5.0, 2.0), (5.0, 2.0), (5.0, 8.0), (-5.0, 8.0)], (0.0, 0.0, 10.0, 10.0));
        assert_eq!((room(cut.iter().copied()), span(&cut)), (Some((0.0, 2.0, 5.0, 8.0)), 30.0));
        assert!(trim(vec![(-5.0, 2.0), (-1.0, 2.0), (-1.0, 8.0)], (0.0, 0.0, 10.0, 10.0)).is_empty());
        // Huruf C: titik beratnya di luar bentuknya sendiri.
        let c = [(0.0, 0.0), (10.0, 0.0), (10.0, 1.0), (1.0, 1.0), (1.0, 9.0), (10.0, 9.0), (10.0, 10.0), (0.0, 10.0)];
        let m = middle(&c);
        assert!(holds(&c, m.0, m.1));
    }
}
