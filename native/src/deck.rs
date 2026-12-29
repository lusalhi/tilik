//! Isi satu presentasi: slide, elemennya, dan template yang dipakai. Belum menyentuh layar, supaya hitungannya bisa diuji.
use crate::data::Picked;
use crate::hue::{Look, Theme};
use crate::kinds;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::rc::Rc;

/// Ukuran slide. Satu satuan sama dengan satu poin di PowerPoint.
pub const W: f64 = 960.0;
pub const H: f64 = 540.0;
/// Jarak isi dari tepi slide.
pub const EDGE: f64 = 48.0;

fn plain<X: Default + PartialEq>(v: &X) -> bool {
    *v == X::default()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum T {
    #[default]
    Text,
    Box,
    Pic,
    Chart,
    /// Tempat kosong untuk grafik, tabel, atau gambar.
    Hole,
    /// Hiasan bawaan jenis slidenya.
    Art,
}

/// Angka yang mengikuti datanya: kartunya, angka yang mana, dan cara menulisnya.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    pub card: i64,
    #[serde(skip_serializing_if = "plain")]
    pub what: String,
    #[serde(skip_serializing_if = "plain")]
    pub how: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Run {
    Word(String),
    /// `s`: tulisannya saat angka ini dipasang. Dipakai selama datanya belum terbaca.
    Live { live: Link, s: String, #[serde(flatten)] look: Flair },
    /// Tulisan biasa dengan gaya sendiri.
    Part { w: String, #[serde(flatten)] look: Flair },
}
impl Run {
    pub fn word(s: &str) -> Run {
        Run::Word(s.into())
    }
    pub fn part(s: &str, look: Flair) -> Run {
        if look == Flair::default() { Run::word(s) } else { Run::Part { w: s.into(), look } }
    }
    pub fn live(live: Link, s: impl Into<String>) -> Run {
        Run::Live { live, s: s.into(), look: Flair::default() }
    }
    /// Tulisannya, seperti yang terakhir dicatat.
    pub fn text(&self) -> &str {
        match self {
            Run::Word(s) | Run::Live { s, .. } | Run::Part { w: s, .. } => s,
        }
    }
    pub fn look(&self) -> Flair {
        match self {
            Run::Word(_) => Flair::default(),
            Run::Live { look, .. } | Run::Part { look, .. } => look.clone(),
        }
    }
    pub fn dressed(self, look: Flair) -> Run {
        match self {
            Run::Word(w) | Run::Part { w, .. } => Run::part(&w, look),
            Run::Live { live, s, .. } => Run::Live { live, s, look },
        }
    }
}

/// Gaya sebagian tulisan, yang berbeda dari gaya elemennya.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flair {
    /// Tebal atau tidak. Kosong: mengikuti elemennya.
    #[serde(skip_serializing_if = "plain")]
    pub b: Option<bool>,
    #[serde(skip_serializing_if = "plain")]
    pub i: bool,
    #[serde(skip_serializing_if = "plain")]
    pub u: bool,
    #[serde(skip_serializing_if = "plain")]
    pub c: String,
}

/// Tanda di depan sebuah paragraf.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sign {
    #[default]
    None,
    Dot,
    Num,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Par {
    #[serde(skip_serializing_if = "plain")]
    pub k: Sign,
    /// Tingkatnya. 0 yang paling luar.
    #[serde(skip_serializing_if = "plain")]
    pub lv: u8,
}
impl Par {
    /// Tingkat terdalam. PowerPoint juga mengenal lima tingkat di jenis slidenya.
    pub const DEEP: u8 = 4;
    pub fn sign(self, k: Sign) -> Par {
        if k == Sign::None { Par::default() } else { Par { k, ..self } }
    }
    /// Lebih dalam atau lebih luar. Hanya untuk yang bertanda.
    pub fn step(self, by: i8) -> Par {
        if self.k == Sign::None { self } else { Par { lv: self.lv.saturating_add_signed(by).min(Par::DEEP), ..self } }
    }
}
/// Yang tertulis di depan tiap paragraf. lines: isi paragrafnya. Yang kosong tidak ikut dihitung, seperti di PowerPoint.
pub fn labels<'a>(pars: &[Par], lines: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen = [0usize; Par::DEEP as usize + 1];
    lines.enumerate().map(|(i, line)| {
        let Par { k, lv } = pars.get(i).copied().unwrap_or_default();
        let lv = lv.min(Par::DEEP) as usize;
        if k != Sign::Num {
            seen[lv..].fill(0);
            return if k == Sign::Dot { "\u{2022}".into() } else { String::new() };
        }
        seen[lv + 1..].fill(0);
        let n = seen[lv] + 1;
        if !line.is_empty() {
            seen[lv] = n;
        }
        match lv % 3 {
            0 => format!("{n}."),
            1 => format!("{}.", letters(n)),
            _ => format!("{}.", roman(n)),
        }
    }).collect()
}
fn letters(n: usize) -> String {
    // Setelah z, PowerPoint mengulang hurufnya: aa, bb, cc.
    let c = (b'a' + ((n - 1) % 26) as u8) as char;
    c.to_string().repeat((n - 1) / 26 + 1)
}
fn roman(mut n: usize) -> String {
    let mut out = String::new();
    for (v, s) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
        while n >= v {
            out += s;
            n -= v;
        }
    }
    out
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct El {
    pub id: String,
    pub t: T,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Warnanya. Kosong: warna tulisan biasa, atau warna utama untuk bentuk dan grafik.
    #[serde(skip_serializing_if = "plain")]
    pub c: String,
    /// Seberapa pekat, dalam persen. Kosong: penuh.
    #[serde(skip_serializing_if = "plain")]
    pub o: Option<u8>,
    #[serde(skip_serializing_if = "plain")]
    pub shadow: bool,

    // Tulisan.
    #[serde(skip_serializing_if = "plain")]
    pub runs: Vec<Run>,
    /// Tanda tiap paragrafnya, dari yang pertama. Yang tidak disebut tidak bertanda.
    #[serde(skip_serializing_if = "plain")]
    pub li: Vec<Par>,
    /// Ukuran huruf.
    #[serde(skip_serializing_if = "plain")]
    pub s: f64,
    /// Memakai huruf judul dari template.
    #[serde(skip_serializing_if = "plain")]
    pub f: bool,
    /// Tebal huruf. Kosong: 500, atau tebal huruf judulnya.
    #[serde(skip_serializing_if = "plain")]
    pub b: u16,
    /// Rata: kosong untuk kiri, "mid" untuk tengah, "end" untuk kanan.
    #[serde(skip_serializing_if = "plain")]
    pub a: String,
    /// Masih kosong. `hint` tampil samar sebagai petunjuk, dan tidak ikut saat presentasi atau ekspor.
    #[serde(skip_serializing_if = "plain")]
    pub ph: bool,
    #[serde(skip_serializing_if = "plain")]
    pub hint: String,
    /// Tempat untuk sebuah angka.
    #[serde(skip_serializing_if = "plain")]
    pub num: bool,
    /// Tempat angka dan namanya saling terhubung lewat nomor yang sama.
    #[serde(skip_serializing_if = "plain")]
    pub tag: u8,

    // Grafik, gambar, dan bentuk.
    #[serde(skip_serializing_if = "plain")]
    pub card: Option<i64>,
    /// Tampilan yang berbeda dari kartunya.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub viz: Value,
    #[serde(skip_serializing_if = "plain")]
    pub pic: Option<i64>,
    /// Ukuran asli gambarnya, supaya bisa dipotong tanpa menunggu gambarnya terbaca.
    #[serde(skip_serializing_if = "plain")]
    pub pw: f64,
    #[serde(skip_serializing_if = "plain")]
    pub tall: f64,
    #[serde(skip_serializing_if = "plain")]
    pub alt: String,
    /// Isi yang ditunggu tempat kosong: "chart", "table", atau "picture".
    #[serde(skip_serializing_if = "plain")]
    pub want: String,
    #[serde(skip_serializing_if = "plain")]
    pub art: String,
    /// Bentuk: kosong untuk kotak, atau "circle", "pill", "half", "quarter", "leaf", "line".
    #[serde(skip_serializing_if = "plain")]
    pub form: String,
    /// Lengkung sudut kotak dan gambar.
    #[serde(skip_serializing_if = "plain")]
    pub r: f64,

    /// Bagian dari jenis slidenya, bukan buatan pengguna. Dilepas saat jenisnya diganti.
    #[serde(skip_serializing_if = "plain")]
    pub kit: bool,
    /// Bagian jenis slide yang sudah diubah pengguna, jadi tidak ikut dilepas.
    #[serde(skip_serializing_if = "plain")]
    pub mine: bool,
    /// Nama kelompoknya. Yang sekelompok dipilih dan digeser bersama.
    #[serde(skip_serializing_if = "plain")]
    pub g: String,
    /// Di template: ikut tampil di slide, tapi terkunci.
    #[serde(skip_serializing_if = "plain")]
    pub fix: bool,
    /// Yang tampil di semua slide: juga di slide pembuka, dan di bawah isi slidenya.
    #[serde(skip_serializing_if = "plain")]
    pub cover: bool,
    #[serde(skip_serializing_if = "plain")]
    pub under: bool,
}
impl El {
    /// Masih kosong, jadi hanya tampil di editor.
    pub fn blank(&self) -> bool {
        self.ph || self.t == T::Hole
    }
    /// Salinan buatan pengguna: berdiri sendiri, lepas dari jenis slidenya dan dari nama angkanya.
    pub fn twin(self, x: f64, y: f64) -> El {
        El { x, y, tag: 0, kit: false, mine: false, ..self }
    }
    /// Isinya angka saja.
    fn number(&self) -> bool {
        matches!(self.runs.as_slice(), [Run::Live { .. }])
    }
    /// Tanda semua paragrafnya, sebanyak paragrafnya.
    pub fn pars(&self) -> Vec<Par> {
        let n = 1 + self.runs.iter().map(|r| r.text().matches('\n').count()).sum::<usize>();
        (0..n).map(|i| self.li.get(i).copied().unwrap_or_default()).collect()
    }
    /// Ubah tanda semua paragrafnya.
    pub fn mark(&mut self, f: impl Fn(Par) -> Par) {
        self.li = trim(self.pars().into_iter().map(f).collect());
    }
    /// Isi tulisannya. Tanda di tempat kosong menjadi tanda semua paragraf yang mengisinya.
    pub fn fill(&mut self, runs: Vec<Run>) {
        let first = self.li.first().copied().filter(|_| self.ph).unwrap_or_default();
        (self.ph, self.runs) = (false, runs);
        if first != Par::default() {
            self.mark(|_| first);
        }
    }
    /// Gaya tiap bagian yang terlihat.
    fn looks(&self) -> impl Iterator<Item = Flair> {
        self.runs.iter().filter(|r| !r.text().trim().is_empty()).map(Run::look)
    }
    fn all(&self, or: bool, f: impl Fn(&Flair) -> bool) -> bool {
        let mut any = false;
        let all = self.looks().all(|l| {
            any = true;
            f(&l)
        });
        if any { all } else { or }
    }
    pub fn bold(&self) -> bool {
        self.all(self.b >= 600, |l| l.b.unwrap_or(self.b >= 600))
    }
    pub fn slant(&self) -> bool {
        self.all(false, |l| l.i)
    }
    pub fn line(&self) -> bool {
        self.all(false, |l| l.u)
    }
    /// Warna semua tulisannya. Kosong: berbeda-beda.
    pub fn tone(&self) -> String {
        let own = if self.c.is_empty() { "ink" } else { &self.c };
        let mut all: Vec<String> = self.looks().map(|l| if l.c.is_empty() { own.into() } else { l.c }).collect();
        all.dedup();
        match &all[..] {
            [] => own.into(),
            [one] => one.clone(),
            _ => String::new(),
        }
    }
    /// Tanda semua paragrafnya. Kosong: berbeda-beda.
    pub fn sign(&self) -> Option<Sign> {
        let all = self.pars();
        all.iter().all(|p| p.k == all[0].k).then(|| all[0].k)
    }
    /// Ubah gaya semua tulisannya.
    pub fn wear(&mut self, f: impl Fn(&mut Flair)) {
        self.runs = std::mem::take(&mut self.runs).into_iter().map(|r| {
            let mut look = r.look();
            f(&mut look);
            r.dressed(look)
        }).collect();
    }
    pub fn table(&self) -> bool {
        self.t == T::Chart && matches!(self.viz["type"].as_str(), Some("table" | "pivot"))
    }
    pub fn solid(&self) -> f64 {
        self.o.map_or(1.0, |o| o.min(100) as f64 / 100.0)
    }
    /// Lengkung tiap sudut bentuknya: kiri atas, kanan atas, kanan bawah, kiri bawah. Tiap sudut punya lengkung mendatar dan tegak.
    pub fn corners(&self) -> [(f64, f64); 4] {
        let (w, h) = (self.w, self.h);
        let none = (0.0, 0.0);
        match self.form.as_str() {
            "circle" => [(w / 2.0, h / 2.0); 4],
            "half" => [(w / 2.0, h), (w / 2.0, h), none, none],
            "quarter" => [(w, h), none, none, none],
            "leaf" => [none, (w, h), none, (w, h)],
            "pill" | "line" => [(w.min(h) / 2.0, w.min(h) / 2.0); 4],
            _ => {
                let r = self.r.min(w / 2.0).min(h / 2.0).max(0.0);
                [(r, r); 4]
            }
        }
    }
    fn covers(&self, x: f64, y: f64) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Slide {
    pub id: String,
    /// Pengenal jenis slidenya.
    pub kind: String,
    pub back: String,
    pub els: Vec<El>,
    #[serde(skip_serializing_if = "plain")]
    pub notes: String,
    #[serde(skip_serializing_if = "plain")]
    pub picked: Picked,
    /// Gambar dari template tidak ditampilkan di slide ini.
    #[serde(skip_serializing_if = "plain")]
    pub bare: bool,
}

/// Satu jenis slide di sebuah template.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kind {
    pub id: String,
    pub name: String,
    pub back: String,
    pub els: Vec<El>,
}

/// Isi sebuah template buatan sendiri.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub look: Look,
    pub kinds: Vec<Kind>,
    /// Gambar dan bentuk di semua jenis slide.
    pub every: Vec<El>,
    #[serde(skip_serializing_if = "plain")]
    pub seq: u32,
}
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub body: Style,
}

/// Template yang dipakai: bawaan menurut namanya, atau buatan sendiri menurut nomornya.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Worn {
    Own(i64),
    Tilik(String),
}
impl Default for Worn {
    fn default() -> Worn {
        Worn::Tilik("nila".into())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deck {
    pub template: Worn,
    /// Salinan template buatan sendiri, supaya slidenya tetap sama walau templatenya dihapus.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<Style>,
    #[serde(skip_serializing_if = "plain")]
    pub params: Vec<Value>,
    /// Kolom yang disaring di tiap kartu, menurut nomor kartu lalu nama filternya.
    #[serde(skip_serializing_if = "plain")]
    pub maps: BTreeMap<String, Value>,
    pub slides: Vec<Slide>,
    #[serde(skip_serializing_if = "plain")]
    pub every: Vec<El>,
    /// Nomor terakhir yang dipakai untuk pengenal.
    pub seq: u32,
    /// Awalan pengenal buatan halaman ini, dari mesinnya. Dua orang yang menambah elemen bersamaan tidak boleh mendapat pengenal yang sama.
    #[serde(skip)]
    pub mark: String,
}

/// Template yang siap dipakai.
#[derive(Clone, Debug, PartialEq)]
pub struct Dress {
    pub worn: Worn,
    pub name: String,
    pub theme: Theme,
    pub kinds: Rc<Vec<Kind>>,
    pub every: Vec<El>,
}
impl Dress {
    pub fn tilik(id: &str) -> Dress {
        let theme = kinds::theme(id).or_else(|| kinds::theme("nila")).expect("Nila selalu ada");
        Dress { worn: Worn::Tilik(id.into()), name: kinds::theme_name(id).into(), theme, kinds: Rc::new(kinds::kinds()), every: Vec::new() }
    }
    pub fn own(id: i64, name: &str, s: &Style) -> Dress {
        Dress { worn: Worn::Own(id), name: name.into(), theme: Theme::of(&s.look), kinds: Rc::new(s.kinds.clone()), every: s.every.clone() }
    }
    pub fn kind(&self, id: &str) -> Option<&Kind> {
        self.kinds.iter().find(|k| k.id == id)
    }
    /// Jenis slide baru setelah jenis ini: jenis yang sama, kecuali setelah pembuka.
    pub fn after(&self, id: &str) -> Option<&Kind> {
        let inner = || self.kinds.iter().filter(|k| !opens(&k.id));
        self.kind(id).filter(|k| !opens(&k.id)).or_else(|| inner().find(|k| k.els.iter().any(|e| e.t == T::Hole))).or_else(|| inner().next()).or(self.kinds.first())
    }
    /// Gambar dan bentuk dari template untuk satu slide. Tidak bisa dipilih di slidenya.
    pub fn fixed(&self, s: &Slide) -> Vec<&El> {
        if s.bare {
            return Vec::new();
        }
        let own = self.kind(&s.kind).into_iter().flat_map(|k| k.els.iter().filter(|e| e.fix));
        self.every.iter().filter(|e| e.cover || !opens(&s.kind)).chain(own).collect()
    }
}
/// Slide pembuka tidak ikut memakai yang tampil di semua slide, kecuali diminta.
pub fn opens(kind: &str) -> bool {
    kind == "Cover"
}

/// Asal sebuah elemen di layar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum From {
    /// Milik slide ini.
    Slide,
    /// Tampil di semua slide.
    Every,
    /// Milik template, terkunci.
    Template,
}
pub struct Layer<'a> {
    pub from: From,
    pub el: &'a El,
    /// Warna yang ada di bawahnya.
    pub below: &'a str,
}
/// Semua yang tampil di sebuah slide, dari yang paling bawah.
pub fn layers<'a>(d: &'a Dress, every: &'a [El], s: &'a Slide) -> Vec<Layer<'a>> {
    let fixed = d.fixed(s);
    let shared: Vec<&El> = every.iter().filter(|e| e.cover || !opens(&s.kind)).collect();
    let mut all: Vec<(From, &El)> = Vec::new();
    for under in [true, false] {
        if !under {
            all.extend(s.els.iter().map(|e| (From::Slide, e)));
        }
        all.extend(fixed.iter().filter(|e| e.under == under).map(|e| (From::Template, *e)));
        all.extend(shared.iter().filter(|e| e.under == under).map(|e| (From::Every, *e)));
    }
    stack(&s.back, all)
}
fn stack<'a>(back: &'a str, all: Vec<(From, &'a El)>) -> Vec<Layer<'a>> {
    let back = if back.is_empty() { "bg" } else { back };
    (0..all.len()).map(|i| {
        let (from, el) = all[i];
        let (x, y) = (el.x + el.w.min(200.0) / 2.0, el.y + el.h.min(60.0) / 2.0);
        let below = all[..i].iter().rev().find(|(_, o)| o.t == T::Box && o.form != "line" && o.solid() > 0.6 && o.covers(x, y));
        Layer { from, el, below: below.map_or(back, |(_, o)| if o.c.is_empty() { "p" } else { &o.c }) }
    }).collect()
}
/// Isi satu jenis slide di pembuat template.
pub fn kind_layers<'a>(every: &'a [El], k: &'a Kind) -> Vec<Layer<'a>> {
    let mut all: Vec<(From, &El)> = Vec::new();
    let shared = |under: bool| every.iter().filter(move |e| e.under == under && (e.cover || !opens(&k.id))).map(|e| (From::Every, e));
    all.extend(shared(true));
    all.extend(k.els.iter().map(|e| (From::Slide, e)));
    all.extend(shared(false));
    stack(&k.back, all)
}

/// Isinya terbaca sebagai presentasi, dan angkanya wajar. Diperiksa mesinnya sebelum menyimpan kiriman orang lain.
#[cfg(not(target_arch = "wasm32"))]
pub fn fits(d: &serde_json::Map<String, Value>) -> bool {
    let near = |e: &El| [e.x, e.y, e.w, e.h, e.s, e.r].iter().all(|v| v.abs() <= 20_000.0) && e.w >= 0.0 && e.h >= 0.0;
    let Ok(d) = serde_json::from_value::<Deck>(d.clone().into()) else { return false };
    d.slides.len() <= 1000 && !d.slides.is_empty() && d.slides.iter().all(|s| s.els.len() <= 1000 && s.els.iter().all(near)) && d.every.iter().all(near)
}

impl Deck {
    pub fn next(&mut self) -> String {
        self.seq += 1;
        format!("{}{}", if self.mark.is_empty() { "e" } else { &self.mark }, self.seq)
    }
    /// Slide baru dari satu jenis, dengan tempat kosong yang tinggal diisi.
    pub fn slide(&mut self, k: &Kind) -> Slide {
        let mut els: Vec<El> = k.els.iter().filter(|e| !e.fix).map(|e| El { id: self.next(), kit: !e.blank(), mine: false, ..e.clone() }).collect();
        self.regroup(&mut els);
        Slide { id: self.next(), kind: k.id.clone(), back: k.back.clone(), els, ..Slide::default() }
    }
    /// Beri nama baru untuk tiap kelompok di antara elemen yang akan ditambahkan, supaya tidak bercampur dengan yang sudah ada. Yang tinggal sendirian dilepas.
    pub fn regroup(&mut self, els: &mut [El]) {
        let was: Vec<String> = els.iter().map(|e| e.g.clone()).collect();
        let mut names: BTreeMap<&str, String> = BTreeMap::new();
        for (e, g) in els.iter_mut().zip(&was).filter(|x| !x.1.is_empty()) {
            let alone = was.iter().filter(|o| *o == g).count() < 2;
            e.g = names.entry(g).or_insert_with(|| if alone { String::new() } else { self.next() }).clone();
        }
    }
    /// Salinan dengan pengenal baru.
    pub fn copy(&mut self, s: &Slide) -> Slide {
        let els = s.els.iter().map(|e| El { id: self.next(), ..e.clone() }).collect();
        Slide { id: self.next(), els, ..s.clone() }
    }
    /// Salin tata letak dan filter sekaligus, agar pembagian bisa diurungkan dalam satu langkah.
    pub fn split_table(&mut self, slide: &str, id: &str, rows: usize, count: usize) {
        if count == 0 || rows <= count { return }
        let Some(i) = self.slides.iter().position(|s| s.id == slide) else { return };
        let page = &mut self.slides[i];
        let Some(k) = page.els.iter().position(|e| e.id == id && e.t == T::Chart) else { return };
        let viz = &mut page.els[k].viz;
        if !viz.is_object() {
            *viz = serde_json::json!({});
        }
        viz["slideRows"] = serde_json::json!({ "start": 0, "count": count });
        let mut source = page.clone();
        source.notes.clear();
        let mut more = Vec::new();
        for start in (count..rows).step_by(count) {
            source.els[k].viz["slideRows"]["start"] = start.into();
            more.push(self.copy(&source));
        }
        self.slides.splice(i + 1..i + 1, more);
    }
    /// Ganti jenis slide yang sudah berisi. Isinya pindah ke tempat yang baru, dan yang tidak kebagian tempat tetap ada.
    /// Bagian jenis lama dilepas, kecuali yang sudah diubah pengguna.
    pub fn change(&mut self, s: &Slide, k: &Kind) -> Slide {
        let mut next = self.slide(k);
        let mut have: Vec<El> = s.els.iter().filter(|e| !e.blank() && !e.kit).cloned().collect();
        for same in [true, false] {
            for e in &mut next.els {
                let fits = |o: &El| match (e.ph, e.want.as_str()) {
                    (true, _) => o.t == T::Text && o.number() == e.num && (!same || o.f == e.f),
                    (false, "table") => o.t == T::Chart && o.table() == same,
                    (false, "chart") => o.t == T::Chart && o.table() != same,
                    (false, "picture") => o.t == T::Pic,
                    _ => false,
                };
                if !e.blank() {
                    continue;
                }
                if let Some(i) = have.iter().position(fits) {
                    let o = have.remove(i);
                    *e = if e.ph { {
                        let mut n = e.clone();
                        n.fill(o.runs);
                        if !o.li.is_empty() {
                            n.li = o.li;
                        }
                        n
                    } } else { El { id: e.id.clone(), x: e.x, y: e.y, w: e.w, h: e.h, ..o } };
                }
            }
        }
        // Bagian yang sudah diubah kembali ke tempatnya kalau jenisnya sama. Kalau tidak, hiasannya di bawah isi yang baru.
        let (mut below, mut above) = (Vec::new(), Vec::new());
        let mut taken: Vec<String> = Vec::new();
        for o in s.els.iter().filter(|e| e.kit && e.mine) {
            let far = |e: &El| (e.x - o.x).abs() + (e.y - o.y).abs();
            let same = |e: &&mut El| s.kind == k.id && e.kit && !taken.contains(&e.id) && (e.t, e.f, &e.art, &e.form) == (o.t, o.f, &o.art, &o.form);
            if let Some(e) = next.els.iter_mut().filter(same).min_by(|a, b| far(a).total_cmp(&far(b))) {
                *e = o.clone();
                taken.push(o.id.clone());
            } else {
                if o.t == T::Text { &mut above } else { &mut below }.push(El { kit: false, mine: false, ..o.clone() });
            }
        }
        next.els.splice(0..0, below);
        next.els.extend(above);
        next.els.extend(have);
        Slide { id: s.id.clone(), notes: s.notes.clone(), picked: s.picked.clone(), bare: s.bare, ..next }
    }
    /// Nomor semua kartu yang dipakai, di grafik maupun di dalam tulisan.
    pub fn cards(&self) -> Vec<i64> {
        let mut out: Vec<i64> = self.slides.iter().flat_map(cards_of).collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}
pub fn cards_of(s: &Slide) -> Vec<i64> {
    let mut out: Vec<i64> = s.els.iter().flat_map(|e| e.card.into_iter().chain(e.runs.iter().filter_map(|r| match r {
        Run::Live { live, .. } => Some(live.card),
        _ => None,
    }))).collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Tulisan yang tampil, letak tiap angka yang mengikuti data di dalamnya, dan letak tiap bagian yang bergaya sendiri.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    pub s: String,
    pub nums: Vec<(usize, usize)>,
    pub looks: Vec<(usize, usize, Flair)>,
}
impl std::convert::From<&str> for Told {
    fn from(s: &str) -> Told {
        Told { s: s.into(), ..Told::default() }
    }
}
impl Told {
    /// Tambah sepotong di ujungnya.
    pub fn push(&mut self, s: &str, look: Flair) {
        // Pergantian barisnya sendiri tidak bergaya, sama seperti saat diketik.
        for (i, line) in s.split('\n').enumerate() {
            if i > 0 {
                self.s.push('\n');
            }
            let from = self.s.len();
            self.s += line;
            if line.is_empty() || look == Flair::default() {
                continue;
            }
            match self.looks.last_mut().filter(|l| l.1 == from && l.2 == look) {
                Some(l) => l.1 = self.s.len(),
                None => self.looks.push((from, self.s.len(), look.clone())),
            }
        }
    }
    /// Tulisan dan gayanya sama. Letak angkanya tidak dibandingkan.
    pub fn same(&self, o: &Told) -> bool {
        self.s == o.s && self.looks == o.looks
    }
    /// Potong bagian ini menurut gayanya.
    pub fn cut(&self, a: usize, b: usize) -> Vec<(usize, usize, Flair)> {
        let (mut out, mut at) = (Vec::new(), a);
        for (p, q, look) in self.looks.iter().filter(|l| l.0 < b && l.1 > a) {
            let (p, q) = ((*p).max(a), (*q).min(b));
            if p > at {
                out.push((at, p, Flair::default()));
            }
            out.push((p, q, look.clone()));
            at = q;
        }
        if at < b {
            out.push((at, b, Flair::default()));
        }
        out
    }
}
pub fn told(runs: &[Run], live: impl Fn(&Link) -> Option<String>) -> Told {
    let mut out = Told::default();
    for r in runs {
        if let Run::Live { live: l, s: was, look } = r {
            let from = out.s.len();
            out.push(&live(l).unwrap_or_else(|| was.clone()), look.clone());
            out.nums.push((from, out.s.len()));
        } else {
            out.push(r.text(), r.look());
        }
    }
    out
}
/// Tanda paragraf tanpa sisa kosong di ujungnya.
pub fn trim(mut l: Vec<Par>) -> Vec<Par> {
    while l.last().is_some_and(plain) {
        l.pop();
    }
    l
}
/// Pasang lagi gaya tiap bagian tulisan yang selesai diketik.
pub fn tint(runs: Vec<Run>, t: &Told) -> Vec<Run> {
    let (mut out, mut at) = (Vec::new(), 0);
    for r in runs {
        let end = at + r.text().len();
        let all = t.cut(at, end);
        if let Run::Live { .. } = r {
            // Sebuah angka hanya punya satu gaya.
            let look = all.into_iter().next().map(|x| x.2).unwrap_or_default();
            out.push(r.dressed(look));
        } else {
            out.extend(all.into_iter().map(|(a, b, look)| Run::part(&t.s[a..b], look)));
        }
        at = end;
    }
    out
}
/// Pecah lagi tulisan yang selesai diketik. Angka yang masih utuh tetap mengikuti datanya, yang diubah jadi tulisan biasa.
pub fn split(old: &[Run], live: impl Fn(&Link) -> Option<String>, text: &str) -> Vec<Run> {
    let Told { s: was, nums, .. } = told(old, live);
    let links = old.iter().filter_map(|r| if let Run::Live { live, .. } = r { Some(live) } else { None });
    // Awal dan akhir yang tidak disentuh letaknya pasti. Di antaranya, angka yang sama bisa muncul lebih dari sekali.
    let head = same(was.chars(), text.chars());
    let tail = same(was[head..].chars().rev(), text[head..].chars().rev());
    // Angka yang ditempeli angka lain sudah jadi angka yang berbeda.
    let glued = |s: &str, a: usize, b: usize| s[..a].ends_with(|c: char| c.is_ascii_digit()) || s[b..].starts_with(|c: char| c.is_ascii_digit());
    let (mut out, mut from) = (Vec::new(), 0);
    for (link, (a, b)) in links.zip(nums) {
        let shown = &was[a..b];
        let fits = |i: &usize| *i >= from && (glued(&was, a, b) || !glued(text, *i, *i + shown.len()));
        let at = if shown.is_empty() {
            None
        } else if b <= head {
            Some(a).filter(fits)
        } else if a >= was.len() - tail {
            Some(text.len() - (was.len() - a)).filter(fits)
        } else {
            // Yang tulisan di kiri dan kanannya paling mirip dengan sebelum diubah.
            let near = |i: usize| same(was[..a].chars().rev(), text[..i].chars().rev()) + same(was[b..].chars(), text[i + shown.len()..].chars());
            text.match_indices(shown).map(|m| m.0).filter(fits).min_by_key(|i| (std::cmp::Reverse(near(*i)), *i))
        };
        let Some(i) = at else { continue };
        if i > from {
            out.push(Run::word(&text[from..i]));
        }
        out.push(Run::live(link.clone(), shown));
        from = i + shown.len();
    }
    if from < text.len() {
        out.push(Run::word(&text[from..]));
    }
    out
}
/// Panjang bagian awal yang sama, dalam byte.
fn same(a: impl Iterator<Item = char>, b: impl Iterator<Item = char>) -> usize {
    a.zip(b).take_while(|(a, b)| a == b).map(|(c, _)| c.len_utf8()).sum()
}

/// Naikkan atau turunkan elemen-elemen ini satu tingkat. Yang dipilih bersama tetap berurutan.
/// every: daftarnya tampil di semua slide, jadi sebagian di bawah isi slide dan sebagian di atasnya.
pub fn nudge_order(l: &mut Vec<El>, ids: &[String], up: bool, every: bool) {
    if every {
        l.sort_by_key(|e| !e.under);
    }
    if !up {
        l.reverse();
    }
    for i in (0..l.len()).rev().filter(|i| ids.contains(&l[*i].id)).collect::<Vec<_>>() {
        match l.get(i + 1) {
            Some(next) if !every || next.under == l[i].under => if !ids.contains(&next.id) {
                l.swap(i, i + 1);
            },
            // Sudah di ujung kelompoknya: melewati isi slide.
            _ => if every && l[i].under == up {
                l[i].under = !up;
            },
        }
    }
    if !up {
        l.reverse();
    }
}

/// Pengenal elemen ini beserta semua yang sekelompok dengannya.
pub fn mates(l: &[El], id: &str) -> Vec<String> {
    match l.iter().find(|e| e.id == id) {
        Some(e) if !e.g.is_empty() => l.iter().filter(|o| o.g == e.g).map(|o| o.id.clone()).collect(),
        _ => vec![id.into()],
    }
}
/// Jadikan elemen-elemen ini satu kelompok. Semuanya naik ke lapisan yang paling atas di antaranya, supaya tidak ada yang terselip.
pub fn bundle(l: &mut Vec<El>, ids: &[String], name: &str) {
    let Some(top) = l.iter().rposition(|e| ids.contains(&e.id)) else { return };
    let above = l.split_off(top + 1);
    let (mine, rest): (Vec<El>, Vec<El>) = l.drain(..).partition(|e| ids.contains(&e.id));
    l.extend(rest.into_iter().chain(mine.into_iter().map(|e| El { g: name.into(), ..e })).chain(above));
}

/// Kotak yang mengelilingi semuanya.
pub fn around<'a>(all: impl IntoIterator<Item = &'a El>) -> Option<Rect> {
    let r = all.into_iter().map(|e| (e.x, e.y, e.x + e.w, e.y + e.h)).reduce(|r, e| (r.0.min(e.0), r.1.min(e.1), r.2.max(e.2), r.3.max(e.3)))?;
    Some((r.0, r.1, r.2 - r.0, r.3 - r.1))
}
/// Yang dirapikan bersama: tiap kelompok bergerak utuh, kecuali kalau yang dipilih memang hanya satu kelompok.
pub fn units(all: &[El]) -> Vec<Vec<&El>> {
    let apart = all.first().is_some_and(|f| all.iter().all(|e| e.g == f.g));
    let mut out: Vec<Vec<&El>> = Vec::new();
    for e in all {
        match out.iter_mut().find(|u| !apart && !e.g.is_empty() && u[0].g == e.g) {
            Some(u) => u.push(e),
            None => out.push(vec![e]),
        }
    }
    out
}
/// Letak baru sebuah elemen: pengenalnya, kiri, dan atas.
pub type Put = (String, f64, f64);
fn shifted(u: &[&El], tall: bool, by: f64) -> impl Iterator<Item = Put> {
    u.iter().map(move |e| if tall { (e.id.clone(), (e.x + by).round(), e.y) } else { (e.id.clone(), e.x, (e.y + by).round()) })
}
/// Ratakan ke tepi atau ke tengah kotak yang mengelilingi semuanya.
/// tall: garisnya tegak, jadi yang bergeser kiri kanannya. at: -1 untuk kiri atau atas, 0 untuk tengah, 1 untuk kanan atau bawah.
pub fn align(all: &[El], tall: bool, at: i8) -> Vec<Put> {
    let side = |r: Rect| if tall { (r.0, r.2) } else { (r.1, r.3) };
    let Some((from, size)) = around(all).map(side) else { return Vec::new() };
    let part = (at as f64 + 1.0) / 2.0;
    units(all).iter().flat_map(|u| {
        let (a, w) = around(u.iter().copied()).map(side).unwrap_or_default();
        shifted(u, tall, from + (size - w) * part - a).collect::<Vec<_>>()
    }).collect()
}
/// Samakan jarak di antaranya. Yang paling pinggir tetap di tempatnya.
pub fn spread(all: &[El], tall: bool) -> Vec<Put> {
    let side = |r: Rect| if tall { (r.0, r.2) } else { (r.1, r.3) };
    let mut rows: Vec<(Vec<&El>, f64, f64)> = units(all).into_iter().map(|u| {
        let (a, w) = around(u.iter().copied()).map(side).unwrap_or_default();
        (u, a, w)
    }).collect();
    let Some((from, size)) = around(all).map(side).filter(|_| rows.len() > 2) else { return Vec::new() };
    rows.sort_by(|a, b| (a.1 + a.2 / 2.0).total_cmp(&(b.1 + b.2 / 2.0)));
    let gap = (size - rows.iter().map(|u| u.2).sum::<f64>()) / (rows.len() - 1) as f64;
    let mut at = from;
    rows.iter().flat_map(|(u, a, w)| {
        let by = at - a;
        at += w + gap;
        shifted(u, tall, by).collect::<Vec<_>>()
    }).collect()
}

/// Satu elemen yang mewakili beberapa, untuk pilihan di panel. Yang berbeda-beda: warna kosong, ukuran huruf NaN, dan rata "-".
pub fn blend(all: &[El]) -> El {
    let Some(first) = all.first() else { return El::default() };
    let same = |f: fn(&El, &El) -> bool| all.iter().all(|e| f(e, first));
    let color = |e: &El| if e.t == T::Text { e.tone() } else if !e.c.is_empty() { e.c.clone() } else { "p".into() };
    El {
        c: if all.iter().all(|e| color(e) == color(first)) { color(first) } else { String::new() },
        s: if same(|e, f| e.s == f.s) { first.s } else { f64::NAN },
        a: if same(|e, f| e.a == f.a) { first.a.clone() } else { "-".into() },
        f: all.iter().all(|e| e.f),
        // Tebalnya hanya berarti untuk tulisan yang bukan judul.
        b: all.iter().filter(|e| !e.f).map(|e| e.b).min().unwrap_or(first.b),
        shadow: all.iter().all(|e| e.shadow),
        // Dua baris yang mewakili semuanya.
        runs: vec![Run::part("-\n-", Flair { b: Some(all.iter().filter(|e| !e.f).all(El::bold)), i: all.iter().all(El::slant), u: all.iter().all(El::line), c: String::new() })],
        li: match all.iter().map(El::sign).reduce(|a, b| a.filter(|_| a == b)).flatten() {
            Some(k) => trim(vec![Par { k, lv: 0 }; 2]),
            // Berbeda-beda: dua paragraf yang tandanya juga berbeda.
            None => vec![Par { k: Sign::Dot, lv: 0 }, Par { k: Sign::Num, lv: 0 }],
        },
        ..first.clone()
    }
}

/// Kotak: kiri, atas, lebar, tinggi.
pub type Rect = (f64, f64, f64, f64);
/// Garis bantu yang tampil selama digeser: tegak atau mendatar, dan letaknya.
pub type Guide = (bool, f64);
const NEAR: f64 = 6.0;

fn closest(at: f64, size: f64, lines: &[f64]) -> Option<(f64, f64)> {
    lines.iter().flat_map(|l| [0.0, size / 2.0, size].map(|p| (l - at - p, *l))).filter(|(d, _)| d.abs() < NEAR).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
}
/// Geser sebuah kotak. Tepi dan tengahnya menempel ke garis slide dan ke tepi elemen lain yang dekat.
pub fn slide_to(r: Rect, by: (f64, f64), others: &[Rect], free: bool) -> (Rect, Vec<Guide>) {
    let (mut x, mut y, w, h) = (r.0 + by.0, r.1 + by.1, r.2, r.3);
    let mut guides = Vec::new();
    if !free {
        let xs: Vec<f64> = [0.0, EDGE, W / 2.0, W - EDGE, W].into_iter().chain(others.iter().flat_map(|o| [o.0, o.0 + o.2])).collect();
        let ys: Vec<f64> = [0.0, H / 2.0, H].into_iter().chain(others.iter().flat_map(|o| [o.1, o.1 + o.3])).collect();
        if let Some((d, l)) = closest(x, w, &xs) {
            x += d;
            guides.push((true, l));
        }
        if let Some((d, l)) = closest(y, h, &ys) {
            y += d;
            guides.push((false, l));
        }
    }
    ((x.round(), y.round(), w, h), guides)
}
/// Pegangan di tepi atau sudut: -1 untuk kiri atau atas, 1 untuk kanan atau bawah, dan 0 kalau tidak ikut bergerak.
pub type Grip = (i8, i8);
pub const GRIPS: [Grip; 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];
/// Ubah ukuran. keep: perbandingan lebar dan tingginya dijaga, untuk gambar yang ditarik dari sudutnya.
pub fn resize(r: Rect, grip: Grip, by: (f64, f64), keep: bool) -> Rect {
    let (mut x, mut y, mut w, mut h) = r;
    match grip.0 {
        1 => w = (w + by.0).max(24.0),
        -1 => {
            let d = by.0.min(w - 24.0);
            (x, w) = (x + d, w - d);
        }
        _ => {}
    }
    match grip.1 {
        1 => h = (h + by.1).max(4.0),
        -1 => {
            let d = by.1.min(h - 4.0);
            (y, h) = (y + d, h - d);
        }
        _ => {}
    }
    if keep && grip.0 != 0 && grip.1 != 0 {
        h = w * r.3 / r.2;
        if grip.1 < 0 {
            y = r.1 + r.3 - h;
        }
    }
    (x.round(), y.round(), w.round(), h.round().max(1.0))
}
/// Ubah ukuran, dengan tepi yang ditarik menempel ke garis slide dan ke tepi elemen lain yang dekat.
pub fn stretch(r: Rect, grip: Grip, by: (f64, f64), keep: bool, others: &[Rect], free: bool) -> (Rect, Vec<Guide>) {
    let mut by = by;
    let mut guides = Vec::new();
    if !free {
        let xs: Vec<f64> = [0.0, EDGE, W / 2.0, W - EDGE, W].into_iter().chain(others.iter().flat_map(|o| [o.0, o.0 + o.2])).collect();
        let ys: Vec<f64> = [0.0, H / 2.0, H].into_iter().chain(others.iter().flat_map(|o| [o.1, o.1 + o.3])).collect();
        let edge = |side: i8, at: f64, size: f64, by: f64| at + if side > 0 { size } else { 0.0 } + by;
        if grip.0 != 0 && let Some((d, l)) = closest(edge(grip.0, r.0, r.2, by.0), 0.0, &xs) {
            by.0 += d;
            guides.push((true, l));
        }
        // Tinggi yang mengikuti lebarnya tidak ditempelkan sendiri.
        if grip.1 != 0 && !(keep && grip.0 != 0) && let Some((d, l)) = closest(edge(grip.1, r.1, r.3, by.1), 0.0, &ys) {
            by.1 += d;
            guides.push((false, l));
        }
    }
    (resize(r, grip, by, keep), guides)
}
/// Letak untuk salah satu dari sembilan titik. Yang kecil menempel lebih dekat ke tepi.
pub fn nine(e: &El, col: i8, line: i8) -> (f64, f64) {
    let m = if e.w < 200.0 { 12.0 } else { EDGE };
    let at = |i: i8, size: f64, all: f64| match i {
        -1 => m,
        0 => ((all - size) / 2.0).round(),
        _ => all - m - size,
    };
    (at(col, e.w, W), at(line, e.h, H))
}
/// Ukuran awal sebuah gambar, sesuai bentuk aslinya, di tengah slide.
pub fn fitted(w: f64, h: f64) -> Rect {
    let q = (360.0 / w).min(300.0 / h).min(1.0);
    let (w, h) = ((w * q).round().max(1.0), (h * q).round().max(1.0));
    (((W - w) / 2.0).round(), ((H - h) / 2.0).round(), w, h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(s: &str, f: bool) -> El {
        El { t: T::Text, runs: vec![Run::word(s)], f, w: 100.0, h: 20.0, s: 20.0, ..El::default() }
    }

    #[test]
    fn content_moves_to_the_spots_of_the_new_kind() {
        let (dress, mut d) = (Dress::tilik("nila"), Deck::default());
        let mut s = d.slide(dress.kind("Chart").unwrap());
        assert!(s.els.iter().all(|e| e.blank() && !e.kit));
        for e in &mut s.els {
            match (e.ph, e.f) {
                (true, true) => (e.ph, e.runs) = (false, vec![Run::word("Revenue grows")]),
                (true, false) => (e.ph, e.runs) = (false, vec![Run::word("Per month")]),
                _ => (e.t, e.card, e.want) = (T::Chart, Some(4), String::new()),
            }
        }
        s.notes = "Say hello".into();
        s.els.push(El { id: "mine".into(), t: T::Box, w: 10.0, h: 10.0, ..El::default() });
        let n = d.change(&s, dress.kind("Two charts").unwrap());
        assert_eq!((&n.id, &n.notes, n.kind.as_str()), (&s.id, &s.notes, "Two charts"));
        let title = n.els.iter().find(|e| e.f).unwrap();
        assert_eq!(title.runs, [Run::word("Revenue grows")]);
        let chart = n.els.iter().find(|e| e.t == T::Chart).unwrap();
        assert_eq!((chart.card, chart.x, chart.w), (Some(4), 48.0, 420.0));
        // Satu grafik dan satu judul kecil belum terisi, dan kotak buatan pengguna tetap ada.
        assert_eq!(n.els.iter().filter(|e| e.blank()).count(), 2);
        assert!(n.els.iter().any(|e| e.id == "mine"));
        // Ke jenis tanpa tempat: isinya tetap ada semua.
        let e = d.change(&n, dress.kind("Empty").unwrap());
        assert_eq!(e.els.len(), 4);
    }

    #[test]
    fn numbers_and_tables_go_to_their_own_spots() {
        let (dress, mut d) = (Dress::tilik("nila"), Deck::default());
        let live = Run::live(Link { card: 2, ..Link::default() }, "42");
        let table = El { t: T::Chart, card: Some(3), viz: json!({ "type": "table" }), ..text("", false) };
        let s = Slide { els: vec![text("Hello", true), El { runs: vec![live.clone()], ..text("", true) }, table], ..Slide::default() };
        let n = d.change(&s, dress.kind("Big number").unwrap());
        assert_eq!(n.els[0].runs, [live]);
        assert_eq!(n.els[1].runs, [Run::word("Hello")]);
        assert_eq!(n.els.last().unwrap().card, Some(3));
        // Bagian jenis lama tidak ikut terbawa.
        let back = d.change(&n, dress.kind("Table").unwrap());
        assert!(back.els.iter().all(|e| e.t != T::Art));
        assert_eq!(d.cards(), Vec::<i64>::new());
        d.slides = vec![back];
        assert_eq!(d.cards(), [2, 3]);
    }

    #[test]
    fn changed_parts_and_copies_survive_another_kind() {
        let (dress, mut d) = (Dress::tilik("nila"), Deck::default());
        let kind = |k: &str| dress.kind(k).unwrap();
        let mut s = d.slide(kind("Points"));
        let two = s.els.iter().position(|e| e.runs == [Run::word("2")]).unwrap();
        (s.els[two].runs, s.els[two].mine) = (vec![Run::word("B")], true);
        let copy = El { id: "copy".into(), ..s.els[two].clone().twin(10.0, 10.0) };
        assert!(!copy.kit && !copy.mine);
        s.els.push(copy);
        let box_ = s.els.iter().position(|e| e.t == T::Box).unwrap();
        (s.els[box_].c, s.els[box_].mine) = ("x".into(), true);
        let says = |s: &Slide, t: &str| s.els.iter().filter(|e| e.runs == [Run::word(t)]).count();

        // Jenis yang sama: tidak ada yang jadi dua.
        let again = d.change(&s, kind("Points"));
        assert_eq!((says(&again, "1"), says(&again, "2"), says(&again, "3")), (1, 0, 1));
        // Salinannya tulisan biasa, jadi mengisi judul yang masih kosong.
        assert_eq!((says(&again, "B"), again.els.len()), (2, s.els.len() - 1));
        assert!(again.els[0].c == "x" && again.els[0].kit);

        // Jenis lain: yang diubah dan salinannya tetap ada, sisanya dilepas.
        let other = d.change(&s, kind("Table"));
        assert_eq!((says(&other, "1"), says(&other, "3")), (0, 0));
        assert_eq!(says(&other, "B"), 2);
        assert_eq!((other.els[0].t, other.els[0].c.as_str(), other.els[0].kit), (T::Box, "x", false));
        assert!(other.els.iter().all(|e| e.t != T::Art));
    }

    fn boxes(l: &[(&str, f64, f64, &str)]) -> Vec<El> {
        l.iter().map(|(id, x, w, g)| El { id: id.to_string(), t: T::Box, x: *x, y: *x, w: *w, h: *w, g: g.to_string(), ..El::default() }).collect()
    }
    #[test]
    fn items_line_up_with_the_edges_of_the_selection() {
        let all = boxes(&[("a", 10.0, 20.0, ""), ("b", 50.0, 50.0, ""), ("c", 30.0, 10.0, "")]);
        let xs = |l: Vec<Put>| l.iter().map(|p| p.1).collect::<Vec<_>>();
        assert_eq!(xs(align(&all, true, -1)), [10.0, 10.0, 10.0]);
        assert_eq!(xs(align(&all, true, 0)), [45.0, 30.0, 50.0]);
        assert_eq!(xs(align(&all, true, 1)), [80.0, 50.0, 90.0]);
        // Mendatar: hanya atasnya yang berubah.
        assert_eq!(align(&all, false, -1)[1], ("b".into(), 50.0, 10.0));
        assert!(align(&[], true, 0).is_empty());
    }
    #[test]
    fn gaps_become_equal_and_the_outer_items_stay() {
        let all = boxes(&[("c", 90.0, 10.0, ""), ("a", 0.0, 20.0, ""), ("b", 22.0, 30.0, "")]);
        assert_eq!(spread(&all, true), [("a".into(), 0.0, 0.0), ("b".into(), 40.0, 22.0), ("c".into(), 90.0, 90.0)]);
        assert!(spread(&all[..2], true).is_empty());
    }
    #[test]
    fn a_group_moves_as_one_unless_it_is_all_there_is() {
        let all = boxes(&[("a", 10.0, 10.0, "g"), ("b", 30.0, 10.0, "g"), ("c", 100.0, 10.0, "")]);
        // Jarak di dalam kelompoknya tetap.
        assert_eq!(align(&all, true, 1).iter().map(|p| p.1).collect::<Vec<_>>(), [80.0, 100.0, 100.0]);
        assert_eq!(align(&all[..2], true, -1).iter().map(|p| p.1).collect::<Vec<_>>(), [10.0, 10.0]);
    }
    #[test]
    fn a_group_stays_together_and_copies_get_their_own() {
        let mut l = boxes(&[("a", 0.0, 1.0, ""), ("b", 0.0, 1.0, ""), ("c", 0.0, 1.0, ""), ("d", 0.0, 1.0, "")]);
        bundle(&mut l, &["a".into(), "c".into()], "g1");
        assert_eq!(l.iter().map(|e| &*e.id).collect::<String>(), "bacd");
        assert_eq!(mates(&l, "c"), ["a", "c"]);
        assert_eq!(mates(&l, "d"), ["d"]);

        let mut d = Deck { seq: 4, ..Deck::default() };
        let mut two: Vec<El> = l.iter().filter(|e| !e.g.is_empty()).cloned().collect();
        d.regroup(&mut two);
        assert!(two[0].g == two[1].g && !two[0].g.is_empty() && two[0].g != "g1");
        // Satu anggota yang disalin sendirian bukan kelompok lagi.
        let mut one = vec![l[1].clone()];
        d.regroup(&mut one);
        assert_eq!(one[0].g, "");
    }
    #[test]
    fn mixed_choices_are_not_shown_as_one() {
        let one = |s: f64, c: &str| El { t: T::Text, s, c: c.into(), ..El::default() };
        let e = blend(&[one(20.0, ""), one(20.0, "ink")]);
        assert_eq!((e.s, &*e.c, &*e.a), (20.0, "ink", ""));
        let e = blend(&[one(20.0, ""), El { a: "mid".into(), b: 700, ..one(30.0, "p") }]);
        assert!(e.s.is_nan() && e.c.is_empty() && e.a == "-" && e.b == 0);
    }

    #[test]
    fn a_new_slide_follows_the_open_one() {
        let dress = Dress::tilik("nila");
        assert_eq!(dress.after("Points").unwrap().id, "Points");
        assert_eq!(dress.after("Cover").unwrap().id, "Chart");
        assert_eq!(dress.after("gone").unwrap().id, "Chart");
        assert!(Dress { kinds: Rc::default(), ..dress }.after("Cover").is_none());
    }

    #[test]
    fn layers_move_one_step_at_a_time() {
        let els = |l: &[(&str, bool)]| l.iter().map(|(id, under)| El { id: id.to_string(), under: *under, ..El::default() }).collect::<Vec<_>>();
        let run = |l: &[(&str, bool)], ids: &[&str], up: bool, every: bool| {
            let mut l = els(l);
            nudge_order(&mut l, &ids.iter().map(|i| i.to_string()).collect::<Vec<_>>(), up, every);
            l.iter().map(|e| format!("{}{}", e.id, if e.under { "_" } else { "" })).collect::<Vec<_>>().join(" ")
        };
        let abc = [("a", false), ("b", false), ("c", false)];
        assert_eq!(run(&abc, &["a"], true, false), "b a c");
        assert_eq!(run(&abc, &["c"], false, false), "a c b");
        assert_eq!(run(&abc, &["a", "b"], true, false), "c a b");
        // Yang sudah di ujung tidak saling bertukar.
        assert_eq!(run(&abc, &["b", "c"], true, false), "a b c");
        assert_eq!(run(&abc, &["a", "b"], false, false), "a b c");
        // Yang tampil di semua slide melewati isi slide.
        let mixed = [("a", true), ("b", true), ("c", false)];
        assert_eq!(run(&mixed, &["a"], true, true), "b_ a_ c");
        assert_eq!(run(&mixed, &["a", "b"], true, true), "a b c");
        assert_eq!(run(&mixed, &["c"], false, true), "a_ b_ c_");
        assert_eq!(run(&mixed, &["c"], true, true), "a_ b_ c");
    }

    #[test]
    fn plain_text_is_saved_as_before_and_styled_text_comes_back() {
        let look = Flair { b: Some(true), c: "p~40".into(), ..Flair::default() };
        let e = El { t: T::Text, runs: vec![Run::word("Up "), Run::part("a lot", look.clone()), Run::live(Link { card: 3, ..Link::default() }, "12").dressed(Flair { i: true, ..Flair::default() })], li: vec![Par { k: Sign::Num, lv: 1 }], ..El::default() };
        let v = json!(e);
        assert_eq!(v["runs"][0], "Up ");
        assert_eq!(v["runs"][1], json!({ "w": "a lot", "b": true, "c": "p~40" }));
        assert_eq!(v["li"], json!([{ "k": "num", "lv": 1 }]));
        assert_eq!(serde_json::from_value::<El>(v).unwrap(), e);
        // Yang tersimpan sebelum ada gaya per kata.
        let old: El = serde_json::from_value(json!({ "t": "text", "runs": ["Up ", { "live": { "card": 3 }, "s": "12" }] })).unwrap();
        assert_eq!(old.runs, [Run::word("Up "), Run::live(Link { card: 3, ..Link::default() }, "12")]);
        assert!(json!(old).get("li").is_none());
    }
    #[test]
    fn numbers_in_a_list_count_per_level() {
        let par = |c: char| match c {
            '.' => Par { k: Sign::Dot, lv: 0 },
            '-' => Par::default(),
            c => Par { k: Sign::Num, lv: c as u8 - b'0' },
        };
        let run = |s: &str, lines: &str| labels(&s.chars().map(par).collect::<Vec<_>>(), lines.split('|')).join(" ");
        assert_eq!(run("0011200", "a|b|c|d|e|f|g"), "1. 2. a. b. i. 3. 4.");
        assert_eq!(run("0-0", "a|b|c"), "1.  1.");
        assert_eq!(run("0.0", "a|b|c"), "1. \u{2022} 1.");
        // Baris yang kosong tidak memakan nomor.
        assert_eq!(run("000", "a||c"), "1. 2. 2.");
        assert_eq!((letters(27), roman(14)), ("aa".into(), "xiv".into()));
    }
    #[test]
    fn styles_stay_on_their_words_and_numbers_stay_linked() {
        let red = Flair { c: "#ff0000".into(), ..Flair::default() };
        let mut t = Told::from("Up ");
        t.push("12\nmore", red.clone());
        assert_eq!(t.looks, [(3, 5, red.clone()), (6, 10, red.clone())]);
        let live = Run::live(Link { card: 1, ..Link::default() }, "12");
        assert_eq!(tint(vec![Run::word("Up "), live.clone(), Run::word("\nmore")], &t), [Run::word("Up "), live.dressed(red.clone()), Run::word("\n"), Run::part("more", red)]);
    }
    #[test]
    fn an_empty_spot_passes_its_bullets_on() {
        let dot = Par { k: Sign::Dot, lv: 0 };
        let mut e = El { ph: true, li: vec![dot], ..text("", false) };
        e.fill(vec![Run::word("One\nTwo")]);
        assert_eq!((e.ph, &e.li[..]), (false, &[dot, dot][..]));
        // Yang sudah berisi mengikuti isinya sendiri.
        e.fill(vec![Run::word("One\nTwo\nThree")]);
        assert_eq!(e.li, [dot, dot]);
        e.mark(|p| p.step(1));
        assert_eq!(e.li, [Par { lv: 1, ..dot }, Par { lv: 1, ..dot }]);
        e.mark(|p| p.sign(Sign::None));
        assert!(e.li.is_empty());
    }
    #[test]
    fn several_texts_are_bold_only_when_all_of_them_are() {
        let bold = El { runs: vec![Run::part("One", Flair { b: Some(true), ..Flair::default() }), Run::word("\n")], ..text("", false) };
        assert!(bold.bold() && !text("Two", false).bold());
        assert!(blend(&[bold.clone(), El { b: 700, ..text("Two", false) }]).bold());
        assert!(!blend(&[bold.clone(), text("Two", false)]).bold());
        assert_eq!(blend(&[bold.clone(), text("Two", false)]).sign(), Some(Sign::None));
        let mut dots = bold.clone();
        dots.mark(|p| p.sign(Sign::Dot));
        assert_eq!((dots.sign(), blend(&[dots.clone(), bold]).sign()), (Some(Sign::Dot), None));
    }

    #[test]
    fn typing_keeps_the_numbers_that_were_not_touched() {
        let live = |card: i64, s: &str| Run::live(Link { card, ..Link::default() }, s);
        let old = [Run::word("Revenue "), live(1, "10"), Run::word(" of "), live(2, "20")];
        let now = |l: &Link| (l.card == 1).then(|| "12".to_string());
        assert_eq!(told(&old, now), Told { nums: vec![(8, 10), (14, 16)], ..Told::from("Revenue 12 of 20") });
        assert_eq!(split(&old, now, "Up to 12 from 20!"), [Run::word("Up to "), live(1, "12"), Run::word(" from "), live(2, "20"), Run::word("!")]);
        assert_eq!(split(&old, now, "Up to 13 from 20"), [Run::word("Up to 13 from "), live(2, "20")]);
        assert!(split(&old, now, "").is_empty());
        // Angka yang sama di tulisan biasa tidak merebut sambungannya.
        let old = [Run::word("Top 5 cities sold "), live(1, "5"), Run::word(" items")];
        let same = |_: &Link| None;
        assert_eq!(split(&old, same, "The top 5 cities sold 5 items"), [Run::word("The top 5 cities sold "), live(1, "5"), Run::word(" items")]);
        assert_eq!(split(&old, same, "In 5 towns, cities sold 5 items a day"), [Run::word("In 5 towns, cities sold "), live(1, "5"), Run::word(" items a day")]);
        // Angka yang ditambah angka lain bukan lagi angka dari datanya.
        assert_eq!(split(&old, same, "Top 5 cities sold 55 items"), [Run::word("Top 5 cities sold 55 items")]);
        assert_eq!(split(&old, same, "Top 5 caf\u{e9}s sold 5 items"), [Run::word("Top 5 caf\u{e9}s sold "), live(1, "5"), Run::word(" items")]);
    }

    #[test]
    fn dragging_snaps_to_the_slide_and_to_others() {
        let r = (100.0, 100.0, 200.0, 50.0);
        assert_eq!(slide_to(r, (-55.0, 0.0), &[], false), ((48.0, 100.0, 200.0, 50.0), vec![(true, 48.0)]));
        assert_eq!(slide_to(r, (-55.0, 0.0), &[], true).0.0, 45.0);
        // Tengahnya menempel ke tengah slide.
        assert_eq!(slide_to(r, (283.0, 147.0), &[], false), ((380.0, 245.0, 200.0, 50.0), vec![(true, 480.0), (false, 270.0)]));
        // Tepi kanannya menempel ke tepi kiri elemen lain.
        assert_eq!(slide_to(r, (18.0, 0.0), &[(322.0, 300.0, 40.0, 40.0)], false).0.0, 122.0);
        assert_eq!(resize(r, (1, 1), (100.0, 0.0), true), (100.0, 100.0, 300.0, 75.0));
        assert_eq!(resize(r, (-1, -1), (100.0, 0.0), true), (200.0, 125.0, 100.0, 25.0));
        assert_eq!(resize(r, (0, 1), (0.0, 20.0), true), (100.0, 100.0, 200.0, 70.0));
        assert_eq!(resize(r, (-1, 0), (900.0, 0.0), false), (276.0, 100.0, 24.0, 50.0));
        let e = El { w: 44.0, h: 44.0, ..El::default() };
        assert_eq!((nine(&e, 1, 1), nine(&e, 0, -1)), ((904.0, 484.0), (458.0, 12.0)));
        assert_eq!(fitted(720.0, 300.0), (300.0, 195.0, 360.0, 150.0));
    }

    #[test]
    fn template_pictures_are_shared_but_not_on_the_cover() {
        let badge = El { id: "b".into(), t: T::Pic, fix: true, ..El::default() };
        let style = Style { kinds: kinds::kinds(), every: vec![badge.clone()], ..Style::default() };
        let (dress, mut d) = (Dress::own(3, "Kopi", &style), Deck::default());
        let (cover, mut chart) = (d.slide(&dress.kinds[0]), d.slide(&dress.kinds[2]));
        assert_eq!((dress.fixed(&cover).len(), dress.fixed(&chart).len()), (0, 1));
        let band = El { id: "w".into(), t: T::Box, w: W, h: H, c: "x".into(), under: true, cover: true, ..El::default() };
        let all = [band];
        let l = layers(&dress, &all, &chart);
        assert_eq!((l[0].from, l[0].below, l[1].below), (From::Every, "bg", "x"));
        assert_eq!(l.last().unwrap().from, From::Template);
        chart.bare = true;
        assert!(dress.fixed(&chart).is_empty());
    }

    #[test]
    fn what_lies_beneath_decides_the_color() {
        let dress = Dress::tilik("nila");
        let mut d = Deck::default();
        let s = d.slide(dress.kind("Four numbers").unwrap());
        let l = layers(&dress, &[], &s);
        let names: Vec<&str> = l.iter().filter(|l| l.el.hint == "Name").map(|l| l.below).collect();
        assert_eq!(names, ["p", "s", "soft", "x"]);
    }

    #[test]
    fn saved_slides_are_small_and_read_back() {
        let mut d = Deck { template: Worn::Own(7), ..Deck::default() };
        let s = d.slide(Dress::tilik("nila").kind("Cover").unwrap());
        d.slides.push(s);
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!((&v["template"], v.get("every"), v["slides"][0]["els"][0].get("shadow")), (&json!(7), None, None));
        assert_eq!(serde_json::from_value::<Deck>(v).unwrap(), d);
        assert_eq!(serde_json::from_value::<Deck>(json!({ "template": "bata" })).unwrap().template, Worn::Tilik("bata".into()));
    }
}
