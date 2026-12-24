//! Tab di dashboard. Disimpan sebagai judul bertanda di antara kotaknya. Pasangannya di web: split di layout.js.
use crate::data::{Board, Tile};
use crate::grid::{COLS, foot, hit, settle};
use serde_json::json;

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: String,
    pub text: String,
}
fn mark(t: &Tile) -> Option<&str> {
    t.opts["tab"].as_str().filter(|_| t.kind == "heading")
}
/// Pisahkan kotak menjadi tab dan isinya. Letak tiap kotak dihitung dari atas tabnya.
pub fn split(b: &mut Board) -> Vec<Tab> {
    let mut heads: Vec<Tile> = b.tiles.iter().filter(|t| mark(t).is_some()).cloned().collect();
    heads.sort_by_key(|t| t.y);
    if heads.len() < 2 {
        // Tab yang tinggal satu jadi judul biasa.
        b.tiles.iter_mut().filter(|t| mark(t).is_some()).for_each(|t| t.opts = json!({ "text": t.opts["text"] }));
        return Vec::new();
    }
    let mut tabs: Vec<Tab> = Vec::new();
    for h in &heads {
        let mut id = mark(h).unwrap_or_default().to_string();
        while tabs.iter().any(|t| t.id == id) {
            id.push('+');
        }
        let text = h.opts["text"].as_str().filter(|s| !s.is_empty()).map_or(format!("Tab {}", tabs.len() + 1), str::to_string);
        tabs.push(Tab { id, text });
    }
    b.tiles.retain(|t| mark(t).is_none());
    for t in &mut b.tiles {
        // Kotak yang berada di atas tab pertama ikut tab pertama.
        let i = heads.iter().filter(|h| h.y <= t.y).count().saturating_sub(1);
        t.tab = Some(tabs[i].id.clone());
        if t.y >= heads[i].y {
            t.y = (t.y - heads[i].y - heads[i].h).max(0);
        }
    }
    // Tilik lama bisa menaruh kotak di samping judulnya, jadi yang bertumpuk dirapikan lagi.
    for x in &tabs {
        let mine: Vec<usize> = (0..b.tiles.len()).filter(|&i| b.tiles[i].tab.as_ref() == Some(&x.id)).collect();
        if mine.iter().enumerate().any(|(k, &i)| mine[k + 1..].iter().any(|&j| hit(&b.tiles[i], &b.tiles[j]))) {
            let mut part: Vec<Tile> = mine.iter().map(|&i| b.tiles[i].clone()).collect();
            settle(&mut part, None);
            mine.into_iter().zip(part).for_each(|(i, t)| b.tiles[i] = t);
        }
    }
    tabs
}
/// Kebalikan dari `split`: satu deret kotak yang siap disimpan.
pub fn join(b: &Board) -> Vec<Tile> {
    if b.tabs.is_empty() {
        return b.tiles.clone();
    }
    let (mut y, mut out) = (0, Vec::new());
    for x in &b.tabs {
        let mine: Vec<Tile> = b.tiles.iter().filter(|t| t.tab.as_ref() == Some(&x.id)).cloned().collect();
        let top = y + 1;
        out.push(Tile { kind: "heading".into(), y, w: COLS, h: 1, opts: json!({ "text": x.text, "tab": x.id }), ..Tile::default() });
        y = top + foot(&mine);
        out.extend(mine.into_iter().map(|t| Tile { y: t.y + top, tab: None, ..t }));
    }
    out
}
/// Tanda pengenal untuk tab baru, yang belum dipakai tab lain.
pub fn next(tabs: &[Tab]) -> String {
    let n = tabs.iter().filter_map(|x| x.id.strip_prefix('t')?.parse::<u32>().ok().filter(|n| *n < 1_000_000_000)).max().unwrap_or(0);
    format!("t{}", n + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marked_headings_become_tabs() {
        let head = |id: &str, text: &str, y| Tile { kind: "heading".into(), y, w: 24, h: 1, opts: json!({ "text": text, "tab": id }), ..Tile::default() };
        let card = |id, x, y| Tile { id, kind: "card".into(), x, y, w: 12, h: 4, ..Tile::default() };
        let mut b = Board { tiles: vec![head("t1", "Sales", 0), card(1, 0, 1), card(2, 12, 1), head("t2", "", 5), card(3, 0, 6), card(4, 0, 8)], ..Board::default() };
        b.tabs = split(&mut b);
        assert_eq!(b.tabs.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["Sales", "Tab 2"]);
        assert_eq!(b.tiles.iter().map(|t| (t.id, t.tab.as_deref().unwrap(), t.y)).collect::<Vec<_>>(), [(1, "t1", 0), (2, "t1", 0), (3, "t2", 0), (4, "t2", 4)]);
        // Disimpan lagi, letaknya sama seperti semula. Hanya kartu 4 yang turun, karena tadinya bertumpuk dengan kartu 3.
        assert_eq!(join(&b).iter().map(|t| (t.id, t.y)).collect::<Vec<_>>(), [(0, 0), (1, 1), (2, 1), (0, 5), (3, 6), (4, 10)]);
        assert_eq!((next(&b.tabs), next(&[])), ("t3".into(), "t1".into()));
        let mut one = Board { tiles: vec![head("t1", "Sales", 0)], ..Board::default() };
        assert!(split(&mut one).is_empty() && one.tiles[0].opts == json!({ "text": "Sales" }));
    }
}
