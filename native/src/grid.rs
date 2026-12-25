//! Letak kotak dashboard: 24 kolom, dan bagaimana kotak lain menyingkir saat satu kotak digeser. Pasangannya di web: layout.js.
use crate::data::Tile;
use crate::model::is_kpi;
use std::cmp::Reverse;

pub const COLS: i32 = 24;
pub const ROW: f64 = 44.0;
pub const GAP: f64 = 12.0;
/// Di bawah lebar ini kotaknya disusun ulang jadi dua kolom, dan tidak bisa digeser.
pub const NARROW: f64 = 720.0;

/// Kiri, atas, lebar, dan tinggi di layar.
pub type Spot = (f64, f64, f64, f64);

pub fn hit(a: &Tile, b: &Tile) -> bool {
    cross(a, b) && a.y < b.y + b.h && b.y < a.y + a.h
}
fn cross(a: &Tile, b: &Tile) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w
}
/// Ukuran terkecil sebuah kotak.
pub fn least(t: &Tile) -> (i32, i32) {
    match t.kind.as_str() {
        "heading" => (4, 1),
        "text" => (3, 2),
        _ if t.card.as_ref().is_some_and(|c| is_kpi(c.viz["type"].as_str().unwrap_or_default())) => (4, 3),
        _ => (5, 4),
    }
}
/// Letak tiap kotak di halaman selebar w, dan tinggi semuanya.
pub fn place(tiles: &[Tile], w: f64) -> (Vec<Spot>, f64) {
    let foot = |spots: &[Spot]| spots.iter().map(|s| s.1 + s.3).fold(0.0, f64::max);
    if w >= NARROW {
        let cw = (w + GAP) / COLS as f64;
        let at = |n: i32| (n as f64 * cw).round();
        // Dihitung dari kedua tepi yang sudah dibulatkan, supaya kartu paling kanan pas di tepi dan jaraknya selalu sama.
        let spots: Vec<Spot> = tiles.iter().map(|t| (at(t.x), t.y as f64 * ROW, at(t.x + t.w) - at(t.x) - GAP, t.h as f64 * ROW - GAP)).collect();
        let tall = foot(&spots);
        return (spots, tall);
    }
    // Jendela sempit: dua kolom untuk kartu kecil, yang lain selebar halaman.
    let mut order: Vec<usize> = (0..tiles.len()).collect();
    order.sort_by_key(|i| (tiles[*i].y, tiles[*i].x));
    let half = ((w - GAP) / 2.0).floor();
    let mut spots = vec![(0.0, 0.0, 0.0, 0.0); tiles.len()];
    let (mut y, mut left): (f64, Option<f64>) = (0.0, None);
    for i in order {
        let t = &tiles[i];
        let h = t.h.max(least(t).1) as f64 * ROW - GAP;
        if t.kind != "card" || t.w > 8 {
            y += left.take().map_or(0.0, |h| h + GAP);
            spots[i] = (0.0, y, w, h);
            y += h + GAP;
        } else if let Some(other) = left.take() {
            spots[i] = (w - half, y, half, h);
            y += other.max(h) + GAP;
        } else {
            spots[i] = (0.0, y, half, h);
            left = Some(h);
        }
    }
    let tall = foot(&spots);
    (spots, tall)
}

/// Rapikan susunan: tidak ada yang bertumpuk dan tidak ada celah di atas. hold: kotak yang diutamakan letaknya.
pub fn settle(tiles: &mut [Tile], hold: Option<u32>) {
    let me = hold.and_then(|k| tiles.iter().position(|t| t.k == k));
    let mut order: Vec<usize> = (0..tiles.len()).filter(|i| Some(*i) != me).collect();
    order.sort_by_key(|&i| (tiles[i].y, tiles[i].x));
    if let Some(m) = me {
        let at = order.iter().position(|&o| cross(&tiles[o], &tiles[m]) && tiles[m].y * 2 < tiles[o].y * 2 + tiles[o].h);
        order.insert(at.unwrap_or(order.len()), m);
    }
    for k in 0..order.len() {
        let mut t = tiles[order[k]].clone();
        let free = |t: &Tile| !order[..k].iter().any(|&o| hit(&tiles[o], t));
        while !free(&t) {
            t.y += 1;
        }
        while t.y > 0 && free(&Tile { y: t.y - 1, ..t.clone() }) {
            t.y -= 1;
        }
        tiles[order[k]] = t;
    }
}

/// Geser atau ubah ukuran satu kotak, sejauh yang masih muat di halaman.
fn moved(t: &Tile, size: bool, x: i32, y: i32) -> Tile {
    if size {
        let (w, h) = least(t);
        Tile { w: (t.w + x).min(COLS - t.x).max(w), h: (t.h + y).clamp(h, 40), ..t.clone() }
    } else {
        Tile { x: (t.x + x).min(COLS - t.w).max(0), y: (t.y + y).max(0), ..t.clone() }
    }
}
/// Susunan setelah kotak k digeser atau diubah ukurannya sejauh x kolom dan y baris.
pub fn drag(tiles: &[Tile], k: u32, size: bool, x: i32, y: i32) -> Vec<Tile> {
    let mut all: Vec<Tile> = tiles.iter().map(|t| if t.k == k { moved(t, size, x, y) } else { t.clone() }).collect();
    settle(&mut all, Some(k));
    all
}
/// Sama seperti drag, untuk satu ketukan tombol panah. Ke atas dan ke bawah berarti bertukar dengan kotak di dekatnya.
pub fn nudge(tiles: &[Tile], k: u32, size: bool, x: i32, y: i32) -> Vec<Tile> {
    let Some(t) = tiles.iter().find(|t| t.k == k) else { return tiles.to_vec() };
    let near = tiles.iter().filter(|o| o.k != k && cross(o, t));
    let to = match y {
        _ if size || y == 0 => None,
        1.. => near.filter(|o| o.y >= t.y + t.h).min_by_key(|o| o.y).map(|o| o.y + (o.h + 1) / 2),
        _ => near.filter(|o| o.y + o.h <= t.y).min_by_key(|o| Reverse(o.y)).map(|o| o.y),
    };
    drag(tiles, k, size, x, to.map_or(y, |to| to - t.y))
}
/// Tempat kosong pertama untuk kotak baru.
pub fn room(tiles: &[Tile], w: i32, h: i32) -> (i32, i32) {
    let low = foot(tiles);
    for y in (low - h).max(0)..=low {
        for x in 0..=COLS - w {
            if !tiles.iter().any(|t| hit(t, &Tile { x, y, w, h, ..Tile::default() })) {
                return (x, y);
            }
        }
    }
    (0, low)
}
pub fn foot(tiles: &[Tile]) -> i32 {
    tiles.iter().map(|t| t.y + t.h).max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(k: u32, x: i32, y: i32, w: i32, h: i32) -> Tile {
        Tile { k, kind: "card".into(), x, y, w, h, ..Tile::default() }
    }
    fn at(l: &[Tile]) -> Vec<(u32, i32, i32)> {
        l.iter().map(|t| (t.k, t.x, t.y)).collect()
    }

    #[test]
    fn tiles_fill_the_page_and_stack_when_it_is_narrow() {
        let tiles = [t(1, 0, 0, 6, 4), t(2, 6, 0, 18, 4), t(3, 0, 4, 24, 5)];
        let (wide, tall) = place(&tiles, 1232.0);
        assert_eq!(wide[0], (0.0, 0.0, 299.0, 164.0));
        assert_eq!(wide[1].0 + wide[1].2, 1232.0);
        assert_eq!(tall, 9.0 * ROW - GAP);
        let (slim, tall) = place(&[t(1, 0, 0, 6, 4), t(2, 6, 0, 6, 5), t(3, 0, 5, 24, 5)], 600.0);
        assert_eq!((slim[0].2, slim[1].0, slim[2].1), (294.0, 306.0, 220.0));
        assert_eq!(tall, 220.0 + 208.0);
    }

    #[test]
    fn a_dragged_tile_pushes_the_others_away() {
        let all = [t(1, 0, 0, 12, 4), t(2, 12, 0, 12, 4), t(3, 0, 4, 24, 5)];
        // Setengah tinggi kotak di bawahnya harus terlewati dulu sebelum keduanya bertukar.
        assert_eq!(at(&drag(&all, 1, false, 0, 6)), at(&all));
        assert_eq!(at(&drag(&all, 1, false, 0, 7)), [(1, 0, 9), (2, 12, 0), (3, 0, 4)]);
        // Yang digeser ke samping tidak keluar dari halaman.
        assert_eq!(at(&drag(&all, 2, false, 9, 0))[1], (2, 12, 0));
        let wide = drag(&all, 1, true, 3, 0);
        assert_eq!((wide[0].w, at(&wide)), (15, vec![(1, 0, 0), (2, 12, 4), (3, 0, 8)]));
        assert_eq!(drag(&all, 1, true, -20, -20)[0].w, 5);
    }

    #[test]
    fn arrow_keys_swap_with_the_next_tile() {
        let all = [t(1, 0, 0, 24, 4), t(2, 0, 4, 24, 5)];
        assert_eq!(at(&nudge(&all, 1, false, 0, 1)), [(1, 0, 5), (2, 0, 0)]);
        assert_eq!(at(&nudge(&all, 2, false, 0, -1)), [(1, 0, 5), (2, 0, 0)]);
        assert_eq!(nudge(&all, 2, true, 0, 1)[1].h, 6);
    }

    #[test]
    fn new_tiles_take_the_first_free_place() {
        assert_eq!(room(&[], 6, 4), (0, 0));
        assert_eq!(room(&[t(1, 0, 0, 6, 4), t(2, 6, 0, 6, 4)], 6, 4), (12, 0));
        assert_eq!(room(&[t(1, 0, 0, 24, 4)], 12, 8), (0, 4));
    }
}
