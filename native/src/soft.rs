//! Gerakan kecil supaya perubahan di jendela terasa halus. Lamanya mengikuti yang di web.
//! Semuanya digerakkan oleh nsh, dan langsung selesai kalau sistemnya diminta mengurangi animasi.
use crate::look::*;
use crate::ui::p;
use nsh_core::element::{LayoutAnimation, LayoutCurve, LayoutTransition};
use nsh_core::prelude::*;

pub trait Soft: Styled + Element {
    /// Warna, tembus pandang, dan ukurannya berubah perlahan, misalnya saat ditunjuk.
    fn soft(self) -> Self {
        self.transition().duration(120.0).ease_out()
    }
    /// Muncul dengan memudar.
    fn fade(self, ms: f32) -> Self {
        self.enter(Enter { ms, ..FADE })
    }
    fn enter(self, e: Enter) -> Self {
        let m = motion().entering(e.spec());
        self.bind_motion(&m)
    }
}
impl<T: Styled + Element> Soft for T {}

/// Cara sesuatu muncul: lamanya, sejauh apa ia bergeser turun ke tempatnya, dan ukuran awalnya.
#[derive(Clone, Copy)]
pub struct Enter {
    ms: f32,
    down: f32,
    size: f32,
}
pub const FADE: Enter = Enter { ms: 160.0, down: 0.0, size: 1.0 };
pub const DROP: Enter = Enter { ms: 130.0, down: -5.0, size: 1.0 };
pub const RISE: Enter = Enter { ms: 180.0, down: 8.0, size: 1.0 };
pub const GROW: Enter = Enter { ms: 170.0, down: 6.0, size: 0.97 };
impl Enter {
    pub fn spec(self) -> MotionSpec {
        let mut s = moving(self.ms).values(MotionChannel::Opacity, [0.0, 1.0]);
        if self.down != 0.0 {
            s = s.values(MotionChannel::TranslateY, [self.down, 0.0]);
        }
        if self.size != 1.0 {
            s = s.values(MotionChannel::Scale, [self.size, 1.0]);
        }
        s
    }
}
fn moving(ms: f32) -> MotionSpec {
    MotionSpec::new(KeyframeTiming::new(ms).easing(Easing::EaseOut))
}
/// Meluncur ke tempatnya dari sejauh `y`.
pub fn from(y: f32) -> MotionSpec {
    moving(160.0).values(MotionChannel::TranslateY, [y, 0.0])
}

const SLIDE: LayoutTransition = LayoutTransition::new(LayoutCurve::EaseOut, 160.0);
/// Untuk yang hilang.
const GONE: LayoutTransition = LayoutTransition::new(LayoutCurve::EaseOut, 100.0);
/// Yang berpindah atau berubah ukuran karena perubahan berikutnya akan meluncur ke tempatnya, dan yang hilang memudar.
pub fn glide() {
    animate_layout(LayoutAnimation { update: Some(SLIDE), delete: Some(GONE), ..LayoutAnimation::default() });
}
/// Seperti glide, tetapi hanya untuk satu bagian dan yang terdorong olehnya.
pub fn nudge(me: &ElementRef) {
    me.animate_layout(SLIDE);
}
/// Setiap kali `shown` menjadi salah, yang hilang bersamanya memudar dulu.
pub fn fade_when_shut(shown: impl Fn() -> bool + 'static) {
    let shown = computed(shown);
    effect(move || if !shown.get() {
        animate_layout(LayoutAnimation { delete: Some(GONE), ..LayoutAnimation::default() });
    });
}

/// Alas pilihan yang sedang dipakai. Saat pilihannya berganti, ia meluncur ke tempat yang baru. at: pilihan itu.
pub fn pill(at: impl Fn() -> Option<ElementRef> + 'static) -> View {
    view().absolute().top(p(3.0)).bottom(p(3.0)).rounded(p(6.0)).bg(LIFT).follow(at).follow_transition(Some(SLIDE))
}
/// Garis bawah tab yang sedang dibuka.
pub fn underline(at: impl Fn() -> Option<ElementRef> + 'static) -> View {
    view().absolute().bottom(p(0.0)).h(p(2.0)).bg(ACTION).follow(at).follow_transition(Some(SLIDE))
}
