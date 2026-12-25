//! Menulis SQL: penyunting, pewarnaan, saran saat mengetik, dan daftar tabel.
use crate::app::Page;
use crate::ask::Desk;
use crate::data::{Cited, Field, Item, Source, Table, post};
use crate::format::{ago, num};
use crate::look::*;
use crate::over::select;
use crate::query::{Book, mark};
use crate::soft::*;
use crate::ui::*;
use nsh_base::text_view::PartStyle;
use nsh_base::editor::*;
use nsh_core::AccessibilityValue;
use nsh_core::keymap::Keystroke;
use nsh_core::element::{StyleRefinement, TouchClaim, set_tokens, tokens};
use nsh_core::prelude::*;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

// Kata

const KEYS: &str = "SELECT FROM WHERE GROUP BY ORDER HAVING LIMIT OFFSET AS ON USING JOIN INNER LEFT RIGHT FULL OUTER CROSS NATURAL LATERAL UNION ALL INTERSECT EXCEPT MINUS DISTINCT WITH RECURSIVE AND OR NOT IN IS LIKE ILIKE BETWEEN EXISTS ANY SOME CASE WHEN THEN ELSE END ASC DESC NULLS FIRST LAST OVER PARTITION ROWS RANGE PRECEDING FOLLOWING UNBOUNDED CURRENT ROW WINDOW FILTER QUALIFY FETCH NEXT ONLY VALUES CAST EXTRACT INTERVAL COLLATE ESCAPE SIMILAR TO FOR SET INTO INSERT UPDATE DELETE CREATE TABLE VIEW DROP ALTER PIVOT UNPIVOT EXPLAIN DESCRIBE COUNT SUM AVG MIN MAX COALESCE NULLIF ROUND ABS LOWER UPPER LENGTH SUBSTRING TRIM REPLACE CONCAT ROW_NUMBER RANK DENSE_RANK LAG LEAD FIRST_VALUE LAST_VALUE NTILE MEDIAN DATE_TRUNC DATE_PART DATE_DIFF NOW CURRENT_DATE CURRENT_TIMESTAMP";
const FIXED: &str = "NULL TRUE FALSE";
const TYPES: &str = "INT INTEGER BIGINT SMALLINT DOUBLE FLOAT REAL DECIMAL NUMERIC NUMBER VARCHAR VARCHAR2 CHAR TEXT DATE TIME TIMESTAMP TIMESTAMPTZ DATETIME BOOLEAN JSON UUID";
/// Kata yang tidak boleh dipakai sebagai nama kecuali di dalam tanda kutip.
const TAKEN: &str = "all and any as asc between both by case cast check collate column constraint create cross current default delete desc distinct do drop else end except exists false fetch for foreign from full grant group having in inner insert into intersect is join leading left like limit natural not null offset on only or order outer primary references returning right select set some table then to trailing true union unique update user using values when where window with";
const TAKEN_MYSQL: &str = "change condition groups index interval key keys kill lead lag lines load lock match mod option range rank read release rename repeat replace row rows schema schemas system usage virtual write";
const TAKEN_ORACLE: &str = "access add alter audit char cluster comment compress connect date decimal exclusive file float identified immediate increment index initial integer level lock long maxextents minus mlslabel mode modify noaudit nocompress nowait number of offline online option pctfree prior public raw rename resource revoke row rowid rownum rows session share size smallint start successful synonym sysdate trigger uid validate varchar varchar2 view whenever";
fn has(list: &str, word: &str) -> bool {
    list.split(' ').any(|w| w.eq_ignore_ascii_case(word))
}

/// Nama yang boleh ditulis tanpa tanda kutip. Oracle membacanya sebagai huruf besar, jadi `ORDERS` bisa ditulis `orders`.
fn bare(engine: &str, n: &str) -> bool {
    let (first, all) = (n.chars().next().unwrap_or('0'), |ok: fn(char) -> bool| n.chars().all(ok));
    if has(TAKEN, n) {
        return false;
    }
    match engine {
        "oracle" => first.is_ascii_uppercase() && all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '_' | '$' | '#')) && !has(TAKEN_ORACLE, n),
        "postgres" => !first.is_ascii_digit() && all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
        _ => !first.is_ascii_digit() && all(|c| c.is_ascii_alphanumeric() || c == '_') && !(engine == "mysql" && has(TAKEN_MYSQL, n)),
    }
}
/// Nama seperti yang biasa diketik.
fn spoken(engine: &str, n: &str) -> String {
    if engine == "oracle" && bare(engine, n) { n.to_lowercase() } else { n.into() }
}
/// Nama yang siap ditaruh di dalam SQL.
fn quote(engine: &str, n: &str) -> String {
    match engine {
        _ if bare(engine, n) => spoken(engine, n),
        "mysql" => format!("`{}`", n.replace('`', "``")),
        _ => format!("\"{}\"", n.replace('"', "\"\"")),
    }
}
fn home(t: &Table) -> Option<&str> {
    t.schema.as_deref().filter(|s| !s.is_empty() && *s != "public")
}
/// Nama tabel beserta skemanya kalau perlu.
fn full(engine: &str, t: &Table) -> String {
    home(t).map_or(String::new(), |s| quote(engine, s) + ".") + &quote(engine, &t.name)
}

// Pewarnaan

/// Keadaan di ujung sebuah potongan. Komentar dan teks boleh lebih dari satu baris.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Mode {
    #[default]
    Plain,
    /// Komentar `--`, sampai ujung barisnya saja.
    Line,
    Comment,
    Quote(char),
    /// Di dalam `{{ }}`.
    Hole,
}
type Paint = Vec<(Range<usize>, EditorToken)>;
fn paint(line: &str, from: Mode, out: &mut Paint) -> Mode {
    let (mut mode, mut i) = (if matches!(from, Mode::Line | Mode::Hole) { Mode::Plain } else { from }, 0);
    while i < line.len() {
        let rest = &line[i..];
        let c = rest.chars().next().unwrap_or(' ');
        let run = |ok: fn(char) -> bool| i + rest.find(|c| !ok(c)).unwrap_or(rest.len());
        let to = match mode {
            Mode::Comment => {
                let end = rest.find("*/").map(|e| i + e + 2);
                out.push((i..end.unwrap_or(line.len()), EditorToken::Comment));
                end
            }
            Mode::Quote(q) => {
                let end = rest.find(q).map(|e| i + e + 1);
                if q == '\'' {
                    out.push((i..end.unwrap_or(line.len()), EditorToken::String));
                }
                end
            }
            Mode::Hole => rest.find("}}").map(|e| i + e + 2),
            _ => None,
        };
        if mode != Mode::Plain {
            match to {
                Some(to) => (mode, i) = (Mode::Plain, to),
                None => return mode,
            }
        } else if rest.starts_with("--") {
            out.push((i..line.len(), EditorToken::Comment));
            return Mode::Line;
        } else if rest.starts_with("/*") {
            out.push((i..i + 2, EditorToken::Comment));
            (mode, i) = (Mode::Comment, i + 2);
        } else if rest.starts_with("{{") {
            (mode, i) = (Mode::Hole, i + 2);
        } else if matches!(c, '\'' | '"' | '`') {
            if c == '\'' {
                out.push((i..i + 1, EditorToken::String));
            }
            (mode, i) = (Mode::Quote(c), i + 1);
        } else if c.is_ascii_digit() {
            let end = run(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_');
            out.push((i..end, EditorToken::Number));
            i = end;
        } else if c.is_alphabetic() || c == '_' {
            let end = run(|c| c.is_alphanumeric() || matches!(c, '_' | '$' | '#'));
            let word = &line[i..end];
            let kind = if has(FIXED, word) { Some(EditorToken::Number) } else if has(TYPES, word) { Some(EditorToken::Built) } else { has(KEYS, word).then_some(EditorToken::Keyword) };
            out.extend(kind.map(|k| (i..end, k)));
            i = end;
        } else {
            if c.is_ascii_punctuation() {
                out.push((i..i + 1, EditorToken::Attr));
            }
            i += c.len_utf8();
        }
    }
    mode
}

/// Pewarna yang hanya membaca ulang mulai dari baris yang berubah.
struct Painter {
    /// Keadaan di awal tiap baris yang sudah dibaca, dan letaknya di dalam tulisan.
    starts: Vec<(Mode, usize)>,
    done: bool,
}
impl EditorHighlighter for Painter {
    fn edited(&mut self, e: &EditorTextEdit) {
        if e.first_line < self.starts.len() {
            self.starts.truncate(e.first_line + 1);
            self.done = false;
        }
    }
    fn highlight(&mut self, text: &EditorText, last: usize, budget: Duration, tokens: &mut EditorTokens) -> bool {
        let (began, mut line) = (nsh_core::time::Instant::now(), String::new());
        while !self.done && self.starts.len() <= last + 1 {
            let (mode, at) = self.starts[self.starts.len() - 1];
            let more = text.read_line(at, &mut line);
            let mut out = Paint::new();
            let end = paint(line.trim_end_matches('\n'), mode, &mut out);
            tokens.line(self.starts.len() - 1, out);
            if more { self.starts.push((end, at + line.len())) } else { self.done = true }
            if began.elapsed() > budget {
                return self.done || self.starts.len() > last + 1;
            }
        }
        true
    }
    fn frontier(&self) -> usize {
        self.starts.len() - !self.done as usize
    }
}

/// Letak tiap `{{nama}}`: barisnya dan kolomnya.
fn holes(sql: &str) -> Vec<(u32, Range<u32>)> {
    let mut out = Vec::new();
    for (n, line) in sql.split('\n').enumerate() {
        let (mut from, at) = (0, |i: usize| line[..i].encode_utf16().count() as u32);
        while let Some(a) = line[from..].find("{{").map(|a| a + from) {
            let Some(b) = line[a + 2..].find("}}").map(|b| a + 2 + b) else { break };
            if line[a + 2..b].contains(['{', '}']) {
                from = a + 1;
                continue;
            }
            out.push((n as u32, at(a)..at(b + 2)));
            from = b + 2;
        }
    }
    out
}

// Pertanyaan tersimpan di dalam SQL: `{{#12-omzet-per-cabang}}`. Hanya nomornya yang dibaca, sisanya keterangan untuk pembaca.

/// Huruf dan angkanya saja, dipotong di batas kata kalau kepanjangan.
fn slug(name: &str, sep: char, most: usize) -> String {
    let all = name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(&sep.to_string());
    if all.chars().count() <= most {
        return all;
    }
    let cut: String = all.chars().take(most + 1).collect();
    cut.rfind(sep).map_or(cut.as_str(), |i| &cut[..i]).chars().take(most).collect()
}
fn hole(id: i64, name: &str) -> String {
    let s = slug(name, '-', 48);
    format!("{{{{#{id}{}{s}}}}}", if s.is_empty() { "" } else { "-" })
}
/// Nama pendek untuk ditulis setelah rujukannya. MySQL dan PostgreSQL lama mewajibkannya. all: kata yang sudah ada di SQL-nya.
fn nick(id: i64, name: &str, engine: &str, all: &[Word]) -> String {
    let mut s = slug(name, '_', 28);
    let fine = s.starts_with(|c: char| c.is_ascii_lowercase()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !fine || has(TAKEN, &s) || has("group groups lateral qualify returning row rows", &s) || ["current_", "session_", "system_", "local_", "utc_"].iter().any(|w| s.starts_with(w)) {
        s = format!("q{id}");
    }
    let free = |s: &str| !all.iter().any(|w| w.text.eq_ignore_ascii_case(s));
    let out = std::iter::once(s.clone()).chain((2..).map(|i| format!("{s}_{i}"))).find(|s| free(s)).unwrap_or_default();
    format!("{}{out}", if engine == "oracle" { " " } else { " AS " })
}
/// Teks yang disisipkan untuk satu pertanyaan, tergantung apa yang sudah tertulis di depan dan di belakang kursornya.
fn put_card(id: i64, name: &str, engine: &str, before: &str, after: &str) -> String {
    let near = words(before);
    if near.is_empty() && words(after).is_empty() {
        return format!("SELECT *\nFROM {}{}", hole(id, name), nick(id, name, engine, &[]));
    }
    // Di dalam IN (...) dan sejenisnya, dan setelah AS, tidak boleh diberi nama lagi.
    let last = near.iter().rev().find(|w| w.quoted || w.text != "(");
    if last.is_some_and(|w| ["in", "as", "exists", "any", "all"].iter().any(|k| w.is(k))) {
        return hole(id, name);
    }
    hole(id, name) + &nick(id, name, engine, &near.into_iter().chain(words(after)).collect::<Vec<_>>())
}
/// Pertanyaan yang bisa dipakai di database ini. Di "My files", pertanyaan dari database lain dibaca lewat salinannya.
fn usable(all: &[Item], db: i64, files: bool, except: Option<i64>) -> Vec<&Item> {
    let mut out: Vec<&Item> = all.iter().filter(|x| x.kind == "card" && x.trashed_at.is_none() && Some(x.id) != except && (x.source_id == Some(db) || files && x.copied_at.is_some())).collect();
    out.sort_by_cached_key(|x| x.name.to_lowercase());
    out
}
/// Pertanyaan yang dipakai, dibaca seperti tabel: menurut nomornya, dan menurut nama yang diberikan di dalam WITH.
fn asked(all: &[Word], used: &[Cited]) -> Vec<Table> {
    let table = |name: String, c: &Cited| Table { id: -c.id, name, fields: c.cols.iter().flatten().map(|k| Field { name: k.name.clone(), db_type: k.ty.clone(), ..Field::default() }).collect(), ..Table::default() };
    let find = |w: &Word| used.iter().find(|c| w.quoted && w.text.strip_prefix('#').is_some_and(|n| n == c.id.to_string()));
    let named = all.iter().enumerate().filter_map(|(i, w)| {
        let c = find(w)?;
        let mut before = all[..i].iter().rev().skip_while(|w| w.is("not") || w.is("materialized"));
        before.next().filter(|w| w.is("as"))?;
        Some(table(before.next().filter(|w| w.name())?.text.clone(), c))
    });
    used.iter().map(|c| table(format!("#{}", c.id), c)).chain(named).collect()
}
/// Rujukan pertanyaan yang sedang diketik di letak ini: awalnya, ujungnya, dan yang sudah tertulis setelah tanda #.
fn typing(sql: &str, at: usize) -> Option<(usize, usize, &str)> {
    let line = sql.get(..at)?.rsplit('\n').next()?;
    let inside = &line[line.rfind("{{")? + 2..];
    let typed = inside.trim_start().strip_prefix('#').filter(|t| !t.contains(['{', '}']))?;
    // Kurung tutupnya bisa sudah ada, karena ikut ditulis penyuntingnya.
    let end = sql[at..].find(['{', '}', '\n']).filter(|e| sql[at + e..].starts_with("}}")).map_or(at, |e| at + e + 2);
    Some((at - inside.len() - 2, end, typed))
}
/// Pertanyaan yang cocok dengan rujukan yang sedang diketik. at: awal kata terakhirnya. Kata itu sendiri disaring penyuntingnya.
fn suggest_cards(sql: &str, at: usize, cards: &[&Item], engine: &str) -> Option<(usize, usize, Vec<EditorCompletionItem>)> {
    let (from, to, typed) = typing(sql, at)?;
    let look = typed.to_lowercase();
    let look: Vec<&str> = look.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let items = cards.iter().map(|c| (c, format!("{} {}", c.name, c.id))).filter(|(_, t)| {
        let t = t.to_lowercase();
        look.iter().all(|w| t.contains(w))
    }).map(|(c, t)| {
        let mut i = offer(&c.name, put_card(c.id, &c.name, engine, &sql[..from], &sql[to..]), &format!("#{}", c.id), 0);
        i.filter_text = Some(t.into());
        i
    });
    Some((from, to, items.collect()))
}

// Saran

/// Satu kata atau tanda di dalam SQL. quoted: ditulis di dalam tanda kutip, jadi pasti sebuah nama.
#[derive(Debug, PartialEq)]
struct Word {
    text: String,
    quoted: bool,
}
impl Word {
    fn is(&self, t: &str) -> bool {
        !self.quoted && self.text.eq_ignore_ascii_case(t)
    }
    fn name(&self) -> bool {
        self.quoted || self.text.starts_with(|c: char| c.is_alphabetic() || c == '_') && !has(KEYS, &self.text)
    }
}
/// Semua kata, tanpa komentar dan isi teks. Pertanyaan yang disebut ditulis sebagai nomornya: `#12`.
fn words(sql: &str) -> Vec<Word> {
    let (mut out, mut rest) = (Vec::new(), sql);
    while let Some(c) = rest.chars().next() {
        let skip = |end: &str, open: usize| rest[open..].find(end).map_or(rest.len(), |e| open + e + end.len());
        let n = if rest.starts_with("--") {
            skip("\n", 2)
        } else if rest.starts_with("/*") {
            skip("*/", 2)
        } else if rest.starts_with("{{") {
            let n = skip("}}", 2);
            if let Some(t) = rest[2..n].trim_start().strip_prefix('#') {
                out.push(Word { text: format!("#{}", &t[..t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len())]), quoted: true });
            }
            n
        } else if c == '\'' {
            skip("'", 1)
        } else if c == '"' || c == '`' {
            let n = skip(if c == '"' { "\"" } else { "`" }, 1);
            out.push(Word { text: rest[1..n].trim_end_matches(c).into(), quoted: true });
            n
        } else if c.is_alphanumeric() || c == '_' {
            let n = rest.find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '$' | '#'))).unwrap_or(rest.len());
            out.push(Word { text: rest[..n].into(), quoted: false });
            n
        } else {
            if !c.is_whitespace() {
                out.push(Word { text: c.into(), quoted: false });
            }
            c.len_utf8()
        };
        rest = &rest[n..];
    }
    out
}
/// Tabel yang disebut di dalam SQL, beserta nama pendek yang dipakai untuknya.
fn cited<'a>(all: &[Word], tables: &[&'a Table]) -> Vec<(String, &'a Table)> {
    let mut out: Vec<(String, &Table)> = Vec::new();
    for (i, w) in all.iter().enumerate() {
        let from = all[..i].iter().rev().find(|w| w.text != "." && !w.name());
        if !w.name() || !from.is_some_and(|f| f.is("from") || f.is("join") || f.is(",")) {
            continue;
        }
        let home_ = (i > 1 && all[i - 1].text == ".").then(|| &all[i - 2].text);
        let Some(t) = tables.iter().copied().find(|t| t.name.eq_ignore_ascii_case(&w.text) && home_.is_none_or(|s| t.schema.as_ref().is_some_and(|h| h.eq_ignore_ascii_case(s)))) else { continue };
        let next = all.get(i + 1 + all.get(i + 1).is_some_and(|w| w.is("as")) as usize).filter(|w| w.name());
        out.push((next.map_or(t.name.clone(), |w| w.text.clone()), t));
    }
    out
}
fn offer(label: &str, put: String, note: &str, rank: u8) -> EditorCompletionItem {
    let mut i = EditorCompletionItem::new(label.to_string());
    i.insert_text = (put != label).then(|| put.into());
    i.detail = (!note.is_empty()).then(|| note.to_lowercase().into());
    i.sort_text = Some(format!("{rank}{label}").into());
    i
}
/// Yang bisa ditulis di letak ini. at: awal kata yang sedang diketik. cards: pertanyaan yang sedang dipakai.
fn suggest(sql: &str, at: usize, b: &Book, cards: &[Cited]) -> Vec<EditorCompletionItem> {
    let before = sql.get(..at).unwrap_or(sql);
    if before.ends_with('#') || before.split('\n').fold(Mode::Plain, |m, l| paint(l, m, &mut Paint::new())) != Mode::Plain {
        return Vec::new();
    }
    let (e, all, near) = (b.source.engine.as_str(), words(sql), words(before));
    let extra = asked(&all, cards);
    let used = cited(&all, &extra.iter().chain(&b.tables).collect::<Vec<_>>());
    let fields = |t: &Table| t.fields.iter().map(|f| offer(&spoken(e, &f.name), quote(e, &f.name), &f.db_type, 0)).collect::<Vec<_>>();
    if let [.., owner, dot] = near.as_slice()
        && dot.is(".") && before.ends_with('.')
    {
        let same = |n: &str| n.eq_ignore_ascii_case(&owner.text);
        if let Some((_, t)) = used.iter().find(|(n, _)| same(n)) {
            return fields(t);
        }
        let inside: Vec<_> = b.tables.iter().filter(|t| t.schema.as_deref().is_some_and(same)).map(|t| offer(&spoken(e, &t.name), quote(e, &t.name), "", 0)).collect();
        return if inside.is_empty() { b.tables.iter().find(|t| same(&t.name)).map(fields).unwrap_or_default() } else { inside };
    }
    let mut out: Vec<EditorCompletionItem> = Vec::new();
    for i in used.iter().flat_map(|(_, t)| fields(t)) {
        if !out.iter().any(|o| o.label == i.label) {
            out.push(i);
        }
    }
    out.extend(used.iter().filter(|(n, t)| *n != t.name).map(|(n, t)| offer(n, n.clone(), &t.name, 1)));
    out.extend(extra.iter().filter(|t| !t.name.starts_with('#')).map(|t| offer(&t.name, t.name.clone(), "", 1)));
    out.extend(b.tables.iter().take(2000).map(|t| offer(&spoken(e, &t.name), full(e, t), home(t).unwrap_or(""), 1)));
    out.extend([KEYS, FIXED, TYPES].iter().flat_map(|l| l.split(' ')).map(|k| offer(k, k.into(), "", 2)));
    out
}
/// Letak dalam byte dari letak yang dihitung menurut UTF-16.
fn byte_at(s: &str, at: u32) -> usize {
    let mut left = at as usize;
    s.char_indices().find(|(_, c)| {
        let here = left == 0;
        left = left.saturating_sub(c.len_utf16());
        here
    }).map_or(s.len(), |(i, _)| i)
}

// Penyuntingnya

pub type Pen = ComponentRef<Editor>;
static SQL: EditorLanguage = EditorLanguage::new("sql").line_comment("--").block_comment("/*", "*/").tab_size(2).auto_close(&[('(', ')'), ('[', ']'), ('{', '}'), ('"', '"'), ('\'', '\''), ('`', '`')]);
/// Dikerjakan sekali saat jendelanya dibuka.
pub fn learn() {
    register_language(&SQL);
    register_highlighter("sql", || Box::new(Painter { starts: vec![(Mode::Plain, 0)], done: false }));
    let mut t = (*untracked(tokens)).clone();
    for (key, light, dark) in [("keyword", 0x3b4cb8, 0xa0b1ff), ("string", 0xa33a1e, 0xff9d88), ("number", 0x7a5200, 0xe9bb58), ("type", 0x8f3069, 0xeb9bc8), ("comment", 0x696f75, 0x939aa1), ("attribute", 0x5d6268, 0xa9b0b6)] {
        t.set_color(&format!("syntax-{key}"), AdaptiveColor::rgb(light, dark));
    }
    t.set_number("syntax-keyword-font-weight", 600.0);
    set_tokens(t);
}

fn looks() -> EditorStyles {
    let part = |f: &dyn Fn(StyleRefinement) -> StyleRefinement| Some(PartStyle(f(StyleRefinement::default()).into()));
    let mut s = EditorStyles::default();
    s.gutter = part(&|s| s.pl(p(8.0)).pr(p(8.0)));
    s.content = part(&|s| s.pl(p(0.0)));
    // Tanpa ruang lebih, kata terakhir sebelum lipatan kadang tidak tergambar di Linux.
    s.line = part(&|s| s.right(p(-16.0)));
    s.line_number = part(&|s| s.text_color(INK3));
    s.active_line_number = part(&|s| s.text_color(INK2));
    s.active_line = part(&|s| s.bg(fade(WASH, 0.7, 0.7)));
    s.selection = part(&|s| s.bg(fade(LINK, 0.24, 0.24)));
    s.caret = part(&|s| s.bg(INK));
    s.placeholder = part(&|s| s.text_color(INK3));
    s.matching_bracket = part(&|s| s.bg(fade(LINK, 0.18, 0.22)).border(p(0.0)).rounded(p(3.0)));
    s.completion_menu = part(&|s| s.bg(RAISE).text_color(INK).border(p(1.0)).border_color(LINE).rounded(p(8.0)).shadow(float()));
    s.completion_item = part(&|s| s.font_family(MONO).text_size(p(12.5)));
    s.selected_completion_item = part(&|s| s.bg(WASH).text_color(INK));
    s.completion_match = part(&|s| s.text_color(LINK));
    s.completion_detail = part(&|s| s.text_color(INK3));
    s
}

thread_local! { static TALL: Cell<f64> = const { Cell::new(232.0) }; }
const LEAST: f64 = 110.0;
/// Sekali tekan panah, setinggi satu baris SQL.
const STEP: f64 = 22.0;

/// Bagian atas halaman SQL: pilihan database, tombol jalankan, dan penyuntingnya.
pub fn pane(d: Desk) -> View {
    let sh = d.sh;
    if sh.sources.with_untracked(|s| s.is_none()) {
        spawn(sh.watch_sources());
    }
    let text = computed(move || d.sql());
    let tall = signal(TALL.get());
    let h = move || tall.get().min(window().height.0 as f64 * 0.6).max(LEAST);
    let resize = move |to: f64| {
        let to = to.min(untracked(|| window().height.0 as f64) * 0.6).max(LEAST);
        TALL.set(to);
        tall.set(to);
    };
    let from = Rc::new(Cell::new(0.0));
    let start = from.clone();
    // Kueri yang cepat tidak membuat tombolnya berkedip.
    let late = signal(false);
    effect(move || if d.busy.get() { _ = set_timeout(Duration::from_millis(180), move || late.set(true)) } else { late.set(false) });
    let first = text.with_untracked(String::is_empty);
    let write = editor().component_ref(&d.pen).language("sql").value(move || SharedString::from(text.get())).placeholder("SELECT ...").auto_focus(first).accessibility_label("SQL editor")
        .soft_wrap(true).folding(false).indent_guides(false).auto_close(!cfg!(target_os = "linux")).font_family(MONO).font_size(p(13.2)).line_height(p(21.78)).styles(looks())
        .decorations(move || text.with(|t| holes(t).into_iter().map(|(line, r)| {
            let mut mark = EditorDecoration::default();
            mark.range = EditorRange::new(EditorPosition::new(line, r.start), EditorPosition::new(line, r.end));
            mark.style = Some(StyleRefinement::default().bg(fade(KUNYIT, 0.26, 0.26)).rounded(p(4.0)).into());
            mark
        }).collect::<Vec<_>>()))
        .on_change(move |t: &SharedString| d.write(t.to_string()))
        .completion(true).completion_trigger_characters(vec![SharedString::from("."), SharedString::from("#")])
        .on_completion_request(move |e: &EditorCompletionRequest| {
            let Some(api) = d.pen.api::<EditorApi>() else { return };
            let (t, Some(b)) = (api.value(), untracked(|| d.book())) else { return api.present_completions(e.id, Vec::new(), None) };
            let at = byte_at(&t, e.query_start);
            let cards = mine(d, |all| suggest_cards(&t, at, all, &b.source.engine));
            let items = match cards {
                Some((from, to, mut items)) => {
                    // Seluruh rujukannya diganti, termasuk yang sudah diketik setelah tanda #.
                    let spot = |i: usize| api.offset_to_position(t[..i].encode_utf16().count() as u32);
                    let range = EditorRange::new(spot(from), spot(to.max(byte_at(&t, e.offset))));
                    items.iter_mut().for_each(|i| i.range = Some(range));
                    items
                }
                None => suggest(&t, at, &b, &d.used.get_untracked()),
            };
            api.present_completions(e.id, items, None);
        });
    view().flex_none().border_b(p(1.0)).border_b_color(LINE)
        .child(row().gap(p(8.0)).px(p(12.0)).py(p(9.0)).border_b(p(1.0)).border_b_color(LINE2)
            .child(view().w(p(250.0)).flex_shrink(1.0).child(dynamic(move || {
                let all: Vec<(i64, String)> = sh.sources.get().iter().flat_map(|l| l.iter()).map(|s: &Source| (s.id, s.name.clone())).collect();
                select(sh, "Database", move || d.db(), all, move |db| d.set_db(db)).h(p(34.0))
            })))
            .child(view().flex_1())
            .child(dynamic(move || if late.get() { button(Kind::Soft, "x", "Stop").on_press(move || d.stop()) } else { button(Kind::Main, "play", "Run").tooltip(hint("Ctrl+Enter")).on_press(move || d.run()) })))
        .child(view().h(move || p(h())).child(view().flex_1().min_h(p(0.0)).pt(p(4.0)).overflow_hidden().child(write.flex_1()))
            // Yang bisa ditarik setinggi 24: pitanya sendiri dan 10 di atasnya.
            .child(row().h(p(14.0)).flex_none().border(p(1.0)).border_color(fade(CARD, 0.0, 0.0)).hit_slop(EdgeInsets { top: p(10.0), ..EdgeInsets::default() }).cursor(Cursor::RowResize).claim_touches(TouchClaim::on_start()).keep_touches(true)
                .focusable(true).accessible(true).role(AccessibilityRole::Adjustable).label("Height of the SQL editor")
                .accessibility_value(move || Some(AccessibilityValue { min: Some(LEAST as f32), max: Some((window().height.0 as f64 * 0.6).max(LEAST) as f32), now: Some(h() as f32), ..AccessibilityValue::default() })).focus_visible(|s| s.bg(WASH).border_color(FOCUS))
                // Halamannya tidak ikut bergulir.
                .capture_keys(KeyCapture::Keys(["up", "down"].iter().filter_map(|k| Keystroke::parse_with(k, apple()).ok()).collect()))
                .on_key_down(move |e: &KeyEvent| match e.key.as_str() {
                    "ArrowUp" => resize(untracked(h) - STEP),
                    "ArrowDown" => resize(untracked(h) + STEP),
                    _ => {}
                })
                .on_responder_grant(move |_: &ResponderEvent| start.set(untracked(h)))
                .on_responder_move(move |e: &ResponderEvent| resize(from.get() + e.gesture.delta.y.0 as f64)))
            .child(view().absolute().right(p(3.0)).bottom(p(3.0)).pointer_events(PointerEvents::None).text_color(INK3).child(svg(nsh_core::element::ImageSrc::svg_markup(r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8" viewBox="0 0 8 8" fill="none" stroke="currentColor" stroke-width="1"><path d="M0 8 8 0M4 8l4-4"/></svg>"#)).w(p(8.0)).h(p(8.0)))))
}

/// Kerjakan dengan daftar pertanyaan yang bisa dipakai di halaman ini.
fn mine<T>(d: Desk, f: impl FnOnce(&[&Item]) -> T) -> T {
    let (db, id) = (d.db(), d.card.with(|c| c.as_ref().and_then(|c| c.id)));
    let files = d.sh.files() == Some(db);
    d.sh.library.with(|l| f(&usable(l.as_deref().map_or(&[], Vec::as_slice), db, files, id)))
}
/// Sisipkan satu pertanyaan di tempat kursornya.
fn put_in(d: Desk, id: i64, name: &str) {
    let Some(api) = d.pen.api::<EditorApi>() else { return };
    let t = api.value();
    let spot = |at: EditorPosition| byte_at(&t, api.position_to_offset(at));
    let (a, b) = api.selections().last().map_or((t.len(), t.len()), |s| (spot(s.anchor), spot(s.head)));
    let engine = untracked(|| d.book()).map_or(String::new(), |b| b.source.engine.clone());
    d.put_in(&put_card(id, name, &engine, &t[..a.min(b)], &t[a.max(b)..]));
}
/// Satu pertanyaan di panel: yang dipakai di SQL-nya, atau yang bisa disisipkan.
#[derive(Clone, PartialEq)]
struct Ref {
    id: i64,
    name: String,
    copied: Option<String>,
    gone: bool,
}
/// Daftar pertanyaan tersimpan yang bisa disisipkan ke SQL. Yang sedang dipakai ada di atas.
pub fn questions(d: Desk) -> View {
    let (q, open) = (signal(String::new()), signal(None::<i64>));
    let (seen, me) = (signal(HashMap::<i64, Cited>::new()), Owner::current());
    let look = computed(move || q.with(|q| q.trim().to_lowercase()));
    let all = computed(move || mine(d, |l| l.iter().map(|x| Ref { id: x.id, name: x.name.clone(), copied: x.copied_at.clone(), gone: false }).collect::<Vec<_>>()));
    // Pertanyaan lain yang belum punya salinan tidak tampil di sini, jadi caranya diberitahukan.
    let more = computed(move || d.sh.files() == Some(d.db()) && d.sh.library.with(|l| l.iter().flat_map(|l| l.iter()).any(|x| x.kind == "card" && x.trashed_at.is_none() && x.source_id != Some(d.db()) && x.copied_at.is_none())));
    let help = |t: &str| say(t.to_string(), 450, 13.0, 19.5).text_color(INK2);
    let how = move || more.get().then(|| help("To use a question from another database here, open it and choose \u{201c}Keep a copy on this computer\u{201d} from its menu."));
    let toggle = move |id: i64| {
        let on = open.get_untracked() != Some(id);
        open.set(on.then_some(id));
        if !on || d.used.with_untracked(|u| u.iter().any(|c| c.id == id && c.cols.is_some())) {
            return;
        }
        let ask = json!({ "ask": { "native": { "db": untracked(|| d.db()), "sql": format!("{{{{#{id}}}}}") } } });
        d.work(async move {
            let got = match post::<Value>("/api/check", ask).await {
                Ok(v) => serde_json::from_value(v["cards"][0].clone()).unwrap_or_default(),
                Err(e) => Cited { id, error: Some(e.message), ..Cited::default() },
            };
            if me.is_live() {
                seen.update(|m| _ = m.insert(id, got));
            }
        });
    };
    let bad = |t: String| view().flex_row().items_start().gap(p(7.0)).px(p(10.0)).py(p(5.0)).text_color(WARN).child(view().pt(p(3.0)).child(icon("alert", 13.0))).child(say(t, 450, 13.0, 19.5).flex_1());
    let one = move |c: &Ref, engine: &str| {
        let id = c.id;
        if c.gone {
            return bad(format!("Question #{id} no longer exists."));
        }
        let (on, over, name, put) = (open.get() == Some(id), signal(false), c.name.clone(), c.name.clone());
        let more = d.used.with(|u| u.iter().find(|u| u.id == id && (u.cols.is_some() || u.error.is_some())).cloned()).or_else(|| seen.with(|m| m.get(&id).cloned()));
        view().child(row().on_mouse_enter(move |_: &MouseEvent| over.set(true)).on_mouse_leave(move |_: &MouseEvent| over.set(false))
            .child(row().flex_1().min_w(p(0.0)).min_h(p(30.0)).px(p(10.0)).py(p(4.0)).gap(p(7.0)).rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.clone()).on_press(move || toggle(id))
                .child(icon(if on { "chevDown" } else { "chevRight" }, 13.0).text_color(INK3))
                .child(view().flex_1().min_w(p(0.0)).child(say(name, 550, 13.0, 19.5)).when_some(c.copied.as_deref(), |v, at| v.child(say(format!("Copied {}", ago(at)), 450, 12.0, 18.0).text_color(INK3))))
                .child(say(format!("#{id}"), 450, 12.0, 18.0).text_color(INK3).flex_none()))
            .child(insert("Insert into the SQL", move || on || over.get(), move || put_in(d, id, &put))))
            .when(on, |v| v.child(view().pl(p(17.0)).pb(p(5.0)).children(more.as_ref().and_then(|m| m.error.clone()).map(bad))
                .children(more.iter().flat_map(|m| m.cols.iter().flatten()).map(|k| {
                    let put = quote(engine, &k.name);
                    let tip = if k.label.is_empty() || k.label == k.name { "Click to insert".into() } else { format!("{}. Click to insert", k.label) };
                    leaf(mark(k.semantic.as_deref(), &k.ty), &k.name, String::new(), move || d.put_in(&put)).tooltip(hint(&tip))
                }).collect::<Vec<_>>())
                .child(row().min_h(p(28.0)).px(p(10.0)).gap(p(7.0)).rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label("Open this question").on_press(move || d.sh.go(Page::card(id)))
                    .child(icon("expand", 13.0).text_color(INK3)).child(say("Open this question", 450, 13.0, 19.5)))))
    };
    let title = |t: &str| say(t.to_string(), 650, 12.0, 18.0).text_color(INK2).px(p(10.0)).pt(p(8.0)).pb(p(4.0));
    let none = computed(move || all.with(Vec::is_empty) && d.used.with(|u| u.is_empty()));
    view().flex_1().min_h(p(0.0)).child(dynamic(move || if none.get() {
        view().p(p(17.0)).gap(p(8.0)).child(help("No saved questions on this database yet.")).child(help("Save a question first. Its result can then be used here like a table.")).children(how())
    } else {
        view().flex_1().min_h(p(0.0))
            .child(row().h(p(43.0)).flex_none().px(p(14.0)).gap(p(9.0)).border_b(p(1.0)).border_b_color(LINE2).text_color(INK3).child(icon("search", 16.0)).child(line(q, "Search saved questions", false)))
            .child(scroll().flex_1().child(dynamic(move || {
                let (w, engine) = (look.get(), d.book.with(|b| b.as_ref().map_or(String::new(), |b| b.source.engine.clone())));
                let hit = |name: &str| name.to_lowercase().contains(&w);
                let used = d.used.get();
                let top: Vec<View> = used.iter().filter(|c| if c.gone { w.is_empty() } else { hit(&c.name) }).map(|c| one(&Ref { id: c.id, name: c.name.clone(), copied: c.copied_at.clone(), gone: c.gone }, &engine)).collect();
                let rest: Vec<View> = all.with(|l| l.iter().filter(|c| hit(&c.name) && !used.iter().any(|u| u.id == c.id)).take(300).map(|c| one(c, &engine)).collect());
                let (split, empty) = (!top.is_empty() && !rest.is_empty(), top.is_empty() && rest.is_empty());
                view().p(p(5.0)).when(!top.is_empty(), |v| v.child(title("Used in this SQL")).children(top)).when(split, |v| v.child(title("Other questions"))).children(rest)
                    .when(empty, |v| v.child(help("No matching questions.").p(p(12.0)))).children(how().map(|t| t.p(p(12.0))))
            })))
    }))
}

/// Daftar tabel dan kolom yang bisa diklik untuk disisipkan.
pub fn tree(d: Desk) -> View {
    let (q, open) = (signal(String::new()), signal(None::<i64>));
    let look = computed(move || q.with(|q| q.trim().to_lowercase()));
    view().flex_1().min_h(p(0.0))
        .child(row().h(p(43.0)).flex_none().px(p(14.0)).gap(p(9.0)).border_b(p(1.0)).border_b_color(LINE2).text_color(INK3).child(icon("search", 16.0)).child(line(q, "Search tables or columns", false)))
        .child(scroll().flex_1().child(dynamic(move || {
            let Some(b) = d.book.get() else { return loading() };
            let (w, open_) = (look.get(), open.get());
            let hit = |s: &str| s.to_lowercase().contains(&w);
            let found: Vec<&Table> = b.tables.iter().filter(|t| w.is_empty() || hit(&t.name) || hit(&t.label) || t.fields.iter().any(|f| hit(&f.name))).collect();
            if found.is_empty() {
                return view().p(p(17.0)).child(say(if w.is_empty() { "This database has no tables yet." } else { "No matching tables or columns." }, 450, 13.0, 19.5).text_color(INK2));
            }
            let few = found.len() < 20;
            view().p(p(5.0)).children(found.into_iter().take(300).map(|t| {
                // Tabel yang ditemukan lewat kolomnya langsung terbuka.
                let on = open_ == Some(t.id) || !w.is_empty() && !hit(&t.name) && few;
                table(d, &b.source.engine, t, on, open)
            }))
        })))
}
/// Tombol sisip di ujung baris. Terlihat saat barisnya ditunjuk atau dibuka, dan saat tombolnya dipilih dengan Tab. Selama tersembunyi, sentuhan di sana tidak menyisipkan apa-apa.
fn insert(name: &'static str, seen: impl Fn() -> bool + 'static, go: impl Fn() + 'static) -> View {
    let seen = computed(seen);
    view().flex_none().soft().opacity(move || if seen.get() { 1.0f32 } else { 0.0 }).pointer_events(move || if seen.get() { PointerEvents::Auto } else { PointerEvents::None }).focus_within(|s| s.opacity(1.0)).child(tool(name, 26.0, icon("plus", 13.0)).on_press(go))
}
fn leaf(sign: &str, name: &str, note: String, go: impl Fn() + 'static) -> View {
    row().min_h(p(28.0)).px(p(10.0)).gap(p(7.0)).rounded(p(8.0)).cursor_pointer().soft().hover(|s| s.bg(WASH)).focusable(true).accessible(true).role(AccessibilityRole::Button).label(name.to_string()).on_press(go)
        .child(icon(sign, 13.0).text_color(INK3)).child(say(name.to_string(), 550, 12.0, 18.0).font_family(MONO).truncate().flex_1()).child(say(note, 450, 12.0, 18.0).text_color(INK3).truncate().flex_none().max_w(p(120.0)))
}
fn table(d: Desk, engine: &str, t: &Table, on: bool, open: Signal<Option<i64>>) -> View {
    let (id, put, over) = (t.id, full(engine, t), signal(false));
    let count = t.row_count.map_or(String::new(), |n| num(n as f64, 0, 0));
    view()
        .child(row().on_mouse_enter(move |_: &MouseEvent| over.set(true)).on_mouse_leave(move |_: &MouseEvent| over.set(false))
            .child(leaf(if on { "chevDown" } else { "chevRight" }, &t.name, count, move || open.set((!on).then_some(id))).flex_1().min_w(p(0.0)))
            .child(insert("Insert table name", move || on || over.get(), move || d.put_in(&put))))
        .when(on, |v| v.child(view().pl(p(17.0)).pb(p(5.0)).children(t.fields.iter().map(|f| {
            let put = quote(engine, &f.name);
            leaf(mark(f.semantic.as_deref(), &f.ty), &f.name, f.db_type.to_lowercase(), move || d.put_in(&put)).tooltip(hint("Click to insert"))
        }))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Field, Schema};
    use EditorToken::{Attr, Built, Comment, Keyword, Number, String as Quoted};

    fn colors(sql: &str) -> Vec<(&str, EditorToken)> {
        let mut out = Paint::new();
        paint(sql, Mode::Plain, &mut out);
        out.into_iter().map(|(r, k)| (&sql[r], k)).collect()
    }
    fn book(engine: &str) -> Book {
        let f = |id: i64, name: &str| Field { id, name: name.into(), db_type: "VARCHAR".into(), ..Field::default() };
        let t = |id: i64, name: &str, schema: Option<&str>, fields: Vec<Field>| Table { id, name: name.into(), label: name.into(), schema: schema.map(String::from), fields, ..Table::default() };
        Book::new(Schema { source: Source { engine: engine.into(), ..Source::default() }, copies: Vec::new(), tables: vec![t(1, "orders", Some("public"), vec![f(1, "city"), f(2, "Total Paid")]), t(2, "staff", Some("hr"), vec![f(3, "name")])] })
    }
    fn labels(sql: &str, b: &Book) -> Vec<String> {
        suggest(sql, sql.len(), b, &[]).iter().map(|i| i.label.to_string()).collect()
    }

    #[test]
    fn names_are_quoted_only_when_they_must_be() {
        let q = |e: &str, n: &str| quote(e, n);
        assert_eq!([q("duckdb", "Total"), q("duckdb", "2024"), q("duckdb", "order"), q("duckdb", "Total Paid")], ["Total", "\"2024\"", "\"order\"", "\"Total Paid\""]);
        assert_eq!([q("postgres", "Total"), q("postgres", "total")], ["\"Total\"", "total"]);
        assert_eq!([q("oracle", "ORDERS"), q("oracle", "Orders"), q("oracle", "LEVEL")], ["orders", "\"Orders\"", "\"LEVEL\""]);
        assert_eq!([q("mysql", "a`b"), q("mysql", "key"), q("mysql", "city")], ["`a``b`", "`key`", "city"]);
    }

    #[test]
    fn sql_is_colored_by_what_each_part_means() {
        assert_eq!(colors("select City, 'it''s' as x -- 'no"), [("select", Keyword), (",", Attr), ("'", Quoted), ("it'", Quoted), ("'", Quoted), ("s'", Quoted), ("as", Keyword), ("-- 'no", Comment)]);
        assert_eq!(colors("CAST(1.5 AS int) = null"), [("CAST", Keyword), ("(", Attr), ("1.5", Number), ("AS", Keyword), ("int", Built), (")", Attr), ("=", Attr), ("null", Number)]);
        // Nama di dalam tanda kutip dan variabel tidak ikut diwarnai.
        assert_eq!(colors("\"select\" {{from}}"), []);
        let mut out = Paint::new();
        assert_eq!(paint("/* a", Mode::Plain, &mut out), Mode::Comment);
        assert_eq!(paint("b */ x", Mode::Comment, &mut out), Mode::Plain);
        assert_eq!(paint("'open", Mode::Plain, &mut out), Mode::Quote('\''));
    }

    #[test]
    fn variables_are_found_where_they_stand() {
        assert_eq!(holes("a {{x}}\n\u{1f600}{{y}} {{ {{z}} {{"), [(0, 2..7), (1, 2..7), (1, 11..16)]);
    }

    #[test]
    fn suggestions_follow_the_place_in_the_sql() {
        let b = book("duckdb");
        assert_eq!(labels("SELECT * FROM orders o WHERE o.", &b), ["city", "Total Paid"]);
        assert_eq!(labels("SELECT * FROM hr.", &b), ["staff"]);
        assert_eq!(labels("SELECT * FROM hr.staff AS s, orders WHERE staff.", &b), ["name"]);
        let all = labels("SELECT  FROM orders AS o", &b);
        assert!(all.starts_with(&["city".into(), "Total Paid".into(), "o".into(), "orders".into(), "staff".into()]) && all.contains(&"SELECT".into()));
        for quiet in ["SELECT 'fr", "-- fr", "SELECT {{na", "SELECT \"fr", "SELECT 1."] {
            assert_eq!(labels(quiet, &b), Vec::<String>::new(), "{quiet}");
        }
        let put = |sql: &str| suggest(sql, sql.len(), &b, &[]).iter().filter_map(|i| i.insert_text.clone()).map(|t| t.to_string()).collect::<Vec<_>>();
        assert_eq!(put("SELECT  FROM orders"), ["\"Total Paid\"", "hr.staff"]);
    }

    fn card(id: i64, name: &str) -> Item {
        Item { kind: "card".into(), id, name: name.into(), source_id: Some(1), ..Item::default() }
    }

    #[test]
    fn a_question_is_written_with_a_name_the_database_accepts() {
        let put = |name: &str, before: &str, after: &str| put_card(12, name, "duckdb", before, after);
        assert_eq!(put("Omzet per Cabang (2024)", "", " \n"), "SELECT *\nFROM {{#12-omzet-per-cabang-2024}} AS omzet_per_cabang_2024");
        assert_eq!(put("Omzet", "SELECT * FROM omzet JOIN ", " ON 1 = 1"), "{{#12-omzet}} AS omzet_2");
        assert_eq!(put("Omzet", "WITH a AS ", ""), "{{#12-omzet}}");
        assert_eq!(put("Omzet", "SELECT * FROM x WHERE id IN (", ")"), "{{#12-omzet}}");
        // Nama yang tidak boleh dipakai, atau bukan huruf biasa, diganti nomornya.
        for (name, want) in [("Order", "{{#12-order}} AS q12"), ("2024 sales", "{{#12-2024-sales}} AS q12"), ("\u{58f2}\u{4e0a}", "{{#12-\u{58f2}\u{4e0a}}} AS q12"), ("!!", "{{#12}} AS q12"), ("Current user", "{{#12-current-user}} AS q12")] {
            assert_eq!(put(name, "SELECT * FROM ", ""), want);
        }
        assert_eq!(put_card(12, "Omzet", "oracle", "SELECT * FROM ", ""), "{{#12-omzet}} omzet");
        assert_eq!([slug("satu dua tiga empat lima", '_', 12), slug("abcdefgh", '_', 4)], ["satu_dua", "abcd"]);
    }

    #[test]
    fn a_question_is_offered_after_its_mark() {
        let (a, b) = (card(5, "Omzet per cabang"), card(12, "Biaya per cabang"));
        let all = [&a, &b];
        let get = |sql: &str, at: usize| suggest_cards(sql, at, &all, "duckdb").map(|(from, to, l)| (from, to, l.iter().map(|i| (i.label.to_string(), i.insert_text.clone().unwrap().to_string())).collect::<Vec<_>>()));
        let sql = "SELECT * FROM {{#}} x";
        let (from, to, items) = get(sql, 17).unwrap();
        assert_eq!((&sql[from..to], items.len()), ("{{#}}", 2));
        assert_eq!(items[0], ("Omzet per cabang".into(), "{{#5-omzet-per-cabang}} AS omzet_per_cabang".into()));
        // Kata sebelumnya ikut menyaring, dan nomornya juga bisa dicari.
        let sql = "SELECT * FROM {{ #cabang om";
        assert_eq!(get(sql, 25).map(|x| (&sql[x.0..x.1], x.2.len())), Some(("{{ #cabang ", 2)));
        assert_eq!(get("{{#omzet ", 9).map(|x| x.2.len()), Some(1));
        assert_eq!(get("{{#12 ", 6).map(|x| x.2[0].0.clone()), Some("Biaya per cabang".into()));
        for quiet in ["{{#5}} ", "{{name", "a # b", "{{#5\n"] {
            assert!(get(quiet, quiet.len()).is_none(), "{quiet}");
        }
        assert!(suggest("SELECT a#", 9, &book("duckdb"), &[]).is_empty());
    }

    #[test]
    fn columns_of_a_used_question_are_offered() {
        let b = book("duckdb");
        let col = |n: &str| crate::data::Col { name: n.into(), ty: "int".into(), ..Default::default() };
        let used = [Cited { id: 12, cols: Some(vec![col("total"), col("Total Paid")]), ..Cited::default() }];
        let get = |sql: &str, at: &str| suggest(sql, sql.find(at).unwrap() + at.len(), &b, &used).iter().map(|i| i.label.to_string()).collect::<Vec<_>>();
        assert_eq!(get("SELECT o. FROM {{#12-omzet}} AS o", "o."), ["total", "Total Paid"]);
        assert_eq!(get("WITH a AS MATERIALIZED {{ #12 }} SELECT a. FROM a", "SELECT a."), ["total", "Total Paid"]);
        assert_eq!(get("WITH a AS {{#12}} SELECT z. FROM a z", "z."), ["total", "Total Paid"]);
        let all = get("WITH a AS {{#12}} SELECT  FROM {{#12}}", "SELECT ");
        assert_eq!(all[..3], ["total", "Total Paid", "a"]);
        assert!(!all.iter().any(|l| l.starts_with('#')));
    }

    #[test]
    fn only_questions_the_database_can_read_are_listed() {
        let mut far = card(2, "Far");
        far.source_id = Some(9);
        let mut copied = card(3, "Copied");
        (copied.source_id, copied.copied_at) = (Some(9), Some("2024-01-01 00:00:00".into()));
        let mut gone = card(4, "Gone");
        gone.trashed_at = Some("x".into());
        let all = [card(1, "Mine"), far, copied, gone];
        let ids = |files, except| usable(&all, 1, files, except).iter().map(|x| x.id).collect::<Vec<_>>();
        assert_eq!((ids(false, None), ids(true, None), ids(true, Some(1))), (vec![1], vec![3, 1], vec![3]));
    }

    #[test]
    fn places_are_counted_the_way_the_editor_counts_them() {
        assert_eq!([byte_at("a\u{1f600}b", 0), byte_at("a\u{1f600}b", 1), byte_at("a\u{1f600}b", 3), byte_at("a\u{1f600}b", 9)], [0, 1, 5, 6]);
    }
}
