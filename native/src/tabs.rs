//! Tab di dashboard. Disimpan sebagai judul bertanda di antara kotaknya. Pasangannya di web: split di layout.js.
use crate::data::{Board, Tile};
use serde_json::json;

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: String,
    pub text: String,
}
fn mark(t: &Tile) -> Option<&str> {
    t.opts["tab"].as_str().filter(|_| t.kind == "heading")
}
fn hit(a: &Tile, b: &Tile) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}
/// Rapikan susunan: tidak ada yang bertumpuk dan tidak ada celah di atas.
fn settle(tiles: &mut [Tile], mine: &[usize]) {
    let mut order = mine.to_vec();
    order.sort_by_key(|&i| (tiles[i].y, tiles[i].x));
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
            settle(&mut b.tiles, &mine);
        }
    }
    tabs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marked_headings_become_tabs() {
        let head = |id: &str, text: &str, y| Tile { kind: "heading".into(), y, w: 24, h: 1, opts: json!({ "text": text, "tab": id }), ..Tile::default() };
        let card = |id, x, y| Tile { id, kind: "card".into(), x, y, w: 12, h: 4, ..Tile::default() };
        let mut b = Board { tiles: vec![head("t1", "Sales", 0), card(1, 0, 1), card(2, 12, 1), head("t2", "", 5), card(3, 0, 6), card(4, 0, 8)], ..Board::default() };
        assert_eq!(split(&mut b).iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["Sales", "Tab 2"]);
        assert_eq!(b.tiles.iter().map(|t| (t.id, t.tab.as_deref().unwrap(), t.y)).collect::<Vec<_>>(), [(1, "t1", 0), (2, "t1", 0), (3, "t2", 0), (4, "t2", 4)]);
        let mut one = Board { tiles: vec![head("t1", "Sales", 0)], ..Board::default() };
        assert!(split(&mut one).is_empty() && one.tiles[0].opts == json!({ "text": "Sales" }));
    }
}
