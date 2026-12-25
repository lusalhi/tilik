//! Ekspor presentasi ke PowerPoint atau PDF.
use crate::slides::Show;

pub fn dialog(s: Show) {
    s.sh.toast("Not ready yet.", true, None);
}
