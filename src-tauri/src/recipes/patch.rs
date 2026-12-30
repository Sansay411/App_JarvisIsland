//! A small grey picture of the place that was clicked, and finding it again:
//! the only way to recognise a button in programs that draw everything
//! themselves (Blender, a canvas, a game).

use base64::Engine as _;
use serde::{Deserialize, Serialize};

pub const W: i32 = 64;
pub const H: i32 = 48;
/// Below this spread of brightness there is nothing to compare.
const FLAT: f32 = 5.0;
/// How alike two pictures of the same place are when nothing has changed much
/// (a highlight, a caret).
pub const SAME: f32 = 0.80;
/// The place has moved: it has to be nearly exact and the only one.
const MOVED: f32 = 0.92;
const ONLY: f32 = 0.04;

/// Grey pixels, row by row.
#[derive(Debug, Clone, PartialEq)]
pub struct Grey {
    pub w: i32,
    pub h: i32,
    pub px: Vec<u8>,
}

impl Grey {
    pub fn from_rgba(w: u32, h: u32, rgba: &[u8]) -> Grey {
        Grey {
            w: w as i32,
            h: h as i32,
            px: rgba
                .chunks_exact(4)
                .map(|p| {
                    ((u32::from(p[0]) * 77 + u32::from(p[1]) * 150 + u32::from(p[2]) * 29) >> 8)
                        as u8
                })
                .collect(),
        }
    }

    fn at(&self, x: i32, y: i32) -> f32 {
        f32::from(self.px[(y * self.w + x) as usize])
    }

    fn spread(&self) -> f32 {
        let n = self.px.len().max(1) as f32;
        let mean = self.px.iter().map(|&p| f32::from(p)).sum::<f32>() / n;
        let var = self
            .px
            .iter()
            .map(|&p| (f32::from(p) - mean).powi(2))
            .sum::<f32>();
        (var / n).sqrt()
    }

    /// Every `k`×`k` block as one pixel.
    fn smaller(&self, k: i32) -> Grey {
        let (w, h) = (self.w / k, self.h / k);
        let mut px = Vec::with_capacity((w * h).max(0) as usize);
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0.0;
                for dy in 0..k {
                    for dx in 0..k {
                        sum += self.at(x * k + dx, y * k + dy);
                    }
                }
                px.push((sum / (k * k) as f32) as u8);
            }
        }
        Grey { w, h, px }
    }

    /// How alike this and the piece of `other` at `(ox, oy)` are, -1..1,
    /// whatever the brightness (normalised cross-correlation).
    fn alike(&self, other: &Grey, ox: i32, oy: i32) -> f32 {
        let n = (self.w * self.h) as f32;
        let (mut a, mut b, mut aa, mut bb, mut ab) = (0.0f32, 0.0, 0.0, 0.0, 0.0);
        for y in 0..self.h {
            let mine = &self.px[(y * self.w) as usize..((y + 1) * self.w) as usize];
            let start = ((oy + y) * other.w + ox) as usize;
            for (p, q) in mine.iter().zip(&other.px[start..start + self.w as usize]) {
                let (p, q) = (f32::from(*p), f32::from(*q));
                a += p;
                b += q;
                aa += p * p;
                bb += q * q;
                ab += p * q;
            }
        }
        let (va, vb) = (aa - a * a / n, bb - b * b / n);
        if va < 1.0 || vb < 1.0 {
            return 0.0;
        }
        (ab - a * b / n) / (va * vb).sqrt()
    }

    /// The best places for `self` in `scene`, best first.
    fn best(&self, scene: &Grey, step: i32, keep: usize) -> Vec<(f32, i32, i32)> {
        let mut out: Vec<(f32, i32, i32)> = Vec::new();
        let mut y = 0;
        while y + self.h <= scene.h {
            let mut x = 0;
            while x + self.w <= scene.w {
                let s = self.alike(scene, x, y);
                // Neighbours of one place count as that place.
                let near = out.iter().position(|(_, ox, oy)| {
                    (ox.abs_diff(x) as i32) < self.w / 3 && (oy.abs_diff(y) as i32) < self.h / 3
                });
                match near {
                    Some(i) if s > out[i].0 => out[i] = (s, x, y),
                    Some(_) => {}
                    None if out.len() < keep || out.last().is_some_and(|l| s > l.0) => {
                        out.push((s, x, y));
                        out.sort_by(|a, b| b.0.total_cmp(&a.0));
                        out.truncate(keep);
                    }
                    None => {}
                }
                x += step;
            }
            y += step;
        }
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        out
    }
}

/// The picture around a click; `(cx, cy)` is the click inside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    w: i32,
    h: i32,
    cx: i32,
    cy: i32,
    #[serde(with = "packed")]
    px: Vec<u8>,
}

mod packed {
    use super::*;
    pub fn serialize<S: serde::Serializer>(px: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(px))
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let s = String::deserialize(d)?;
        base64::engine::general_purpose::STANDARD
            .decode(s)
            .map_err(serde::de::Error::custom)
    }
}

/// What came of looking for a patch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Match {
    /// The click goes here, in pixels of the scene.
    At(i32, i32),
    /// The patch is one even colour: it says nothing.
    Flat,
    Nowhere,
}

impl Patch {
    pub fn new(grey: Grey, cx: i32, cy: i32) -> Option<Patch> {
        let whole = grey.px.len() == (grey.w * grey.h) as usize;
        (whole && grey.w >= 16 && grey.h >= 16).then_some(Patch {
            w: grey.w,
            h: grey.h,
            cx,
            cy,
            px: grey.px,
        })
    }

    fn grey(&self) -> Option<Grey> {
        (self.w >= 16 && self.h >= 16 && self.px.len() == (self.w * self.h) as usize).then(|| {
            Grey {
                w: self.w,
                h: self.h,
                px: self.px.clone(),
            }
        })
    }

    /// Looks where the click was, `(x, y)` in the scene, then everywhere.
    pub fn find(&self, scene: &Grey, x: i32, y: i32) -> Match {
        let Some(me) = self.grey() else {
            return Match::Flat;
        };
        let flat = me.spread() < FLAT;
        if scene.px.len() != (scene.w * scene.h) as usize || scene.w < me.w || scene.h < me.h {
            return Match::Nowhere;
        }
        let (px, py) = (x - self.cx, y - self.cy);
        let mut near: Option<(f32, i32, i32)> = None;
        for dy in -10..=10 {
            for dx in -10..=10 {
                let (ox, oy) = (px + dx, py + dy);
                if ox < 0 || oy < 0 || ox + me.w > scene.w || oy + me.h > scene.h {
                    continue;
                }
                if flat {
                    if dx == 0 && dy == 0 {
                        // Still empty there: the same empty place.
                        let mut piece = Vec::with_capacity(me.px.len());
                        for row in 0..me.h {
                            let s = ((oy + row) * scene.w + ox) as usize;
                            piece.extend_from_slice(&scene.px[s..s + me.w as usize]);
                        }
                        let piece = Grey {
                            w: me.w,
                            h: me.h,
                            px: piece,
                        };
                        return if piece.spread() < FLAT * 2.0 {
                            Match::Flat
                        } else {
                            Match::Nowhere
                        };
                    }
                    continue;
                }
                let s = me.alike(scene, ox, oy);
                if near.is_none_or(|n| s > n.0) {
                    near = Some((s, ox, oy));
                }
            }
        }
        if flat {
            return Match::Flat;
        }
        if let Some((s, ox, oy)) = near.filter(|n| n.0 >= SAME) {
            let _ = s;
            return Match::At(ox + self.cx, oy + self.cy);
        }
        self.anywhere(&me, scene)
    }

    fn anywhere(&self, me: &Grey, scene: &Grey) -> Match {
        const K: i32 = 4;
        let rough = me.smaller(K).best(&scene.smaller(K), 1, 10);
        let mut exact: Vec<(f32, i32, i32)> = Vec::new();
        for (s, x, y) in rough {
            if s < 0.6 {
                continue;
            }
            let mut top = (f32::MIN, 0, 0);
            for dy in -K..=K {
                for dx in -K..=K {
                    let (ox, oy) = (x * K + dx, y * K + dy);
                    if ox < 0 || oy < 0 || ox + me.w > scene.w || oy + me.h > scene.h {
                        continue;
                    }
                    let s = me.alike(scene, ox, oy);
                    if s > top.0 {
                        top = (s, ox, oy);
                    }
                }
            }
            exact.push(top);
        }
        exact.sort_by(|a, b| b.0.total_cmp(&a.0));
        match exact.as_slice() {
            [first, rest @ ..]
                if first.0 >= MOVED && rest.first().is_none_or(|r| r.0 < first.0 - ONLY) =>
            {
                Match::At(first.1 + self.cx, first.2 + self.cy)
            }
            _ => Match::Nowhere,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A dark window with noise-like icons, each different.
    fn scene(icons: &[(i32, i32, u32)]) -> Grey {
        let (w, h) = (900, 600);
        let mut px = vec![40u8; (w * h) as usize];
        for &(x, y, seed) in icons {
            let mut n = seed;
            for by in 0..8 {
                for bx in 0..10 {
                    n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    let v = ((n >> 16) & 0xff) as u8;
                    for dy in 0..5 {
                        for dx in 0..5 {
                            px[((y + by * 5 + dy) * w + x + bx * 5 + dx) as usize] = v;
                        }
                    }
                }
            }
        }
        Grey { w, h, px }
    }

    fn cut(s: &Grey, x: i32, y: i32) -> Patch {
        let mut px = Vec::new();
        for dy in 0..H {
            let at = ((y - H / 2 + dy) * s.w + x - W / 2) as usize;
            px.extend_from_slice(&s.px[at..at + W as usize]);
        }
        Patch::new(Grey { w: W, h: H, px }, W / 2, H / 2).unwrap()
    }

    #[test]
    fn a_button_is_found_where_it_was_and_where_it_has_moved() {
        let before = scene(&[(100, 100, 7), (300, 100, 8), (500, 300, 9)]);
        let p = cut(&before, 325, 120);
        assert_eq!(p.find(&before, 325, 120), Match::At(325, 120));
        // The whole row is 143 px lower and 60 to the right now.
        let after = scene(&[(160, 243, 7), (360, 243, 8), (560, 443, 9)]);
        assert_eq!(p.find(&after, 325, 120), Match::At(385, 263));
    }

    #[test]
    fn a_missing_or_repeated_button_is_not_guessed() {
        let before = scene(&[(100, 100, 7), (300, 100, 8)]);
        let p = cut(&before, 325, 120);
        let gone = scene(&[(100, 100, 7), (300, 100, 55)]);
        assert_eq!(p.find(&gone, 325, 120), Match::Nowhere);
        let twice = scene(&[(100, 300, 8), (500, 300, 8)]);
        assert_eq!(p.find(&twice, 325, 120), Match::Nowhere);
    }

    #[test]
    fn an_empty_canvas_says_nothing_and_a_filled_one_says_no() {
        let empty = scene(&[]);
        let p = cut(&empty, 400, 300);
        assert_eq!(p.find(&empty, 400, 300), Match::Flat);
        let drawn = scene(&[(380, 280, 3)]);
        assert_eq!(p.find(&drawn, 400, 300), Match::Nowhere);
    }

    #[test]
    fn brightness_does_not_matter_and_it_survives_saving() {
        let before = scene(&[(300, 100, 8)]);
        let p = cut(&before, 325, 120);
        let mut lit = before.clone();
        for v in &mut lit.px {
            *v = (f32::from(*v) * 0.8 + 30.0) as u8;
        }
        assert_eq!(p.find(&lit, 325, 120), Match::At(325, 120));
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Patch>(&json).unwrap(), p);
    }
}
