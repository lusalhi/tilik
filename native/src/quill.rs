//! Mengetik di slide dengan gaya per kata dan poin. Yang disunting satu dokumen kecil berisi paragraf, lalu dibaca lagi jadi tulisan slide.
use crate::deck::{Flair, Par, Sign, Told, trim};
use nsh_base::rich_editor::commands::{BoxCommand, base_keymap, command};
use nsh_base::rich_editor::extensions::history::{HistoryOptions, history, redo, undo};
use nsh_base::rich_editor::extensions::keymap;
use nsh_base::rich_editor::model::{Mark, Node, Schema, SchemaSpec, Slice};
use nsh_base::rich_editor::state::{EditorState, EditorStateConfig, PluginKey, PluginSpec, TextSelection, Transaction};
use nsh_base::rich_editor::view::{EditorSession, NodeViews};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Satu perubahan gaya.
#[derive(Clone, Debug, PartialEq)]
pub enum Wear {
    Bold(bool),
    Italic(bool),
    Line(bool),
    Color(String),
}
impl Wear {
    /// base: tulisannya memang sudah tebal, jadi yang ditandai justru yang tidak tebal.
    pub fn on(&self, look: &mut Flair, base: bool) {
        match self {
            Wear::Bold(on) => look.b = (*on != base).then_some(*on),
            Wear::Italic(on) => look.i = *on,
            Wear::Line(on) => look.u = *on,
            Wear::Color(c) => look.c = c.clone(),
        }
    }
}
/// Yang sedang ditandai di tulisan yang diketik, atau yang di dekat kursornya.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mood {
    pub looks: Vec<Flair>,
    pub pars: Vec<Par>,
    /// Ada yang ditandai, bukan hanya kursor.
    pub some: bool,
    /// Belum ada tulisannya.
    pub blank: bool,
}
impl Mood {
    pub fn bold(&self, base: bool) -> bool {
        self.looks.iter().all(|l| l.b.unwrap_or(base))
    }
    /// Tanda paragrafnya. Kosong: berbeda-beda.
    pub fn sign(&self) -> Option<Sign> {
        one(self.pars.iter().map(|p| p.k))
    }
    /// Warnanya. Kosong: berbeda-beda.
    pub fn color(&self) -> Option<String> {
        one(self.looks.iter().map(|l| l.c.clone()))
    }
}
/// Satu nilai yang sama untuk semuanya.
pub fn one<T: PartialEq>(mut all: impl Iterator<Item = T>) -> Option<T> {
    let first = all.next()?;
    all.all(|x| x == first).then_some(first)
}

/// Tulisan slide yang sedang diketik.
#[derive(Clone, PartialEq)]
pub struct Quill {
    pub pad: EditorSession,
    /// Tulisannya memang tebal.
    base: Arc<Flag>,
}
#[derive(Default)]
struct Flag(AtomicBool);
impl PartialEq for Flag {
    fn eq(&self, _: &Flag) -> bool {
        true
    }
}
impl Flag {
    fn get(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

fn schema() -> Schema {
    // Yang ditempel dari aplikasi lain dibaca lewat tag-nya. Yang tidak dikenal jadi tulisan biasa.
    let rules: Vec<Value> = ["p", "h1", "h2", "h3", "h4"].iter().map(|t| json!({ "tag": t, "getAttrs": { "li": "data-li" } })).collect();
    SchemaSpec::from_json(&json!({
        "nodes": [
            ["doc", { "content": "paragraph+" }],
            ["paragraph", {
                "content": "text*", "attrs": { "li": { "default": "" } }, "toDOM": ["p", { "data-li": { "attr": "li" } }, 0],
                "parseDOM": rules,
            }],
            ["text", {}],
        ],
        "marks": [
            ["bold", { "attrs": { "on": { "default": true } }, "parseDOM": [{ "tag": "strong[data-on=false]", "attrs": { "on": false } }, { "tag": "strong" }, { "tag": "b" }], "toDOM": ["strong", { "data-on": { "attr": "on" } }, 0] }],
            ["italic", { "parseDOM": [{ "tag": "em" }, { "tag": "i" }], "toDOM": ["em", 0] }],
            ["line", { "parseDOM": [{ "tag": "u" }], "toDOM": ["u", 0] }],
            ["ink", { "attrs": { "c": { "default": "" } }, "parseDOM": [{ "tag": "span[data-ink]", "getAttrs": { "c": "data-ink" } }], "toDOM": ["span", { "data-ink": { "attr": "c" } }, 0] }],
        ],
    })).expect("the schema is valid")
}
/// Tanda paragraf di dokumennya, sekaligus nama gayanya: "dot0", "num1", atau kosong.
pub fn code(p: Par) -> String {
    match p.k {
        Sign::None => String::new(),
        Sign::Dot => format!("dot{}", p.lv),
        Sign::Num => format!("num{}", p.lv),
    }
}
fn par_of(n: &Node) -> Par {
    let c = n.attrs().get("li").and_then(Value::as_str).unwrap_or_default();
    let lv = c.get(3..).and_then(|l| l.parse().ok()).unwrap_or(0).min(Par::DEEP);
    match c.get(..3) {
        Some("dot") => Par { k: Sign::Dot, lv },
        Some("num") => Par { k: Sign::Num, lv },
        _ => Par::default(),
    }
}
fn look_of(marks: &[Mark]) -> Flair {
    let mut look = Flair::default();
    for m in marks {
        match m.ty().name() {
            "bold" => look.b = Some(m.attrs().get("on") != Some(&Value::Bool(false))),
            "italic" => look.i = true,
            "line" => look.u = true,
            "ink" => look.c = m.attrs().get("c").and_then(Value::as_str).unwrap_or_default().into(),
            _ => {}
        }
    }
    look
}
fn marks_of(look: &Flair) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(on) = look.b {
        out.push(json!({ "type": "bold", "attrs": { "on": on } }));
    }
    if look.i {
        out.push(json!({ "type": "italic" }));
    }
    if look.u {
        out.push(json!({ "type": "line" }));
    }
    if !look.c.is_empty() {
        out.push(json!({ "type": "ink", "attrs": { "c": look.c } }));
    }
    out
}
fn paper(schema: &Schema, t: &Told, pars: &[Par]) -> Node {
    let mut at = 0;
    let all: Vec<Value> = t.s.split('\n').enumerate().map(|(i, line)| {
        let (a, b) = (at, at + line.len());
        at = b + 1;
        let words: Vec<Value> = t.cut(a, b).iter().map(|(p, q, l)| json!({ "type": "text", "text": t.s[*p..*q], "marks": marks_of(l) })).collect();
        json!({ "type": "paragraph", "attrs": { "li": code(pars.get(i).copied().unwrap_or_default()) }, "content": words })
    }).collect();
    schema.node_from_json(&json!({ "type": "doc", "content": all })).expect("the text fits the schema")
}
/// Tulisannya, dan tanda paragrafnya.
fn read(doc: &Node) -> (Told, Vec<Par>) {
    let (mut t, mut pars) = (Told::default(), Vec::new());
    doc.for_each(&mut |p, _, i| {
        if i > 0 {
            t.s.push('\n');
        }
        pars.push(par_of(p));
        p.for_each(&mut |w, _, _| t.push(w.text().unwrap_or_default(), look_of(w.marks())));
    });
    (t, trim(pars))
}
/// Letak di dokumen dari letak di tulisannya, dalam satuan UTF-16. Tiap pergantian paragraf memakan dua tempat.
fn spot(t: &str, at: usize) -> usize {
    let mut units = 0;
    let lines = t.chars().take_while(|c| {
        units += c.len_utf16();
        units <= at
    }).filter(|c| *c == '\n').count();
    at.min(t.encode_utf16().count()) + lines + 1
}

fn mood(s: &EditorState) -> Mood {
    let sel = s.selection();
    let mut m = Mood { some: !sel.empty(), blank: s.doc().text_content().is_empty(), ..Mood::default() };
    let mut add = |look: Flair| if !m.looks.contains(&look) {
        m.looks.push(look);
    };
    if sel.empty() {
        add(look_of(&s.stored_marks().map_or_else(|| sel.resolved_from().marks(), <[Mark]>::to_vec)));
    }
    s.doc().nodes_between(sel.from(), sel.to(), &mut |n, _, _, _| {
        if n.is_text() && !sel.empty() {
            add(look_of(n.marks()));
        } else if n.is_textblock() {
            m.pars.push(par_of(n));
        }
        true
    });
    m
}
/// Ubah gaya yang ditandai. whole: semua tulisannya, apa pun yang ditandai.
fn wear(s: &EditorState, w: &Wear, base: bool, whole: bool) -> Transaction {
    let mut look = Flair::default();
    w.on(&mut look, base);
    let name = match w {
        Wear::Bold(_) => "bold",
        Wear::Italic(_) => "italic",
        Wear::Line(_) => "line",
        Wear::Color(_) => "ink",
    };
    let ty = s.schema().mark_type(name).expect("the mark is in the schema");
    let new = marks_of(&look).first().and_then(|m| Mark::from_json(s.schema(), m).ok());
    let mut tr = s.tr();
    let sel = s.selection();
    if sel.empty() {
        // Yang diketik berikutnya ikut bergaya itu.
        let mut now = s.stored_marks().map_or_else(|| sel.resolved_from().marks(), <[Mark]>::to_vec);
        now.retain(|m| m.ty().name() != name);
        now.extend(new.clone());
        tr.set_stored_marks(Some(Mark::set_from(now)));
    }
    if whole || !sel.empty() {
        let (a, b) = if whole { (0, s.doc().content().size()) } else { (sel.from(), sel.to()) };
        _ = match new {
            Some(m) => tr.add_mark(a, b, m).is_ok(),
            None => tr.remove_mark(a, b, ty.into()).is_ok(),
        };
    }
    tr
}
/// Ubah tanda paragraf-paragraf yang ditandai.
fn mark(s: &EditorState, f: impl Fn(Par) -> Par) -> Option<Transaction> {
    let sel = s.selection();
    let mut tr = s.tr();
    let mut any = false;
    s.doc().nodes_between(sel.from(), sel.to(), &mut |n, pos, _, _| {
        if n.is_textblock() {
            let (was, now) = (par_of(n), f(par_of(n)));
            if was != now {
                any |= tr.set_node_attribute(pos, "li", Value::String(code(now))).is_ok();
            }
        }
        false
    });
    // Gaya yang baru dipilih untuk ketikan berikutnya tidak hilang.
    tr.set_stored_marks(s.stored_marks().map(<[Mark]>::to_vec));
    any.then_some(tr)
}

/// Perintah yang selesai begitu ada perubahannya.
fn does(f: impl Fn(&EditorState) -> Option<Transaction> + Send + Sync + 'static) -> BoxCommand {
    command(move |s, dispatch| match (f(s), dispatch) {
        (Some(tr), Some(d)) => {
            d(tr);
            true
        }
        (tr, _) => tr.is_some(),
    })
}
fn enter(s: &EditorState) -> Option<Transaction> {
    let sel = s.selection();
    let here = sel.resolved_from().parent();
    let par = par_of(here);
    if par.k != Sign::None && sel.empty() && here.content().size() == 0 {
        // Enter di poin yang kosong mengakhiri daftarnya, satu tingkat demi satu tingkat.
        return mark(s, |p| if p.lv > 0 { p.step(-1) } else { Par::default() });
    }
    let marks = s.stored_marks().map_or_else(|| sel.resolved_from().marks(), <[Mark]>::to_vec);
    let mut tr = s.tr();
    if !sel.empty() {
        tr.delete_selection();
    }
    let at = tr.selection().from();
    tr.split(at, 1, None).ok()?;
    tr.set_stored_marks(Some(marks));
    tr.scroll_into_view();
    Some(tr)
}
fn backspace(s: &EditorState) -> Option<Transaction> {
    let sel = s.selection();
    let at = sel.resolved_from();
    if !sel.empty() || sel.from() != at.start(at.depth) || par_of(at.parent()) == Par::default() {
        return None;
    }
    mark(s, |_| Par::default())
}

thread_local! {
    /// Yang dikerjakan di luar penyuntingnya: selesai mengetik, dan menyimpan.
    static OUT: RefCell<Option<std::rc::Rc<dyn Fn(&str)>>> = const { RefCell::new(None) };
}
/// Dengarkan tombol yang bukan urusan penyuntingnya.
pub fn listen(f: impl Fn(&str) + 'static) {
    OUT.set(Some(std::rc::Rc::new(f)));
}
fn out(what: &'static str) -> BoxCommand {
    command(move |_, dispatch| {
        if dispatch.is_some() && let Some(f) = OUT.with_borrow(Clone::clone) {
            f(what);
        }
        true
    })
}

/// Daftar yang ditempel dari aplikasi lain menjadi paragraf bertanda. Yang dibaca hanya tag-nya, isinya dibiarkan.
fn flat(html: &str) -> String {
    let (mut out, mut lists, mut rest) = (String::new(), Vec::new(), html);
    // Paragraf di dalam sebuah poin tetap poin itu juga.
    let mut inside = false;
    while let Some(i) = rest.find('<') {
        out += &rest[..i];
        let Some(n) = rest[i..].find('>') else { break };
        let tag = &rest[i..=i + n];
        rest = &rest[i + n + 1..];
        let name = tag[1..].split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or_default().to_lowercase();
        match name.as_str() {
            "ul" | "ol" => {
                lists.push(name == "ol");
                inside = false;
            }
            "/ul" | "/ol" => {
                lists.pop();
                inside = false;
            }
            "li" => {
                let p = Par { k: if lists.last() == Some(&true) { Sign::Num } else { Sign::Dot }, lv: (lists.len().max(1) - 1).min(Par::DEEP as usize) as u8 };
                out += &format!("<p data-li=\"{}\">", code(p));
                inside = true;
            }
            "/li" if inside => {
                out += "</p>";
                inside = false;
            }
            "/li" => {}
            "p" | "/p" | "div" | "/div" if inside => {}
            _ => out += tag,
        }
    }
    out + rest
}
struct Lists;
impl PluginSpec for Lists {
    fn key(&self) -> PluginKey {
        PluginKey::new("lists")
    }
    fn transform_pasted_html(&self, _: &EditorState, html: String) -> String {
        flat(&html)
    }
    /// Paragraf pertama yang ditempel melebur ke paragraf di tempat kursornya, jadi tandanya dipasang sendiri.
    fn handle_paste(&self, s: &EditorState, slice: &Slice, dispatch: &mut dyn FnMut(Transaction)) -> bool {
        let sel = s.selection();
        let at = sel.resolved_from();
        let (here, start) = (par_of(at.parent()), at.start(at.depth) - 1);
        let new: Vec<Par> = slice.content.iter().filter(|n| n.is_textblock()).map(par_of).collect();
        let mut tr = s.tr();
        tr.replace_selection(slice.clone());
        let put = |tr: &mut Transaction, pos: usize, p: Par| _ = tr.set_node_attribute(pos, "li", Value::String(code(p)));
        if here == Par::default() {
            if let Some(p) = new.first().filter(|p| **p != here && at.parent().content().size() == 0) {
                put(&mut tr, start, *p);
            }
        } else if new.iter().all(|p| *p == Par::default()) {
            // Baris biasa yang ditempel ke sebuah poin ikut menjadi poin.
            let mut all = Vec::new();
            tr.doc().nodes_between(start, tr.selection().from(), &mut |n, pos, _, _| {
                if n.is_textblock() {
                    all.push(pos);
                }
                false
            });
            all.into_iter().for_each(|pos| put(&mut tr, pos, here));
        }
        tr.scroll_into_view();
        dispatch(tr);
        true
    }
}
/// "- " dan "1. " di awal paragraf menjadi poin.
struct Signs;
impl PluginSpec for Signs {
    fn key(&self) -> PluginKey {
        PluginKey::new("signs")
    }
    fn handle_text_input(&self, s: &EditorState, from: usize, to: usize, text: &str, dispatch: &mut dyn FnMut(Transaction)) -> bool {
        let Ok(at) = s.doc().resolve(from) else { return false };
        if text != " " || from != to || !at.parent().is_textblock() || par_of(at.parent()) != Par::default() {
            return false;
        }
        let start = at.start(at.depth);
        let k = match at.parent().text_between(0, from - start, None, None).as_str() {
            "-" | "*" | "\u{2022}" => Sign::Dot,
            "1." | "1)" => Sign::Num,
            _ => return false,
        };
        let mut tr = s.tr();
        if tr.delete(start, from).is_err() || tr.set_node_attribute(start - 1, "li", Value::String(code(Par { k, lv: 0 }))).is_err() {
            return false;
        }
        // Gaya yang sudah dipilih tidak ikut terhapus bersama tandanya.
        tr.set_stored_marks(Some(s.stored_marks().map_or_else(|| at.marks(), <[Mark]>::to_vec)));
        dispatch(tr);
        true
    }
}

impl Quill {
    /// at: letak kursornya, dalam satuan UTF-16. head: memakai huruf judul, yang tebalnya tetap dan jarang berupa daftar.
    pub fn new(t: &Told, pars: &[Par], at: usize, (base, head): (bool, bool)) -> Quill {
        let base = Arc::new(Flag(AtomicBool::new(base)));
        let look = |make: fn(bool) -> Wear, now: fn(&Mood, bool) -> bool| {
            let base = base.clone();
            does(move |s| {
                let base = base.get();
                Some(wear(s, &make(!now(&mood(s), base)), base, false))
            })
        };
        let list = |k: Sign| does(move |s| {
            let on = mood(s).sign() == Some(k);
            mark(s, |p| p.sign(if on { Sign::None } else { k }))
        });
        // Tab tidak keluar dari tulisannya selama yang diketik sebuah poin, walaupun sudah di tingkat terdalam.
        let step = |by: i8| command(move |s, d| match (mark(s, |p| p.step(by)), d) {
            (Some(tr), Some(d)) => {
                d(tr);
                true
            }
            _ => mood(s).pars.iter().any(|p| p.k != Sign::None),
        });
        let bold = if head { command(|_, _| true) } else { look(Wear::Bold, Mood::bold) };
        let mut keys: Vec<(String, BoxCommand)> = [
            ("Enter", does(enter)), ("Shift-Enter", does(enter)), ("Backspace", does(backspace)), ("Tab", step(1)), ("Shift-Tab", step(-1)), ("Mod-b", bold),
            ("Mod-i", look(Wear::Italic, |m, _| m.looks.iter().all(|l| l.i))), ("Mod-u", look(Wear::Line, |m, _| m.looks.iter().all(|l| l.u))),
            ("Mod-Shift-7", list(Sign::Num)), ("Mod-Shift-8", list(Sign::Dot)), ("Mod-z", command(undo)), ("Mod-y", command(redo)), ("Mod-Shift-z", command(redo)),
            ("Escape", out("done")), ("Mod-s", out("save")),
        ].into_iter().map(|(k, c)| (k.to_string(), c)).collect();
        let mut plugins = vec![keymap(std::mem::take(&mut keys)), keymap(base_keymap()), history(HistoryOptions::default()), Arc::new(Lists)];
        if !head {
            plugins.push(Arc::new(Signs));
        }
        let schema = schema();
        let doc = paper(&schema, t, pars);
        let state = EditorState::create(EditorStateConfig::new(schema).selection(TextSelection::create(&doc, spot(&t.s, at), None)).doc(doc).plugins(plugins)).expect("the editor starts");
        Quill { pad: EditorSession::new(state, NodeViews::default()), base }
    }
    pub fn read(&self) -> (Told, Vec<Par>) {
        read(self.pad.state().doc())
    }
    pub fn mood(&self) -> Mood {
        mood(&self.pad.state())
    }
    /// Letak kursornya di tulisannya, dalam satuan UTF-16.
    pub fn caret(&self) -> u32 {
        let s = self.pad.state();
        let head = s.selection().resolved_head();
        (head.pos.saturating_sub(1 + head.index(0))) as u32
    }
    /// whole: seluruh tulisannya. Selain itu yang ditandai, atau yang diketik berikutnya.
    pub fn wear(&self, w: &Wear, whole: bool) {
        self.send(Some(wear(&self.pad.state(), w, self.base.get(), whole)));
    }
    pub fn mark(&self, f: impl Fn(Par) -> Par) {
        self.send(mark(&self.pad.state(), f));
    }
    /// Seluruh tulisannya sekarang tebal, atau tidak.
    pub fn rebase(&self, bold: bool) {
        self.base.0.store(bold, Ordering::Relaxed);
    }
    fn send(&self, tr: Option<Transaction>) {
        if let Some(tr) = tr {
            _ = self.pad.dispatch(tr);
        }
        // Setelah menekan tombol di panel, yang diketik tetap masuk ke tulisannya.
        self.pad.focus();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_base::rich_editor::state::KeyEvent;

    fn quill(s: &str, pars: &[Par], at: usize) -> Quill {
        Quill::new(&s.into(), pars, at, (false, false))
    }
    fn select(q: &Quill, a: usize, b: usize) {
        let s = q.pad.state();
        let t = read(s.doc()).0.s;
        let mut tr = s.tr();
        tr.set_selection(TextSelection::create(s.doc(), spot(&t, a), Some(spot(&t, b))));
        q.pad.dispatch(tr).unwrap();
    }
    fn press(q: &Quill, key: &str, mods: &str) -> bool {
        let mut e = KeyEvent::new(key);
        (e.ctrl, e.mod_key, e.shift) = (mods.contains('c'), mods.contains('c'), mods.contains('s'));
        let s = q.pad.state();
        let mut all = Vec::new();
        let done = s.plugins().iter().any(|p| p.handle_key_down(&s, &e, &mut |tr| all.push(tr)));
        all.into_iter().for_each(|tr| q.pad.dispatch(tr).unwrap());
        done
    }
    fn write(q: &Quill, text: &str) {
        for c in text.chars() {
            let s = q.pad.state();
            let (a, b, c) = (s.selection().from(), s.selection().to(), c.to_string());
            let mut all = Vec::new();
            if !s.plugins().iter().any(|p| p.handle_text_input(&s, a, b, &c, &mut |tr| all.push(tr))) {
                let mut tr = s.tr();
                tr.insert_text(&c, None, None);
                all.push(tr);
            }
            all.into_iter().for_each(|tr| q.pad.dispatch(tr).unwrap());
        }
    }
    const DOT: Par = Par { k: Sign::Dot, lv: 0 };

    #[test]
    fn styled_text_survives_the_editor() {
        let mut t = Told::default();
        t.push("Caf\u{e9} \u{1f600} ", Flair::default());
        t.push("up", Flair { b: Some(true), c: "s".into(), ..Flair::default() });
        t.push("\n\nlast", Flair { i: true, u: true, ..Flair::default() });
        let pars = [DOT, Par::default(), Par { k: Sign::Num, lv: 2 }];
        let q = Quill::new(&t, &pars, 9, (false, false));
        let (now, back) = q.read();
        assert_eq!((now.s.as_str(), back), (t.s.as_str(), pars.to_vec()));
        assert_eq!(now.cut(6, 12).last().unwrap().2, t.looks[0].2);
        assert_eq!(now.looks.last().unwrap(), &(t.s.len() - 4, t.s.len(), t.looks[1].2.clone()));
        for at in [0, 5, 7, 9, 10, 11, 15] {
            assert_eq!(Quill::new(&t, &pars, at, (false, false)).caret(), at as u32);
        }
    }

    #[test]
    fn only_the_marked_words_change() {
        let q = quill("Sales went up", &[], 0);
        select(&q, 6, 10);
        assert!(press(&q, "b", "c") && press(&q, "i", "c"));
        q.wear(&Wear::Color("#ff0000".into()), false);
        let look = Flair { b: Some(true), i: true, u: false, c: "#ff0000".into() };
        assert_eq!(q.read().0.looks, [(6, 10, look.clone())]);
        assert_eq!(q.mood(), Mood { looks: vec![look], pars: vec![Par::default()], some: true, blank: false });
        // Sekali lagi mengembalikannya.
        press(&q, "b", "c");
        assert_eq!(q.read().0.looks[0].2.b, None);
        // Seluruh tulisannya.
        q.wear(&Wear::Italic(false), true);
        q.wear(&Wear::Color(String::new()), true);
        assert!(q.read().0.looks.is_empty());
        // Tiap langkah bisa dibatalkan.
        for _ in 0..8 {
            press(&q, "z", "c");
        }
        assert_eq!(q.read().0, "Sales went up".into());
    }

    #[test]
    fn in_bold_text_a_word_can_be_made_plain() {
        let q = Quill::new(&"All bold".into(), &[], 0, (true, false));
        select(&q, 0, 3);
        assert!(q.mood().bold(true));
        press(&q, "b", "c");
        assert_eq!(q.read().0.looks, [(0, 3, Flair { b: Some(false), ..Flair::default() })]);
    }

    #[test]
    fn typing_goes_on_in_the_chosen_style() {
        let q = quill("", &[], 0);
        assert!(q.mood().blank);
        press(&q, "b", "c");
        write(&q, "Bold");
        press(&q, "Enter", "");
        write(&q, "too");
        press(&q, "b", "c");
        write(&q, " not");
        let (t, _) = q.read();
        assert_eq!(t.s, "Bold\ntoo not");
        let bold = Flair { b: Some(true), ..Flair::default() };
        assert_eq!(t.looks, [(0, 4, bold.clone()), (5, 8, bold)]);
    }

    #[test]
    fn a_dash_starts_a_list_and_an_empty_point_ends_it() {
        let q = quill("", &[], 0);
        write(&q, "- One");
        press(&q, "Enter", "");
        write(&q, "Two");
        assert!(press(&q, "Tab", ""));
        assert_eq!(q.read(), ("One\nTwo".into(), vec![DOT, Par { lv: 1, ..DOT }]));
        press(&q, "Enter", "");
        press(&q, "Enter", "");
        assert_eq!(q.read().1[2], DOT);
        press(&q, "Enter", "");
        write(&q, "After 1. ");
        assert_eq!(q.read(), ("One\nTwo\nAfter 1. ".into(), vec![DOT, Par { lv: 1, ..DOT }]));
        // Gaya yang dipilih sebelum daftarnya dimulai tetap berlaku.
        let bold = quill("", &[], 0);
        press(&bold, "b", "c");
        write(&bold, "- One");
        assert_eq!(bold.read().0.looks, [(0, 3, Flair { b: Some(true), ..Flair::default() })]);
        // Di luar daftar, Tab bukan urusan penyuntingnya.
        assert!(!press(&q, "Tab", ""));
        // Di huruf judul, "1. " tetap tulisan.
        let head = Quill::new(&"".into(), &[], 0, (false, true));
        write(&head, "1. Start");
        assert_eq!(head.read(), ("1. Start".into(), vec![]));
    }

    #[test]
    fn lists_are_switched_for_every_marked_paragraph() {
        let q = quill("One\nTwo\nThree", &[], 0);
        select(&q, 1, 5);
        assert!(press(&q, "7", "cs"));
        let num = Par { k: Sign::Num, lv: 0 };
        assert_eq!(q.read().1, [num, num]);
        assert_eq!(q.mood().sign(), Some(Sign::Num));
        assert!(press(&q, "8", "cs"));
        assert_eq!(q.read().1, [DOT, DOT]);
        // Hapus di awal poin melepas tandanya, bukan menyambung barisnya.
        select(&q, 4, 4);
        press(&q, "Backspace", "");
        assert_eq!(q.read(), ("One\nTwo\nThree".into(), vec![DOT]));
        select(&q, 0, 0);
        press(&q, "8", "cs");
        assert!(q.read().1.is_empty());
    }

    #[test]
    fn copied_text_comes_back_with_its_style() {
        let mut t = Told::from("One ");
        t.push("two", Flair { b: Some(false), c: "p~40".into(), ..Flair::default() });
        t.push("\nMore", Flair::default());
        let pars = vec![Par { lv: 1, ..DOT }, DOT];
        let q = Quill::new(&t, &pars, 0, (true, false));
        let el = nsh_base::rich_editor::formats::doc_to_html(q.pad.state().doc());
        let to = quill("", &[], 0);
        assert!(to.pad.paste_html(&el), "{el}");
        assert_eq!(to.read(), (t, pars), "{el}");
    }

    #[test]
    fn pasted_lists_keep_their_points() {
        let q = quill("", &[], 0);
        assert!(q.pad.paste_html("<h2>Plan</h2><ul><li><p>First <b>big</b> step</p></li><li>Second<ol><li>Inner</li></ol></li></ul><ol><li>Third</li></ol>"));
        let (t, pars) = q.read();
        assert_eq!(t.s, "Plan\nFirst big step\nSecond\nInner\nThird");
        assert_eq!(pars, [Par::default(), DOT, DOT, Par { k: Sign::Num, lv: 1 }, Par { k: Sign::Num, lv: 0 }]);
        // Baris biasa yang ditempel ke sebuah poin ikut menjadi poin.
        let to = quill("One\nAfter", &[DOT], 3);
        assert!(to.pad.paste_text(" two\nThree"));
        assert_eq!(to.read(), ("One two\nThree\nAfter".into(), vec![DOT, DOT]));
        assert_eq!(t.looks, [(11, 14, Flair { b: Some(true), ..Flair::default() })]);
    }
}
