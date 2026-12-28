//! Salin dan tempel di slide: elemen yang disalin di Tilik, serta gambar dan tulisan yang disalin di aplikasi lain.
//! Yang terakhir disalin yang ditempel. Karena itu, menyalin elemen juga menulis isinya ke papan klip komputer: kalau yang tertulis di sana masih itu, berarti belum ada yang disalin di tempat lain.
use crate::data::{copied, escape, file_name, send};
use crate::deck::{El, H, Run, T, W, told};
use crate::frame::guest;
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
        if CLIP.with_borrow(|c| c.latest(&text)) {
            return own(s);
        }
        let files = if guest() { Vec::new() } else { copied().await };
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
fn hang(s: Show, on: &str, x: &Picture) {
    match spot(s, on, |e| e.t == T::Hole && e.want == "picture") {
        Some(id) => picks::hang(s, on, &id, x),
        None => picks::put_picture(s, on, x, None),
    }
}
async fn picture(s: Show, on: String, name: String, data: String) {
    if guest() {
        return s.sh.toast("Only the person who shared these slides can add pictures.", false, None);
    }
    let Some((_, bytes)) = decode_data_uri(&data) else {
        return s.sh.toast("This picture can't be opened, or it is larger than 50 MB.", true, None);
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
