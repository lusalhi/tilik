//! Salin dan tempel di slide: elemen yang disalin di Tilik, serta objek PowerPoint, gambar, dan tulisan yang disalin di aplikasi lain.
//! Yang terakhir disalin yang ditempel. Karena itu, menyalin elemen juga menulis isinya ke papan klip komputer: kalau yang tertulis di sana masih itu, berarti belum ada yang disalin di tempat lain.
use crate::data::{copied, escape, file_name, send};
use crate::deck::{El, H, Par, Run, T, W, told};
use crate::net::reach;
use crate::picks::{self, PICTURES, Picture};
use crate::slides::Show;
use crate::stage::lay;
use nsh_core::element::{ClipboardWrite, clipboard_image, clipboard_text, set_clipboard_text};
use nsh_core::platform::clipboard::decode_data_uri;
use nsh_core::prelude::*;
use serde_json::Value;
use std::cell::RefCell;

/// Tulisan yang lebih panjang dari ini tidak muat di slide mana pun.
const LONGEST: usize = 5000;

#[derive(Default)]
struct Clip {
    els: Vec<El>,
    /// Yang ditulis ke papan klip komputer.
    text: String,
    /// Papan klip komputer menolak ditulisi, jadi isinya tidak bisa dipakai untuk membandingkan.
    alone: bool,
}
impl Clip {
    /// Belum ada yang disalin di tempat lain sesudahnya.
    fn latest(&self, text: &str) -> bool {
        !self.els.is_empty() && (self.alone || self.text == text)
    }
}
thread_local! { static CLIP: RefCell<Clip> = RefCell::default(); }

/// Tulisan dengan pemisah baris yang seragam. Sistem yang berbeda menulisnya dengan cara yang berbeda.
fn plain(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ").chars().filter(|c| *c == '\n' || !c.is_control()).collect::<String>().trim_matches('\n').to_string()
}

pub fn copy(s: Show) {
    let els = s.chosen();
    if els.is_empty() {
        return;
    }
    let picked = s.here.get_untracked().picked.clone();
    let words: Vec<String> = untracked(|| els.iter().filter(|e| e.t == T::Text && !e.ph).map(|e| told(&e.runs, |l| s.tell(l, &picked)).s).filter(|t| !t.trim().is_empty()).collect());
    let text = if words.is_empty() { format!("Tilik slide, {}", crate::format::count(els.len() as i64, "item")) } else { words.join("\n") };
    CLIP.set(Clip { els, text: plain(&text), alone: false });
    s.home.run(|| spawn(async move {
        if set_clipboard_text(text).await == ClipboardWrite::Failed {
            CLIP.with_borrow_mut(|c| c.alone = true);
        }
    }));
}

/// Tempel yang terakhir disalin, dibaca dari papan klip komputer.
pub fn paste(s: Show) {
    s.finish();
    // Kotak pilih untuk tempat kosongnya bisa masih terbuka.
    s.sh.shut();
    let on = s.at.get_untracked();
    s.home.run(|| spawn(async move {
        let text = plain(&clipboard_text().await);
        // Menyalin elemen di Tilik mengosongkan papan klipnya, jadi objek PowerPoint yang ada di sana pasti disalin sesudahnya.
        // Tamu tidak: yang menerjemahkannya hanya mesin sendiri, dan isi papan klip tidak perlu sampai ke komputer orang lain.
        let office = if CLIP.with_borrow(|c| c.alone) || crate::frame::guest() { None } else { crate::office::copied().await };
        if office.is_none() && CLIP.with_borrow(|c| c.latest(&text)) {
            return own(s);
        }
        // PowerPoint juga menaruh tulisan dan gambarnya di papan klip, jadi objeknya dicoba lebih dulu.
        if let Some(data) = office
            && let Ok(v) = reach::<Value>("POST", "/api/decks/objects".into(), "application/octet-stream", data, None).await
            && let Ok(els) = serde_json::from_value::<Vec<El>>(v["els"].clone())
            && !els.is_empty()
        {
            objects(s, &on, els);
            let lost = crate::begin::missed(&v);
            if !lost.is_empty() {
                s.sh.toast(lost.join(" "), false, None);
            }
            return;
        }
        let files = copied().await;
        if !files.is_empty() {
            let known = |f: &str| f.rsplit_once('.').is_some_and(|x| PICTURES.contains(&&*x.1.to_lowercase()));
            return match files.into_iter().find(|f| known(&file_name(f))) {
                Some(f) => picks::send(s, f, std::rc::Rc::new(move |x| hang(s, &on, &x))),
                None => s.sh.toast("Only pictures and text can be pasted on a slide.", true, None),
            };
        }
        if !text.trim().is_empty() {
            return write(s, &on, text);
        }
        match clipboard_image().await {
            Some(i) => picture(s, on, String::new(), i.url).await,
            None if CLIP.with_borrow(|c| !c.els.is_empty()) => own(s),
            // Browser bisa menolak membacanya dari menu, tetapi tidak dari papan ketik.
            None if cfg!(target_arch = "wasm32") => s.sh.toast(format!("Press {} to paste what you copied in another app.", if crate::ui::apple() { "Command V" } else { "Ctrl V" }), false, None),
            None => s.sh.toast("There is nothing to paste.", false, None),
        }
    }));
}
/// Tempel yang diberikan halamannya di browser. Lihat start.js.
pub fn handed(s: Show, v: &Value) {
    s.finish();
    // Kotak pilih untuk tempat kosongnya bisa masih terbuka.
    s.sh.shut();
    let part = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let on = s.at.get_untracked();
    if v["picture"].is_string() {
        let (data, name) = (part("picture"), part("name"));
        return s.home.run(|| drop(spawn(picture(s, on, name, data))));
    }
    let text = plain(&part("text"));
    if text.trim().is_empty() || CLIP.with_borrow(|c| c.latest(&text)) {
        own(s);
    } else {
        write(s, &on, text);
    }
}

/// Elemen yang disalin di Tilik.
fn own(s: Show) {
    let all = CLIP.with_borrow(|c| c.els.clone());
    if all.is_empty() {
        return;
    }
    // Kalau yang aslinya ada di slide ini, salinannya digeser sedikit supaya kelihatan.
    let near = s.here.with_untracked(|h| all.iter().any(|e| h.els.iter().any(|x| (x.x, x.y) == (e.x, e.y))));
    let by = if near { 16.0 } else { 0.0 };
    let all: Vec<El> = all.into_iter().map(|e| {
        let (x, y) = (e.x + by, e.y + by);
        e.twin(x, y)
    }).collect();
    CLIP.with_borrow_mut(|c| c.els = all.clone());
    s.add(all);
}

/// Tempat kosong yang sedang dipilih di slide itu, kalau isinya cocok.
fn spot(s: Show, on: &str, fits: fn(&El) -> bool) -> Option<String> {
    if s.tpl || s.at.with_untracked(|a| a != on) {
        return None;
    }
    let id = untracked(|| s.one())?;
    s.find(&id).filter(|x| fits(&x.1)).map(|_| id)
}
/// Objek dari PowerPoint: semuanya elemen baru yang langsung dipilih. Satu tulisan atau satu gambar mengisi tempat kosong yang dipilih.
fn objects(s: Show, on: &str, els: Vec<El>) {
    if let Some((runs, li)) = worded(&els)
        && let Some(id) = spot(s, on, |e| e.t == T::Text && e.ph && !e.num)
    {
        return s.change("", &[id], |e| {
            e.fill(runs.clone());
            // Daftarnya sendiri menang dari tanda di tempat kosongnya.
            if !li.is_empty() {
                e.li = li.clone();
            }
        });
    }
    if let [El { t: T::Pic, pic: Some(id), alt, pw, tall, .. }] = &els[..]
        && let Some(at) = spot(s, on, |e| e.t == T::Hole && e.want == "picture")
    {
        return picks::hang(s, on, &at, &Picture { id: *id, name: alt.clone(), w: *pw, h: *tall });
    }
    // Yang ditempel dua kali digeser sedikit, supaya tidak persis menutupi yang pertama.
    let from = (els[0].x, els[0].y);
    let to = picks::beside(s, on, from);
    let near = |v: f64| (v * 100.0).round() / 100.0;
    s.add_to(on, els.into_iter().map(|e| picks::fresh(s, El { x: near(e.x + to.0 - from.0), y: near(e.y + to.1 - from.1), ..e })).collect());
}
/// Tulisannya saja beserta tanda paragrafnya, kalau semuanya dari satu kotak tulisan. Kotak dengan beberapa ukuran huruf menjadi beberapa elemen.
fn worded(els: &[El]) -> Option<(Vec<Run>, Vec<Par>)> {
    let first = els.first()?;
    if els.iter().any(|e| e.t != T::Text || e.g != first.g) || els.len() > 1 && first.g.is_empty() {
        return None;
    }
    let (mut runs, mut li) = (Vec::new(), Vec::new());
    for (i, e) in els.iter().enumerate() {
        if i > 0 {
            runs.push(Run::word("\n"));
        }
        let mut e = e.clone();
        if e.b >= 600 {
            // Tebalnya milik elemennya, yang tidak ikut ke tempat kosong itu.
            e.wear(|l| l.b = l.b.or(Some(true)));
        }
        li.extend(e.pars());
        runs.extend(e.runs);
    }
    Some((runs, crate::deck::trim(li)))
}
fn hang(s: Show, on: &str, x: &Picture) {
    match spot(s, on, |e| e.t == T::Hole && e.want == "picture") {
        Some(id) => picks::hang(s, on, &id, x),
        None => picks::put_picture(s, on, x, None),
    }
}
async fn picture(s: Show, on: String, name: String, data: String) {
    let Some((_, bytes)) = decode_data_uri(&data).filter(|x| x.1.len() <= crate::net::most()) else {
        return s.sh.toast(crate::net::too_big(), true, None);
    };
    let name = if name.is_empty() { "Pasted picture".into() } else { name };
    match send(format!("/api/pictures?name={}", escape(&name)), bytes).await {
        Ok(v) => hang(s, &on, &Picture::read(&v)),
        Err(e) => s.sh.failed(&e),
    }
}

/// Tulisan dari aplikasi lain: mengisi tempat kosong yang dipilih, atau jadi kotak tulisan baru di tengah slide.
fn write(s: Show, on: &str, text: String) {
    let long = text.chars().count() > LONGEST;
    let text: String = text.chars().take(LONGEST).collect();
    if let Some(id) = spot(s, on, |e| e.t == T::Text && e.ph && !e.num) {
        s.change("", &[id], |e| e.fill(vec![Run::word(&text)]));
    } else {
        let mut e = s.dress.with_untracked(|d| placed(&text, |e| lay(e, &text.as_str().into(), &d.theme).tall));
        (e.x, e.y) = picks::beside(s, on, (e.x, e.y));
        s.add_to(on, vec![picks::fresh(s, e)]);
    }
    if long {
        s.sh.toast("Only the first 5,000 characters were pasted.", false, None);
    }
}
/// Kotak untuk tulisan ini. Yang panjang memakai huruf yang lebih kecil dan kotak yang lebih lebar.
fn placed(text: &str, tall: impl Fn(&El) -> f64) -> El {
    let sizes = [(420.0, 28.0), (560.0, 18.0), (760.0, 14.0)];
    let mut e = El { t: T::Text, runs: vec![Run::word(text)], ..El::default() };
    for (w, s) in sizes {
        (e.w, e.s) = (w, s);
        e.h = tall(&e).ceil();
        if e.h <= s * 6.0 {
            break;
        }
    }
    (e.x, e.y) = (((W - e.w) / 2.0).round(), ((H - e.h) / 2.0).max(24.0).round());
    e
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::deck::{Sign, trim};

    #[test]
    fn what_was_copied_last_is_pasted() {
        let mut c = Clip { els: vec![El::default()], text: plain("One\nTwo"), alone: false };
        // Windows mengembalikannya dengan pemisah baris yang lain.
        assert!(c.latest(&plain("One\r\nTwo\r\n")));
        assert!(!c.latest(&plain("Something else")));
        c.alone = true;
        assert!(c.latest("Something else"));
        assert!(!Clip::default().latest(""));
    }
    #[test]
    fn text_of_one_box_is_put_together() {
        let e = |g: &str, s: &str, k: Sign| El { t: T::Text, g: g.into(), runs: vec![Run::word(s)], li: trim(vec![Par { k, lv: 0 }]), ..El::default() };
        let (runs, li) = worded(&[e("a", "Sales", Sign::None), e("a", "Bali", Sign::Dot)]).unwrap();
        assert_eq!(told(&runs, |_| None).s, "Sales\nBali");
        assert_eq!(li.iter().map(|p| p.k).collect::<Vec<_>>(), [Sign::None, Sign::Dot]);
        assert!(worded(&[e("", "Sales", Sign::None)]).is_some());
        let (runs, _) = worded(&[El { b: 700, ..e("", "Sales", Sign::None) }]).unwrap();
        assert_eq!(runs[0].look().b, Some(true));
        // Dua kotak yang disalin bersama tetap dua kotak.
        assert!(worded(&[e("", "Sales", Sign::None), e("", "Bali", Sign::None)]).is_none());
        assert!(worded(&[El { t: T::Box, ..e("a", "", Sign::None) }, e("a", "Bali", Sign::None)]).is_none());
        assert!(worded(&[]).is_none());
    }
    #[test]
    fn pasted_text_is_clean() {
        assert_eq!(plain("\nCity\tSales\r\nBali\t12\u{0}\r\n"), "City    Sales\nBali    12");
    }
    #[test]
    fn long_text_gets_a_smaller_font_and_stays_on_the_slide() {
        let tall = |e: &El| (e.runs.iter().map(|r| if let Run::Word(w) = r { w.len() } else { 0 }).sum::<usize>() as f64 * e.s * 0.5 / e.w).ceil() * e.s * 1.3;
        let short = placed("Hello", tall);
        assert_eq!((short.s, short.w, short.x), (28.0, 420.0, 270.0));
        let long = placed(&"word ".repeat(120), tall);
        assert_eq!((long.s, long.w), (14.0, 760.0));
        assert!(placed(&"word ".repeat(2000), tall).y >= 24.0);
    }
}
