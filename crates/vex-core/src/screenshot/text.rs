//! Text recognition around the recogniser itself (which is part of Windows): getting a picture into a shape it reads well
//! and turning the words it found back into lines and paragraphs. Pure, so it is tested here.

use crate::clipboard::image::{thumbnail, RawImage};
use serde::Serialize;

/// The recogniser refuses very small pictures; anything smaller gets a border in its own background colour.
const MIN_EDGE: u32 = 64;
/// Enlarging helps with the small text of a normal display, but not beyond this many pixels.
const MAX_ENLARGED: u64 = 12_000_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Where something is in a picture, as parts of its width and height (0 to 1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, serde::Deserialize)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A word on the picture. Words are in reading order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WordAt {
    pub text: String,
    #[serde(flatten)]
    pub area: Area,
    pub line: usize,
    /// Written without a space before it (Chinese, Japanese).
    pub glued: bool,
}

/// What a picture's text turned into.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Recognized {
    pub text: String,
    pub words: usize,
    #[serde(skip)]
    pub at: Vec<WordAt>,
}

/// A copy of the picture the recogniser can read, and how to get back from places in it to the original.
pub struct Prepared {
    pub image: RawImage,
    /// Size of the original inside `image`, and the border left of and above it.
    inner: (f32, f32),
    border: (f32, f32),
}

impl Prepared {
    pub fn area(&self, x: f32, y: f32, w: f32, h: f32) -> Area {
        let part = |v: f32, border: f32, size: f32| ((v - border) / size).clamp(0.0, 1.0);
        let (x0, y0) = (part(x, self.border.0, self.inner.0), part(y, self.border.1, self.inner.1));
        Area { x: x0, y: y0, w: part(x + w, self.border.0, self.inner.0) - x0, h: part(y + h, self.border.1, self.inner.1) - y0 }
    }
}

/// Not above the recogniser's size limit, not tiny, and enlarged when there is room.
pub fn prepare(img: &RawImage, max_edge: u32) -> Prepared {
    let edge = img.width.max(img.height);
    let doubled = u64::from(img.width) * u64::from(img.height) * 4;
    let inner = if edge > max_edge {
        thumbnail(img, max_edge)
    } else if edge * 2 <= max_edge && doubled <= MAX_ENLARGED {
        double(img)
    } else {
        img.clone()
    };
    let (w, h) = (inner.width, inner.height);
    let border = |n: u32| (n.max(MIN_EDGE).saturating_sub(n) / 2) as f32;
    Prepared { inner: (w as f32, h as f32), border: (border(w), border(h)), image: pad(inner) }
}

/// Twice the size, with the new pixels blended from their neighbours.
fn double(img: &RawImage) -> RawImage {
    let (w, h) = (img.width as usize, img.height as usize);
    let at = |x: usize, y: usize, c: usize| u32::from(img.rgba[(y.min(h - 1) * w + x.min(w - 1)) * 4 + c]);
    let mut rgba = Vec::with_capacity(w * h * 16);
    for y in 0..h * 2 {
        for x in 0..w * 2 {
            let (x0, y0, x1, y1) = (x / 2, y / 2, x / 2 + x % 2, y / 2 + y % 2);
            for c in 0..4 {
                rgba.push(((at(x0, y0, c) + at(x1, y0, c) + at(x0, y1, c) + at(x1, y1, c) + 2) / 4) as u8);
            }
        }
    }
    RawImage { width: img.width * 2, height: img.height * 2, rgba }
}

fn pad(img: RawImage) -> RawImage {
    let (nw, nh) = (img.width.max(MIN_EDGE), img.height.max(MIN_EDGE));
    if (nw, nh) == (img.width, img.height) {
        return img;
    }
    let (left, top) = (((nw - img.width) / 2) as usize, ((nh - img.height) / 2) as usize);
    let mut rgba = img.rgba[..4].repeat(nw as usize * nh as usize);
    let row = img.width as usize * 4;
    for (y, src) in img.rgba.chunks_exact(row).enumerate() {
        let start = ((top + y) * nw as usize + left) * 4;
        rgba[start..start + row].copy_from_slice(src);
    }
    RawImage { width: nw, height: nh, rgba }
}

/// Scripts written without spaces between words. The recogniser returns their characters as separate words.
fn unspaced(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}')
}

/// Lines in the order they were recognised, with an empty line where the picture has a clear gap.
pub fn layout(lines: &[Vec<Word>], place: &Prepared) -> Recognized {
    let mut text = String::new();
    let mut at: Vec<WordAt> = Vec::new();
    let mut row = 0;
    let mut last: Option<(f32, f32)> = None; // bottom, height
    for line in lines {
        let top = line.iter().map(|w| w.y).fold(f32::INFINITY, f32::min);
        let bottom = line.iter().map(|w| w.y + w.h).fold(0.0, f32::max);
        let mut out = String::new();
        for w in line.iter().filter(|w| !w.text.trim().is_empty()) {
            let t = w.text.trim();
            let glued = out.chars().last().is_some_and(unspaced) && t.chars().next().is_some_and(unspaced);
            if !out.is_empty() && !glued {
                out.push(' ');
            }
            out.push_str(t);
            at.push(WordAt { text: t.to_string(), area: place.area(w.x, w.y, w.w, w.h), line: row, glued });
        }
        if out.is_empty() {
            continue;
        }
        if let Some((prev_bottom, prev_h)) = last {
            text.push('\n');
            if top - prev_bottom > prev_h.max(bottom - top) * 0.9 {
                text.push('\n');
            }
        }
        text.push_str(&out);
        last = Some((bottom, bottom - top));
        row += 1;
    }
    Recognized { text, words: at.len(), at }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(w: u32, h: u32, v: u8) -> RawImage {
        RawImage { width: w, height: h, rgba: [v, v, v, 255].repeat((w * h) as usize) }
    }
    fn line(y: f32, words: &[&str]) -> Vec<Word> {
        words.iter().map(|t| Word { text: t.to_string(), x: 0.0, y, w: 10.0, h: 10.0 }).collect()
    }

    fn layout(lines: &[Vec<Word>]) -> Recognized {
        super::layout(lines, &prepare(&flat(100, 100, 255), 150))
    }

    fn prepared(img: &RawImage, max: u32) -> RawImage {
        prepare(img, max).image
    }

    #[test]
    fn pictures_are_enlarged_padded_or_reduced_to_fit() {
        let p = prepared(&flat(300, 100, 9), 10_000);
        assert_eq!((p.width, p.height), (600, 200));
        let p = prepared(&flat(20, 8, 200), 10_000);
        assert_eq!((p.width, p.height), (64, 64), "tiny pictures get a border");
        assert!(p.rgba.chunks(4).all(|c| c == [200, 200, 200, 255]), "in their own background colour");
        let p = prepared(&flat(3000, 100, 9), 2_600);
        assert!(p.width == 2_600 && p.height >= 64, "{}x{}", p.width, p.height);
        let p = prepared(&flat(4000, 2000, 9), 10_000);
        assert_eq!((p.width, p.height), (4000, 2000), "a 4K capture is not enlarged");
        for (w, h) in [(1, 1), (1, 5000), (5000, 1), (63, 65)] {
            let p = prepared(&flat(w, h, 1), 2_600);
            assert_eq!(p.rgba.len(), (p.width * p.height * 4) as usize, "{w}x{h}");
            assert!(p.width <= 2_600 && p.height <= 2_600);
        }
    }

    #[test]
    fn words_are_found_again_on_the_original_picture() {
        // doubled: 300 wide becomes 600
        let a = prepare(&flat(300, 100, 9), 10_000).area(60.0, 20.0, 120.0, 40.0);
        assert!([a.x - 0.1, a.y - 0.1, a.w - 0.2, a.h - 0.2].iter().all(|d| d.abs() < 1e-5), "{a:?}");
        // 20 x 8 is doubled to 40 x 16 and centred in 64 x 64
        let a = prepare(&flat(20, 8, 9), 10_000).area(12.0, 24.0, 40.0, 16.0);
        assert_eq!((a.x, a.y, a.w, a.h), (0.0, 0.0, 1.0, 1.0));
        // what the recogniser places outside is cut to the picture
        let a = prepare(&flat(300, 100, 9), 10_000).area(-10.0, 190.0, 1000.0, 40.0);
        assert!(a.x == 0.0 && a.w == 1.0 && (a.y + a.h - 1.0).abs() < 1e-6, "{a:?}");
        let r = layout(&[line(0.0, &["東", "京", "VEX"]), line(5.0, &[" "]), line(20.0, &["b"])]);
        assert_eq!(r.at.iter().map(|w| (w.line, w.glued)).collect::<Vec<_>>(), [(0, false), (0, true), (0, false), (1, false)]);
    }

    #[test]
    fn doubling_blends_between_pixels() {
        let img = RawImage { width: 2, height: 1, rgba: vec![0, 0, 0, 255, 100, 100, 100, 255] };
        let d = double(&img);
        assert_eq!(d.rgba.chunks(4).take(4).map(|p| p[0]).collect::<Vec<_>>(), [0, 50, 100, 100]);
    }

    #[test]
    fn lines_and_paragraphs_survive() {
        let r = layout(&[line(0.0, &["Hello", "world"]), line(13.0, &["second", "line"]), line(50.0, &["New", "paragraph"])]);
        assert_eq!(r.text, "Hello world\nsecond line\n\nNew paragraph");
        assert_eq!(r.words, 6);
        assert_eq!(layout(&[]), Recognized { text: String::new(), words: 0, at: vec![] });
        assert_eq!(layout(&[line(0.0, &[" ", ""]), line(12.0, &["a"])]).text, "a", "empty lines leave nothing behind");
        assert_eq!(layout(&[line(100.0, &["column", "one"]), line(0.0, &["column", "two"])]).text, "column one\ncolumn two", "moving up to a new column is no gap");
    }

    #[test]
    fn scripts_without_spaces_are_not_broken_up() {
        assert_eq!(layout(&[line(0.0, &["東", "京", "に", "VEX", "が"])]).text, "東京に VEX が");
        assert_eq!(layout(&[line(0.0, &["한국어", "문장"])]).text, "한국어 문장");
    }
}
