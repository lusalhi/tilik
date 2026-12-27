//! Data contoh fiktif "Kedai Kopi Nusa". Setiap hari dibuat dari benih yang tetap,
//! jadi hari baru tinggal ditambahkan dan data contoh selalu terasa segar.
use crate::types::Res;
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use rusqlite::{Connection, params};
use std::path::Path;

const DAYS: i64 = 730;

struct Rng(u64);
impl Rng {
    fn new(seed: i64) -> Rng {
        Rng((seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.f() * n as f64) as usize
    }
    fn pick<T: Copy>(&mut self, list: &[T]) -> T {
        list[self.below(list.len())]
    }
    fn weighted(&mut self, w: &[f64]) -> usize {
        let mut x = self.f() * w.iter().sum::<f64>();
        for (i, k) in w.iter().enumerate() {
            x -= k;
            if x < 0.0 {
                return i;
            }
        }
        w.len() - 1
    }
}

struct Branch {
    name: &'static str,
    city: &'static str,
    prov: &'static str,
    kind: &'static str,
    lat: f64,
    lon: f64,
    seats: i64,
    pull: f64,
    /// Hari buka, dihitung sejak hari pertama data.
    open: i64,
}

const BRANCHES: [Branch; 8] = [
    Branch { name: "Nusa Kemang", city: "Jakarta", prov: "Jakarta", kind: "Coffee shop", lat: -6.2607, lon: 106.8136, seats: 64, pull: 1.5, open: -400 },
    Branch { name: "Nusa Sudirman", city: "Jakarta", prov: "Jakarta", kind: "Kiosk", lat: -6.2146, lon: 106.8186, seats: 12, pull: 1.35, open: -250 },
    Branch { name: "Nusa Dago", city: "Bandung", prov: "West Java", kind: "Coffee shop", lat: -6.8841, lon: 107.6136, seats: 72, pull: 1.2, open: -180 },
    Branch { name: "Nusa Prawirotaman", city: "Yogyakarta", prov: "Yogyakarta", kind: "Coffee shop", lat: -7.8197, lon: 110.3714, seats: 48, pull: 0.9, open: -60 },
    Branch { name: "Nusa Darmo", city: "Surabaya", prov: "East Java", kind: "Coffee shop", lat: -7.2865, lon: 112.7391, seats: 56, pull: 1.05, open: 45 },
    Branch { name: "Nusa Canggu", city: "Badung", prov: "Bali", kind: "Coffee shop", lat: -8.6478, lon: 115.1385, seats: 40, pull: 1.1, open: 160 },
    Branch { name: "Nusa Polonia", city: "Medan", prov: "North Sumatra", kind: "Kiosk", lat: 3.5659, lon: 98.6728, seats: 16, pull: 0.75, open: 290 },
    Branch { name: "Nusa Panakkukang", city: "Makassar", prov: "South Sulawesi", kind: "Kiosk", lat: -5.1567, lon: 119.4462, seats: 18, pull: 0.7, open: 430 },
];

/// (nama, kategori, harga, modal, daya tarik)
const MENU: [(&str, &str, i64, i64, f64); 24] = [
    ("Nusa Milk Coffee", "Coffee", 24000, 8200, 10.0),
    ("Iced Palm Sugar Coffee", "Coffee", 26000, 9100, 9.0),
    ("Americano", "Coffee", 22000, 5200, 5.5),
    ("Cappuccino", "Coffee", 30000, 9800, 4.5),
    ("Caffe Latte", "Coffee", 31000, 10200, 5.0),
    ("Gayo Black Coffee", "Coffee", 18000, 4800, 2.4),
    ("V60 Toraja", "Coffee", 34000, 11500, 1.8),
    ("Pandan Coffee", "Coffee", 28000, 9400, 3.2),
    ("Hot Chocolate", "Non-coffee", 28000, 9900, 2.4),
    ("Matcha Latte", "Non-coffee", 32000, 12100, 3.6),
    ("Date Milk", "Non-coffee", 27000, 10400, 1.3),
    ("Taro Latte", "Non-coffee", 29000, 10600, 1.6),
    ("Jasmine Tea", "Tea", 16000, 3100, 2.2),
    ("Iced Lemon Tea", "Tea", 19000, 4200, 3.0),
    ("Pulled Milk Tea", "Tea", 21000, 6000, 2.1),
    ("Ginger Tea", "Tea", 20000, 5400, 1.2),
    ("Kaya Toast", "Food", 25000, 9300, 2.6),
    ("Torch Ginger Fried Rice", "Food", 42000, 17800, 1.7),
    ("Javanese Noodle Soup", "Food", 38000, 15600, 1.2),
    ("Fried Cassava", "Food", 22000, 7000, 2.0),
    ("Banana Bread", "Pastry", 23000, 8400, 2.3),
    ("Klepon Cake", "Pastry", 35000, 13900, 1.5),
    ("Coconut Custard Cake", "Pastry", 15000, 4900, 1.4),
    ("Butter Croissant", "Pastry", 27000, 10800, 2.5),
];

const FIRST: [&str; 32] = [
    "Adi", "Ayu", "Bagas", "Bunga", "Cahya", "Citra", "Dewi", "Dimas", "Eka", "Fajar", "Fitri", "Galih", "Gita", "Hana", "Indra", "Intan", "Joko", "Kartika", "Laras", "Lukman",
    "Maya", "Nadia", "Nanda", "Putri", "Raka", "Ratna", "Rizky", "Sari", "Surya", "Tiara", "Wulan", "Yoga",
];
const LAST: [&str; 24] = [
    "Anggraini", "Firmansyah", "Gunawan", "Hakim", "Halim", "Hidayat", "Kurniawan", "Kusuma", "Lestari", "Maharani", "Nugroho", "Permana", "Pratama", "Purnama", "Rahayu", "Ramadhan",
    "Saputra", "Setiawan", "Siregar", "Sitompul", "Suryani", "Utami", "Wibowo", "Wijaya",
];
const SOURCES: [&str; 5] = ["Instagram", "Friend", "Walk-in", "Google", "TikTok"];
const CHANNELS: [&str; 3] = ["Dine in", "Takeaway", "Delivery"];
const PAY: [&str; 4] = ["QRIS", "Cash", "Debit card", "E-wallet"];
/// Ramai di jam berangkat kerja dan sore.
const HOURS: [f64; 24] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.6, 3.2, 5.4, 4.6, 3.5, 3.0, 3.8, 3.4, 3.1, 4.2, 5.0, 4.4, 3.6, 3.3, 2.6, 1.5, 0.0, 0.0];

const DDL: &str = "
CREATE TABLE info(key TEXT PRIMARY KEY, value TEXT) WITHOUT ROWID;
CREATE TABLE branches(id INTEGER PRIMARY KEY, name TEXT NOT NULL, city TEXT NOT NULL, province TEXT NOT NULL, type TEXT NOT NULL, opened_on DATE NOT NULL, seats INTEGER NOT NULL, latitude REAL, longitude REAL);
CREATE TABLE menu(id INTEGER PRIMARY KEY, name TEXT NOT NULL, category TEXT NOT NULL, price INTEGER NOT NULL, cost INTEGER NOT NULL, active BOOLEAN NOT NULL);
CREATE TABLE members(id INTEGER PRIMARY KEY, name TEXT NOT NULL, email TEXT NOT NULL, city TEXT NOT NULL, birth_date DATE, source TEXT NOT NULL, joined_at DATETIME NOT NULL);
CREATE TABLE orders(id INTEGER PRIMARY KEY, ordered_at DATETIME NOT NULL, branch_id INTEGER NOT NULL REFERENCES branches(id), member_id INTEGER REFERENCES members(id), channel TEXT NOT NULL, payment TEXT NOT NULL, subtotal INTEGER NOT NULL, discount INTEGER NOT NULL, total INTEGER NOT NULL, rating INTEGER);
CREATE TABLE order_items(id INTEGER PRIMARY KEY, order_id INTEGER NOT NULL REFERENCES orders(id), menu_id INTEGER NOT NULL REFERENCES menu(id), quantity INTEGER NOT NULL, price INTEGER NOT NULL, subtotal INTEGER NOT NULL);
CREATE INDEX orders_time ON orders(ordered_at);
CREATE INDEX items_order ON order_items(order_id);
";

/// Siapkan data contoh sampai kemarin. Mengembalikan jumlah hari yang ditambahkan.
pub fn ensure(path: &Path, today: NaiveDate) -> Res<i64> {
    let mut c = Connection::open(path)?;
    let fresh: bool = c.query_row("SELECT COUNT(*) = 0 FROM sqlite_master", [], |r| r.get(0))?;
    let t = c.transaction()?;
    let start = if fresh {
        t.execute_batch(DDL)?;
        let start = today - Duration::days(DAYS);
        for (i, b) in BRANCHES.iter().enumerate() {
            t.execute(
                "INSERT INTO branches VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![i as i64 + 1, b.name, b.city, b.prov, b.kind, (start + Duration::days(b.open)).to_string(), b.seats, b.lat, b.lon],
            )?;
        }
        for (i, m) in MENU.iter().enumerate() {
            t.execute("INSERT INTO menu VALUES(?1, ?2, ?3, ?4, ?5, ?6)", params![i as i64 + 1, m.0, m.1, m.2, m.3, m.0 != "Date Milk"])?;
        }
        t.execute("INSERT INTO info VALUES('first_day', ?1), ('last_day', ?2)", params![start.to_string(), (start - Duration::days(1)).to_string()])?;
        start
    } else {
        t.query_row("SELECT value FROM info WHERE key = 'first_day'", [], |r| r.get::<_, String>(0))?.parse().unwrap_or(today)
    };
    let last: NaiveDate = t.query_row("SELECT value FROM info WHERE key = 'last_day'", [], |r| r.get::<_, String>(0))?.parse().unwrap_or(today);
    let mut day = last + Duration::days(1);
    let mut added = 0;
    {
        let mut member = t.prepare("INSERT INTO members VALUES(NULL, ?1, ?2, ?3, ?4, ?5, ?6)")?;
        let mut sale = t.prepare("INSERT INTO orders VALUES(NULL, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)")?;
        let mut item = t.prepare("INSERT INTO order_items VALUES(NULL, ?1, ?2, ?3, ?4, ?5)")?;
        let mut members: i64 = t.query_row("SELECT COUNT(*) FROM members", [], |r| r.get(0))?;
        while day < today {
            let n = (day - start).num_days();
            let mut r = Rng::new(day.num_days_from_ce() as i64);
            let open: Vec<usize> = (0..BRANCHES.len()).filter(|i| BRANCHES[*i].open <= n).collect();

            for _ in 0..1 + r.below(5) {
                let (a, b) = (r.pick(&FIRST), r.pick(&LAST));
                members += 1;
                let home = BRANCHES[r.pick(&open)].city;
                let born = NaiveDate::from_ymd_opt(1965 + r.below(42) as i32, 1 + r.below(12) as u32, 1 + r.below(28) as u32);
                let src = SOURCES[r.weighted(&[3.0, 2.2, 2.6, 1.0, 0.6 + n as f64 / 300.0])];
                let at = format!("{day} {:02}:{:02}:{:02}", 7 + r.below(14), r.below(60), r.below(60));
                let mail = format!("{}.{}{}@example.com", a.to_lowercase(), b.to_lowercase(), members);
                member.execute(params![format!("{a} {b}"), mail, home, born.filter(|_| r.f() < 0.86).map(|d| d.to_string()), src, at])?;
            }

            let week = match day.weekday() {
                Weekday::Sat => 1.42,
                Weekday::Sun => 1.3,
                Weekday::Fri => 1.12,
                Weekday::Mon => 0.86,
                _ => 0.95,
            };
            let payday = if day.day() >= 25 || day.day() <= 3 { 1.14 } else { 1.0 };
            let season = 1.0 + 0.09 * ((day.ordinal() as f64 / 365.0) * std::f64::consts::TAU).sin();
            for i in &open {
                let b = &BRANCHES[*i];
                let ramp = (0.45 + (n - b.open) as f64 / 160.0).min(1.0);
                let mean = 5.4 * b.pull * ramp * week * payday * season * (1.0 + n as f64 / 2100.0);
                let count = (mean * (0.72 + r.f() * 0.56)).round() as usize;
                for _ in 0..count {
                    let hour = r.weighted(&HOURS);
                    let at = format!("{day} {hour:02}:{:02}:{:02}", r.below(60), r.below(60));
                    let online = 0.7 + n as f64 / 900.0;
                    let channel = r.weighted(&if b.kind == "Coffee shop" { [3.0, 1.6, online] } else { [0.9, 3.0, online * 1.3] });
                    let pay = if channel == 2 { 3 } else { r.weighted(&[2.0 + n as f64 / 400.0, 1.9 - n as f64 / 900.0, 0.9, 0.8]) };
                    let who = (r.f() < 0.44).then(|| 1 + (r.f().sqrt() * members as f64) as i64).map(|m| m.min(members));
                    let mut lines: Vec<(usize, i64)> = vec![];
                    for _ in 0..1 + r.weighted(&[4.2, 3.4, 1.5, 0.6]) {
                        let w: Vec<f64> = MENU.iter().map(|m| if m.1 == "Food" && !(11..=20).contains(&hour) { m.4 * 0.4 } else { m.4 }).collect();
                        let k = r.weighted(&w);
                        let q = 1 + r.weighted(&[7.0, 1.8, 0.5]) as i64;
                        match lines.iter_mut().find(|l| l.0 == k) {
                            Some(l) => l.1 += q,
                            None => lines.push((k, q)),
                        }
                    }
                    let sub: i64 = lines.iter().map(|(k, q)| MENU[*k].2 * q).sum();
                    let off = if who.is_some() && r.f() < 0.35 { sub / 10 / 500 * 500 } else { 0 };
                    let mood = if channel == 2 { [0.5, 0.7, 1.4, 3.4, 4.0] } else { [0.15, 0.3, 1.0, 3.6, 5.6] };
                    let rate = (r.f() < 0.38).then(|| r.weighted(&mood) as i64 + 1);
                    sale.execute(params![at, *i as i64 + 1, who, CHANNELS[channel], PAY[pay], sub, off, sub - off, rate])?;
                    let id = t.last_insert_rowid();
                    for (k, q) in lines {
                        item.execute(params![id, k as i64 + 1, q, MENU[k].2, MENU[k].2 * q])?;
                    }
                }
            }
            day += Duration::days(1);
            added += 1;
        }
    }
    if added > 0 {
        t.execute("UPDATE info SET value = ?1 WHERE key = 'last_day'", [(today - Duration::days(1)).to_string()])?;
    }
    t.commit()?;
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_grows_day_by_day_and_adds_up() {
        let dir = std::env::temp_dir().join(format!("tilik-sample-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.db"), dir.join("b.db"));
        let day = NaiveDate::from_ymd_opt(2024, 6, 1).unwrap();
        assert_eq!(ensure(&a, day).unwrap(), DAYS);
        assert_eq!(ensure(&a, day).unwrap(), 0);
        assert_eq!(ensure(&a, day + Duration::days(3)).unwrap(), 3);
        ensure(&b, day).unwrap();
        let q = |p: &Path, s: &str| -> i64 { Connection::open(p).unwrap().query_row(s, [], |r| r.get(0)).unwrap() };
        // Dua komputer berbeda mendapat hari yang sama persis.
        let same = "SELECT SUM(total) FROM orders WHERE ordered_at < '2024-06-01'";
        assert_eq!(q(&a, same), q(&b, same));
        assert_eq!(q(&a, "SELECT COUNT(*) FROM orders o WHERE subtotal <> (SELECT SUM(subtotal) FROM order_items i WHERE i.order_id = o.id)"), 0);
        assert_eq!(q(&a, "SELECT COUNT(*) FROM orders WHERE total <> subtotal - discount"), 0);
        assert_eq!(q(&a, "SELECT COUNT(*) FROM orders o JOIN members m ON m.id = o.member_id WHERE date(m.joined_at) > date(o.ordered_at)"), 0);
        let n = q(&a, "SELECT COUNT(*) FROM orders");
        assert!((20_000..40_000).contains(&n), "{n} orders");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
