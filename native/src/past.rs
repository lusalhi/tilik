//! Mencari apa yang berubah di antara dua isi presentasi, dan mengurungkan perubahan milik halaman ini sendiri.
//! Mengerjakan suntingannya ada di ops.rs, yang juga dipakai mesinnya.
use crate::ops::{APART, Doc, EVERY, MAPS, Op, id_of};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

fn list<'a>(d: &'a Doc, on: &str) -> &'a [Value] {
    let of = |k: &str| d.get(k).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    match on {
        "" => of("slides"),
        EVERY => of("every"),
        _ => of("slides").iter().find(|s| id_of(s) == on).and_then(|s| s["els"].as_array()).map_or(&[], Vec::as_slice),
    }
}
fn fields(a: &Doc, b: &Doc, skip: &[&str]) -> Doc {
    let mut out: Doc = b.iter().filter(|(k, v)| !skip.contains(&k.as_str()) && a.get(*k).unwrap_or(&Value::Null) != *v).map(|(k, v)| (k.clone(), v.clone())).collect();
    out.extend(a.iter().filter(|(k, v)| !skip.contains(&k.as_str()) && !v.is_null() && !b.contains_key(*k)).map(|(k, _)| (k.clone(), Value::Null)));
    out
}
fn lists(on: &str, a: &[Value], b: &[Value], out: &mut Vec<Op>) {
    let ids = |l: &[Value]| l.iter().map(|x| id_of(x).to_string()).collect::<Vec<_>>();
    let to = ids(b);
    let (old, new): (HashSet<&str>, HashSet<&str>) = (a.iter().map(id_of).collect(), b.iter().map(id_of).collect());
    let gone = a.iter().map(id_of).filter(|x| !new.contains(x));
    let drops: Vec<Op> = gone.map(|id| Op::Drop { on: on.into(), id: id.into() }).collect();
    let mut now: Vec<String> = ids(a).into_iter().filter(|x| new.contains(x.as_str())).collect();
    let before = |i: usize| i.checked_sub(1).map(|i| to[i].clone());
    for (i, x) in b.iter().enumerate() {
        let id = &to[i];
        if !old.contains(id.as_str()) {
            out.push(Op::Add { on: on.into(), what: x.clone(), after: before(i) });
            now.insert(i.min(now.len()), id.clone());
            continue;
        }
        while now.get(i).is_some_and(|x| x != id) {
            // Yang dipindahkan ke belakang cukup dipindahkan sendiri, tanpa menggeser semua yang dilewatinya.
            let late = to.iter().position(|x| *x == now[i]).and_then(before).filter(|a| now.get(i + 1) == Some(id) && now.contains(a));
            let (mover, after) = match late {
                Some(a) => (now[i].clone(), Some(a)),
                None => (id.clone(), before(i)),
            };
            now.retain(|x| *x != mover);
            let at = after.as_ref().map_or(0, |a| now.iter().position(|x| x == a).map_or(now.len(), |i| i + 1));
            now.insert(at, mover.clone());
            out.push(Op::Move { on: on.into(), id: mover, after });
        }
    }
    // Slide terakhir tidak bisa dibuang, jadi penggantinya ditaruh lebih dulu.
    out.extend(drops);
    let was: HashMap<&str, &Value> = a.iter().map(|x| (id_of(x), x)).collect();
    for x in b {
        let Some((o, n)) = was.get(id_of(x)).and_then(|o| o.as_object()).zip(x.as_object()) else { continue };
        let to = fields(o, n, &["id", "els"]);
        if !to.is_empty() {
            out.push(Op::Set { on: on.into(), id: id_of(x).into(), to });
        }
        if on.is_empty() {
            let els = |d: &'_ Doc| d.get("els").and_then(Value::as_array).cloned().unwrap_or_default();
            lists(id_of(x), &els(o), &els(n), out);
        }
    }
}
/// Suntingan yang mengubah `a` menjadi `b`.
pub fn between(a: &Doc, b: &Doc) -> Vec<Op> {
    let mut to = fields(a, b, &APART);
    let maps = |d: &Doc| d.get("maps").and_then(Value::as_object).cloned().unwrap_or_default();
    to.extend(fields(&maps(a), &maps(b), &[]).into_iter().map(|(k, v)| (format!("{MAPS}{k}"), v)));
    let mut out = Vec::new();
    if !to.is_empty() {
        out.push(Op::Set { on: String::new(), id: String::new(), to });
    }
    lists("", list(a, ""), list(b, ""), &mut out);
    lists(EVERY, list(a, EVERY), list(b, EVERY), &mut out);
    out
}

// Mengurungkan

/// Yang terakhir kali diubah orang lain, dan kapan menurut hitungan halaman ini. Yang itu tidak boleh ikut diurungkan.
#[derive(Default)]
pub struct Theirs(HashMap<(String, String), u64>);
impl Theirs {
    pub fn note(&mut self, ops: &[Op], turn: u64) {
        for op in ops {
            let (on, id) = op.target();
            let mut mark = |id: &str, k: &str| _ = self.0.insert((id.to_string(), k.to_string()), turn);
            if let Op::Set { to, .. } = op {
                to.keys().for_each(|k| mark(id, k));
            }
            // Tanda bahwa isinya disentuh. Slide ikut tersentuh kalau elemen di dalamnya disentuh.
            mark(id, "");
            if !on.is_empty() && on != EVERY {
                mark(on, "");
            }
        }
    }
    fn since(&self, id: &str, k: &str, turn: u64) -> bool {
        self.0.get(&(id.to_string(), k.to_string())).is_some_and(|t| *t > turn)
    }
}

/// Satu langkah yang bisa diurungkan: suntingannya, dan kebalikannya.
#[derive(Clone, Debug, Default)]
pub struct Step {
    back: Vec<Op>,
    turn: u64,
}
impl Step {
    pub fn new(was: &Doc, now: &Doc, turn: u64) -> Step {
        Step { back: between(now, was), turn }
    }
    /// Tanda langkah ini. Tidak pernah sama untuk dua langkah.
    pub fn turn(&self) -> u64 {
        self.turn
    }
    pub fn is_empty(&self) -> bool {
        self.back.is_empty()
    }
    /// Gabungkan dengan langkah sesudahnya, supaya satu gerakan diurungkan sekaligus.
    pub fn join(&mut self, next: Step) {
        self.turn = next.turn;
        for op in next.back.into_iter().rev() {
            // Nilai yang paling awal yang dikembalikan.
            if let Op::Set { on, id, to } = &op && let Some(Op::Set { to: had, .. }) = self.back.iter_mut().find(|o| matches!(o, Op::Set { .. }) && o.target() == (on, id)) {
                for (k, v) in to {
                    if !had.contains_key(k) {
                        had.insert(k.clone(), v.clone());
                    }
                }
                continue;
            }
            self.back.insert(0, op);
        }
    }
    /// Kembalikan isinya. Yang sudah diubah atau diisi orang lain sejak itu dibiarkan.
    pub fn undo(&self, d: &mut Doc, theirs: &Theirs) -> bool {
        self.back.iter().fold(false, |did, op| did | match op {
            Op::Set { on, id, to } => {
                let to: Doc = to.iter().filter(|(k, _)| !theirs.since(id, k, self.turn)).map(|(k, v)| (k.clone(), v.clone())).collect();
                Op::Set { on: on.clone(), id: id.clone(), to }.apply(d)
            }
            Op::Drop { id, .. } if theirs.since(id, "", self.turn) => false,
            op => op.apply(d),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::apply;
    use serde_json::json;

    fn doc(v: Value) -> Doc {
        v.as_object().unwrap().clone()
    }
    fn deck(slides: &[(&str, &[&str])]) -> Doc {
        let slides: Vec<Value> = slides.iter().map(|(id, els)| json!({ "id": id, "els": els.iter().map(|e| json!({ "id": e, "x": 1 })).collect::<Vec<_>>() })).collect();
        doc(json!({ "name": "Rapat", "template": "nila", "slides": slides }))
    }
    /// Suntingannya harus benar-benar sampai ke isi yang baru.
    fn way(a: &Doc, b: &Doc) -> Vec<Op> {
        let (mut d, ops) = (a.clone(), between(a, b));
        apply(&mut d, &ops);
        let bare = |d: &Doc| d.iter().filter(|(k, v)| *k != "seq" && **v != json!([])).map(|(k, v)| (k.clone(), v.clone())).collect::<std::collections::BTreeMap<_, _>>();
        assert_eq!(bare(&d), bare(b));
        // Yang dikirim harus sama setelah dibaca lagi.
        assert_eq!(serde_json::from_str::<Vec<Op>>(&json!(ops).to_string()).unwrap(), ops);
        ops
    }

    #[test]
    fn only_what_changed_is_sent() {
        let a = deck(&[("s1", &["a", "b"]), ("s2", &["c"])]);
        let mut b = a.clone();
        b["slides"][0]["els"][1]["x"] = json!(9);
        assert_eq!(way(&a, &b), [Op::Set { on: "s1".into(), id: "b".into(), to: doc(json!({ "x": 9 })) }]);
        b["slides"][0]["els"][1].as_object_mut().unwrap().remove("x");
        b.insert("seq".into(), json!(40));
        assert_eq!(way(&a, &b), [Op::Set { on: "s1".into(), id: "b".into(), to: doc(json!({ "x": null })) }]);
        (b["name"], b["template"]) = (json!("Baru"), json!(3));
        b.insert("maps".into(), json!({ "7": { "city": { "col": 1 } } }));
        assert_eq!(way(&a, &b)[0], Op::Set { on: "".into(), id: "".into(), to: doc(json!({ "name": "Baru", "template": 3, "maps/7": { "city": { "col": 1 } } })) });
        way(&b, &a);
    }

    #[test]
    fn slides_and_elements_find_their_places() {
        let a = deck(&[("s1", &["a", "b", "c", "d"]), ("s2", &[]), ("s3", &["e"])]);
        for (b, n) in [
            (deck(&[("s1", &["b", "c", "d", "a"]), ("s2", &[]), ("s3", &["e"])]), 1),
            (deck(&[("s1", &["d", "a", "b", "c"]), ("s2", &[]), ("s3", &["e"])]), 1),
            (deck(&[("s3", &["e"]), ("s1", &["a", "b", "c", "d"]), ("s2", &[])]), 1),
            (deck(&[("s1", &["a", "x", "b", "d"]), ("s2", &["y"]), ("s4", &[]), ("s3", &["e"])]), 4),
            (deck(&[("s9", &["z"])]), 4),
            (deck(&[("s2", &["d", "c", "q", "b"]), ("s3", &[]), ("s1", &["d", "c", "b", "a"])]), 9),
        ] {
            assert!(way(&a, &b).len() <= n, "{:?}", way(&a, &b));
            way(&b, &a);
        }
        let mut b = a.clone();
        b.insert("every".into(), json!([{ "id": "a", "x": 1 }]));
        b["slides"][0]["els"].as_array_mut().unwrap().remove(0);
        assert_eq!((way(&a, &b).len(), way(&b, &a).len()), (2, 2));
    }

    #[test]
    fn two_people_end_with_the_same_slides() {
        let start = deck(&[("s1", &["a", "b"]), ("s2", &["c"])]);
        let (mut mine, mut yours) = (start.clone(), start.clone());
        (mine["slides"][0]["els"][0]["x"], yours["slides"][0]["els"][0]["y"]) = (json!(5), json!(6));
        mine["slides"][0]["els"].as_array_mut().unwrap().push(json!({ "id": "m1" }));
        yours["slides"].as_array_mut().unwrap().swap(0, 1);
        let mut all = start.clone();
        apply(&mut all, &between(&start, &mine));
        apply(&mut all, &between(&start, &yours));
        assert_eq!(all["slides"][1]["els"], json!([{ "id": "a", "x": 5, "y": 6 }, { "id": "b", "x": 1 }, { "id": "m1" }]));
        // Yang sudah dihapus orang lain tidak muncul lagi, dan yang sudah ada tidak dobel.
        let mut d = start.clone();
        assert!(!Op::Set { on: "s1".into(), id: "zz".into(), to: doc(json!({ "x": 1 })) }.apply(&mut d));
        assert!(!Op::Add { on: "s1".into(), what: json!({ "id": "a" }), after: None }.apply(&mut d) && !Op::Drop { on: "s9".into(), id: "a".into() }.apply(&mut d));
        // Slide terakhir tetap ada walau dua orang masing-masing menghapus satu.
        assert!(Op::Drop { on: "".into(), id: "s1".into() }.apply(&mut d) && !Op::Drop { on: "".into(), id: "s2".into() }.apply(&mut d));
        // Isi daftar tidak bisa diganti sekaligus lewat sifatnya.
        assert!(!Op::Set { on: "".into(), id: "".into(), to: doc(json!({ "slides": [] })) }.apply(&mut d));
        assert!(!Op::Set { on: "".into(), id: "s2".into(), to: doc(json!({ "id": "q", "els": [] })) }.apply(&mut d));
    }

    #[test]
    fn undoing_leaves_the_work_of_others() {
        let was = deck(&[("s1", &["a", "b"])]);
        let mut now = was.clone();
        (now["slides"][0]["els"][0]["x"], now["slides"][0]["els"][0]["c"]) = (json!(5), json!("p"));
        now["slides"][0]["els"].as_array_mut().unwrap().push(json!({ "id": "n" }));
        now["slides"].as_array_mut().unwrap().push(json!({ "id": "s2", "els": [] }));
        let step = Step::new(&was, &now, 1);
        let mut theirs = Theirs::default();
        let other = [
            Op::Set { on: "s1".into(), id: "a".into(), to: doc(json!({ "c": "x" })) },
            Op::Set { on: "s1".into(), id: "b".into(), to: doc(json!({ "x": 7 })) },
            Op::Add { on: "s2".into(), what: json!({ "id": "o" }), after: None },
        ];
        apply(&mut now, &other);
        theirs.note(&other, 2);
        assert!(step.undo(&mut now, &theirs));
        assert_eq!(now["slides"], json!([{ "id": "s1", "els": [{ "id": "a", "x": 1, "c": "x" }, { "id": "b", "x": 7 }] }, { "id": "s2", "els": [{ "id": "o" }] }]));
    }

    #[test]
    fn one_gesture_is_undone_at_once() {
        let was = deck(&[("s1", &["a", "b"])]);
        let (mut now, mut step) = (was.clone(), Step::default());
        for (i, x) in [3, 4, 5].into_iter().enumerate() {
            let old = now.clone();
            now["slides"][0]["els"][0]["x"] = json!(x);
            now["slides"][0]["els"][1]["y"] = json!(x);
            step.join(Step::new(&old, &now, i as u64));
        }
        assert_eq!((step.back.len(), step.turn), (2, 2));
        assert!(step.undo(&mut now, &Theirs::default()));
        assert_eq!(now, was);
    }
}
