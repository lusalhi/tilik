//! Garis dan bentuk yang ditulis seperti di SVG, dan letaknya setelah digeser, diputar, dan diperbesar.
use svgtypes::{SimplePathSegment, SimplifyingPathParser};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(f64, f64),
    Line(f64, f64),
    Curve(f64, f64, f64, f64, f64, f64),
    Close,
}
/// Lengkung lingkaran ikut diterjemahkan jadi kurva biasa.
pub fn steps(d: &str) -> Vec<Step> {
    let mut out = Vec::new();
    if endless(d) {
        return out;
    }
    let mut at = (0.0, 0.0);
    for s in SimplifyingPathParser::from(d).map_while(Result::ok) {
        out.push(match s {
            SimplePathSegment::MoveTo { x, y } => {
                at = (x, y);
                Step::Move(x, y)
            }
            SimplePathSegment::LineTo { x, y } => {
                at = (x, y);
                Step::Line(x, y)
            }
            SimplePathSegment::CurveTo { x1, y1, x2, y2, x, y } => {
                at = (x, y);
                Step::Curve(x1, y1, x2, y2, x, y)
            }
            SimplePathSegment::Quadratic { x1, y1, x, y } => {
                let (a, k) = (at, 2.0 / 3.0);
                at = (x, y);
                Step::Curve(a.0 + (x1 - a.0) * k, a.1 + (y1 - a.1) * k, x + (x1 - x) * k, y + (y1 - y) * k, x, y)
            }
            SimplePathSegment::ClosePath => Step::Close,
        });
    }
    out
}

/// Lengkung yang angkanya raksasa. Makin besar jarinya makin banyak kurvanya, sampai memorinya habis untuk satu lengkung saja.
fn endless(d: &str) -> bool {
    let mut digits = 0;
    d.contains(['a', 'A']) && d.bytes().any(|c| {
        digits = match c {
            b'0'..=b'9' if digits >= 0 => digits + 1,
            // Yang di belakang koma tidak menambah besarnya.
            b'0'..=b'9' | b'.' => -1,
            _ => 0,
        };
        digits > 9 || matches!(c, b'e' | b'E')
    })
}

/// Geseran, putaran, dan perbesaran yang sudah digabung.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Move {
    pub by: f64,
    /// Putaran dalam derajat, searah jarum jam.
    pub turn: f64,
    pub x: f64,
    pub y: f64,
}
impl Move {
    pub const NONE: Move = Move { by: 1.0, turn: 0.0, x: 0.0, y: 0.0 };
    pub fn at(&self, x: f64, y: f64) -> (f64, f64) {
        let (s, c) = self.turn.to_radians().sin_cos();
        (self.x + (x * c - y * s) * self.by, self.y + (x * s + y * c) * self.by)
    }
    /// Yang digeser, diputar, dan diperbesar lagi di dalamnya.
    pub fn then(&self, x: f64, y: f64, turn: f64, by: f64) -> Move {
        let (x, y) = self.at(x, y);
        Move { by: self.by * by, turn: self.turn + turn, x, y }
    }
    pub fn path(&self, d: &str) -> Vec<Step> {
        steps(d).into_iter().map(|s| match s {
            Step::Move(x, y) => {
                let (x, y) = self.at(x, y);
                Step::Move(x, y)
            }
            Step::Line(x, y) => {
                let (x, y) = self.at(x, y);
                Step::Line(x, y)
            }
            Step::Curve(a, b, c, d, x, y) => {
                let ((a, b), (c, d), (x, y)) = (self.at(a, b), self.at(c, d), self.at(x, y));
                Step::Curve(a, b, c, d, x, y)
            }
            Step::Close => Step::Close,
        }).collect()
    }
}

/// Kotak: kiri, atas, kanan, bawah.
pub type Room = (f64, f64, f64, f64);
pub fn room(all: &[Step]) -> Option<Room> {
    let mut r: Option<Room> = None;
    let mut see = |x: f64, y: f64| {
        let (a, b, c, d) = r.unwrap_or((x, y, x, y));
        r = Some((a.min(x), b.min(y), c.max(x), d.max(y)));
    };
    for s in all {
        match *s {
            Step::Move(x, y) | Step::Line(x, y) => see(x, y),
            Step::Curve(a, b, c, d, x, y) => {
                see(a, b);
                see(c, d);
                see(x, y);
            }
            Step::Close => {}
        }
    }
    r
}
pub fn meet(a: Room, b: Room) -> Room {
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_add_up_from_the_outside_in() {
        let m = Move::NONE.then(10.0, 20.0, 0.0, 2.0).then(5.0, 5.0, 90.0, 1.0);
        let (x, y) = m.at(3.0, 0.0);
        assert!((x - 20.0).abs() < 1e-9 && (y - 36.0).abs() < 1e-9, "{x} {y}");
    }

    #[test]
    fn arcs_become_curves() {
        let all = steps("M10 0A10 10 0 0 1 20 10H0Z");
        assert!(matches!(all[1], Step::Curve(..)) && all.last() == Some(&Step::Close));
        let (a, b, c, d) = room(&all).unwrap();
        assert!((a, b, c, d) == (0.0, 0.0, 20.0, 10.0), "{a} {b} {c} {d}");
        assert_eq!(steps("M0 0Lx"), [Step::Move(0.0, 0.0)]);
        assert!(steps("M0 0a1e200 1e200 0 0 1 9 9").is_empty() && steps("M0 0a1 12345678901 0 0 1 9 9").is_empty());
        assert!(steps("M0.12345678901234 0a999999999.12345678901 1.00000000001 0 0 1 9 9").len() < 60);
    }
}
