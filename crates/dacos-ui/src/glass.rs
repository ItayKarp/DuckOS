//! Frosted glass without a GPU: soft pictures made once and then only moved.
//!
//! The panel that is pulled down lies on a blurred picture of the screen it
//! covers, and Now Playing on a glow in the colour of the album. Both are
//! made here the same way: a small field of colour, a quarter of the panel's
//! size each way, blurred or painted at that size, then enlarged smoothly
//! and dithered to the panel's 16-bit colours. Blurring the small field is
//! about 25 times less work than blurring the screen, and what is lost is
//! only the detail a blur takes away.
//!
//! Dithering matters as much as the blur: the panel has 32 levels of red and
//! blue, and a dark, slow gradient without it is a row of visible steps.
//!
//! Whole-number arithmetic throughout, so the player and the Mac make the
//! same pixels.

use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

use crate::{HEIGHT, WIDTH, rgb565_to_rgb888};

/// How many panel pixels one point of the field stands for, each way.
const CELL: usize = 4;
const FIELD_W: usize = WIDTH / CELL;
const FIELD_H: usize = HEIGHT / CELL;

/// Full brightness in a field: 12 bits a colour, so that nothing is lost to
/// rounding before the dither.
const FULL: i32 = 4095;

/// How far the blur reaches in one pass, in points of the field. Three
/// passes of a box this wide are close to a true Gaussian blur of about 18
/// panel pixels.
const BLUR_REACH: usize = 4;
const BLUR_PASSES: usize = 3;

/// Red, green and blue, 0 to [`FULL`] each.
type Field = Vec<[i32; 3]>;

/// The order in which the pixels of a 4 by 4 square round up.
const DITHER: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];

/// A card of clear glass lying on the frosted one, in panel pixels.
///
/// The cards are painted here and not by the toolkit, which would work out
/// a see-through gradient in the panel's 16 bits: on a dark, soft ground
/// that shows as green and grey bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Card {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub radius: usize,
}

/// A screen seen through dark frosted glass. The small field is kept beside
/// the picture, so that cards can be laid on it and changed.
pub(crate) struct Frost {
    field: Field,
    /// The glass with nothing on it.
    pub bare: Vec<u16>,
}

impl Frost {
    /// The glass with `cards` on it. Only the rows that have a card are
    /// worked out; the others are the bare glass's.
    pub fn paint(&self, cards: &[Card]) -> Vec<u16> {
        let mut out = self.bare.clone();
        enlarge(&self.field, cards, &mut out);
        out
    }
}

/// `screen` seen through dark frosted glass.
pub(crate) fn frost(screen: &[u16]) -> Frost {
    let mut field = shrink(screen);
    for _ in 0..BLUR_PASSES {
        blur_lines(&mut field, FIELD_H, FIELD_W, FIELD_W, 1);
        blur_lines(&mut field, FIELD_W, FIELD_H, 1, FIELD_W);
    }
    for point in &mut field {
        *point = smoke(*point);
    }
    let mut bare = vec![0; WIDTH * HEIGHT];
    enlarge(&field, &[], &mut bare);
    Frost { field, bare }
}

/// The glass itself: it deepens colours, as a phone's does, so that they
/// survive the blur; darkens them, so that white text is easy to read over
/// anything; and is never quite black, so that it reads as a material.
fn smoke(colour: [i32; 3]) -> [i32; 3] {
    const BODY: [i32; 3] = [330, 340, 400];
    let grey = (colour[0] * 5 + colour[1] * 9 + colour[2] * 2) / 16;
    let mut out = [0; 3];
    for ((out, c), body) in out.iter_mut().zip(colour).zip(BODY) {
        let deeper = grey + (c - grey) * 7 / 4;
        // Dark things let through are kept; bright ones (a white title, a
        // full row of text) are held back more.
        let held = deeper.clamp(0, FULL) / 2;
        *out = (body + held - held * held / (3 * FULL)).min(FULL);
    }
    out
}

/// A glow in the album's colour, for Now Playing: one colour, brightest at
/// the top, sinking evenly to near black under the controls, with a soft
/// shadow around the art.
///
/// `art` is the square the art covers: its left, its top and its size, in
/// panel pixels.
pub(crate) fn glow(tint: [u8; 3], art: (i32, i32, i32)) -> Vec<u16> {
    let colour = tint.map(|c| i32::from(c) * 16);
    let mut field = vec![[0; 3]; FIELD_W * FIELD_H];
    for (at, point) in field.iter_mut().enumerate() {
        let x = (at % FIELD_W * CELL + CELL / 2) as i32;
        let y = (at / FIELD_W * CELL + CELL / 2) as i32;
        // Far wider than the screen, so that it is light, not a lamp.
        let level = light((x - 120) / 2, y + 40, 420);
        let shadow = shadow(x, y, art);
        for (c, point) in point.iter_mut().enumerate() {
            // White text lies on this, so it is never bright.
            *point = (90 + colour[c] * level / 1024 * 9 / 16) * shadow / 256;
        }
    }
    let mut out = vec![0; WIDTH * HEIGHT];
    enlarge(&field, &[], &mut out);
    out
}

/// Colours that run into each other over the whole screen, each from its own
/// corner. Under the two lines of text (`SongScreen` in app.slint) they are a
/// little darker.
pub(crate) fn colours(palette: &[[u8; 3]; 4]) -> Vec<u16> {
    // Where each is at its purest: none at the same height or side as the
    // next, so that it does not look like a pattern.
    const FROM: [(f32, f32); 4] = [(40.0, 50.0), (225.0, 275.0), (215.0, 20.0), (10.0, 240.0)];
    let mut field = vec![[0; 3]; FIELD_W * FIELD_H];
    for (at, point) in field.iter_mut().enumerate() {
        let x = (at % FIELD_W * CELL + CELL / 2) as f32;
        let y = (at / FIELD_W * CELL + CELL / 2) as f32;
        let parts = FROM.map(|(left, top)| {
            let away = (x - left).powi(2) + (y - top).powi(2);
            1.0 / (away + 2_500.0).powi(2)
        });
        let all: f32 = parts.iter().sum();
        let text = ((y - 165.0) / 40.0).clamp(0.0, 1.0);
        let level = (1.0 - 0.2 * text) * 16.0 / all;
        for (c, point) in point.iter_mut().enumerate() {
            let sum: f32 = (0..4).map(|n| parts[n] * f32::from(palette[n][c])).sum();
            *point = ((sum * level) as i32).min(FULL);
        }
    }
    let mut out = vec![0; WIDTH * HEIGHT];
    enlarge(&field, &[], &mut out);
    out
}

/// Lays `cards` on a finished picture, whatever it was made from.
pub(crate) fn lay(cards: &[Card], picture: &mut [u16]) {
    for card in cards {
        for y in 0..card.height {
            let dither = &DITHER[(card.y + y) % 4];
            let line = &mut picture[(card.y + y) * WIDTH + card.x..][..card.width];
            for (x, pixel) in line.iter_mut().enumerate() {
                let (light, round) = (card.light(x, y), dither[(card.x + x) % 4]);
                let p = i32::from(*pixel);
                // What is there is exact in 12 bits; what is added to it is
                // dithered like the rest.
                let lit = |c: i32, bits: i32| {
                    let c = c << (12 - bits);
                    c + (FULL - c) * light / 256
                };
                let red = ((lit(p >> 11, 5) + round * 8) >> 7).min(31);
                let green = ((lit((p >> 5) & 0x3f, 6) + round * 4) >> 6).min(63);
                let blue = ((lit(p & 0x1f, 5) + round * 8) >> 7).min(31);
                *pixel = (red << 11 | green << 5 | blue) as u16;
            }
        }
    }
}

/// How bright a round light is at `(dx, dy)` from its middle: 1024 there,
/// falling smoothly to 0 at `reach`.
fn light(dx: i32, dy: i32, reach: i32) -> i32 {
    let near = 1024 - (dx * dx + dy * dy) * 1024 / (reach * reach);
    let near = near.max(0);
    near * near / 1024
}

/// How much light is left near the art, in 256ths.
fn shadow(x: i32, y: i32, (left, top, size): (i32, i32, i32)) -> i32 {
    const REACH: i32 = 32;
    // The light comes from above, so the shadow lies a little lower.
    let y = y - 6;
    let outside = |v: i32, from: i32| (from - v).max(v - (from + size)).max(0);
    let (dx, dy) = (outside(x, left), outside(y, top));
    // Steep beside the art and level where it ends, so no edge is seen.
    let near = REACH - (dx * dx + dy * dy).isqrt().min(REACH);
    256 - 150 * near * near / (REACH * REACH)
}

/// The screen at a quarter of its size each way, every point the average of
/// the 16 pixels it stands for.
fn shrink(screen: &[u16]) -> Field {
    assert_eq!(screen.len(), WIDTH * HEIGHT);
    let mut field = vec![[0; 3]; FIELD_W * FIELD_H];
    for (y, line) in screen.as_chunks::<WIDTH>().0.iter().enumerate() {
        let points = &mut field[y / CELL * FIELD_W..][..FIELD_W];
        for (point, pixels) in points.iter_mut().zip(line.as_chunks::<CELL>().0) {
            for &p in pixels {
                let p = i32::from(p);
                point[0] += p >> 11;
                point[1] += (p >> 5) & 0x3f;
                point[2] += p & 0x1f;
            }
        }
    }
    const PIXELS: i32 = (CELL * CELL) as i32;
    for point in &mut field {
        point[0] = point[0] * FULL / (31 * PIXELS);
        point[1] = point[1] * FULL / (63 * PIXELS);
        point[2] = point[2] * FULL / (31 * PIXELS);
    }
    field
}

/// One pass of a box blur along `lines` lines of `len` points. `line_step`
/// is from one line to the next and `step` from one point to the next in it,
/// so the same code goes across and down. Past an end the last point repeats.
fn blur_lines(field: &mut Field, lines: usize, len: usize, line_step: usize, step: usize) {
    const BOX: i32 = (2 * BLUR_REACH + 1) as i32;
    let mut before = vec![[0; 3]; len];
    for line in 0..lines {
        let start = line * line_step;
        for (i, kept) in before.iter_mut().enumerate() {
            *kept = field[start + i * step];
        }
        let at = |i: isize| before[i.clamp(0, len as isize - 1) as usize];
        let reach = BLUR_REACH as isize;
        let mut sum = [0; 3];
        for i in -reach..=reach {
            for (sum, c) in sum.iter_mut().zip(at(i)) {
                *sum += c;
            }
        }
        for i in 0..len {
            field[start + i * step] = sum.map(|c| c / BOX);
            let (gone, next) = (at(i as isize - reach), at(i as isize + reach + 1));
            for c in 0..3 {
                sum[c] += next[c] - gone[c];
            }
        }
    }
}

/// The field at the panel's size, smooth between its points, in the panel's
/// own colours. With `cards`, only the rows they lie on are written.
fn enlarge(field: &Field, cards: &[Card], out: &mut [u16]) {
    let mut line = vec![[0; 3]; FIELD_W];
    let mut pixels = vec![[0; 3]; WIDTH];
    for (y, out) in out.as_chunks_mut::<WIDTH>().0.iter_mut().enumerate() {
        let mut here = cards.iter().filter(|card| card.has_row(y)).peekable();
        if !cards.is_empty() && here.peek().is_none() {
            continue;
        }
        let (above, below, part) = between(y, FIELD_H);
        let (above, below) = (
            &field[above * FIELD_W..][..FIELD_W],
            &field[below * FIELD_W..][..FIELD_W],
        );
        for ((line, a), b) in line.iter_mut().zip(above).zip(below) {
            for c in 0..3 {
                line[c] = a[c] * (8 - part) + b[c] * part;
            }
        }
        for (x, pixel) in pixels.iter_mut().enumerate() {
            let (left, right, part) = between(x, FIELD_W);
            let (l, r) = (&line[left], &line[right]);
            for c in 0..3 {
                // 12 bits a colour again, after two weights of eight.
                pixel[c] = (l[c] * (8 - part) + r[c] * part) >> 6;
            }
        }
        for card in here {
            let on_card = &mut pixels[card.x..card.x + card.width];
            for (x, pixel) in on_card.iter_mut().enumerate() {
                let light = card.light(x, y - card.y);
                for c in pixel {
                    *c += (FULL - *c) * light / 256;
                }
            }
        }
        let dither = &DITHER[y % 4];
        for (x, (out, [r, g, b])) in out.iter_mut().zip(&pixels).enumerate() {
            let round = dither[x % 4];
            let red = ((r + round * 8) >> 7).min(31);
            let green = ((g + round * 4) >> 6).min(63);
            let blue = ((b + round * 8) >> 7).min(31);
            *out = (red << 11 | green << 5 | blue) as u16;
        }
    }
}

impl Card {
    fn has_row(&self, y: usize) -> bool {
        (self.y..self.y + self.height).contains(&y)
    }

    /// How much white the card adds at `(x, y)` on it, in 256ths: light from
    /// above on its upper part, a thin bright rim, brightest along the top,
    /// and round corners with smooth edges.
    fn light(&self, x: usize, y: usize) -> i32 {
        let (height, down) = (self.height as i32, y as i32);
        let sheen = 34 + (24 * (height.min(70) - down).max(0)) / height.min(70);
        let rim = 58 + 62 * (height - down) / height;
        // How far in from the edge the middle of the pixel is, in 16ths.
        let in_x = (x.min(self.width - 1 - x) * 16 + 8) as i32;
        let in_y = (y.min(self.height - 1 - y) * 16 + 8) as i32;
        let radius = (self.radius * 16) as i32;
        let deep = if in_x < radius && in_y < radius {
            let (dx, dy) = (radius - in_x, radius - in_y);
            radius - (dx * dx + dy * dy).isqrt()
        } else {
            in_x.min(in_y)
        };
        let covered = (deep + 8).clamp(0, 16);
        // The rim is the outermost pixel, and runs softly into the rest.
        let on_rim = (24 - deep).clamp(0, 16);
        (sheen + (rim - sheen) * on_rim / 16) * covered / 16
    }
}

/// The two points of the field that pixel `at` lies between, and how far it
/// is towards the second, in eighths.
fn between(at: usize, points: usize) -> (usize, usize, i32) {
    // A point stands in the middle of its four pixels.
    let eighths = (2 * at + 1).saturating_sub(CELL);
    let first = eighths / 8;
    (
        (first).min(points - 1),
        (first + 1).min(points - 1),
        (eighths % 8) as i32,
    )
}

/// `frame` as the toolkit takes pictures. It draws this one back as exactly
/// the pixels it was made from.
pub(crate) fn picture(frame: &[u16]) -> Image {
    cut(frame, 0, 0, WIDTH, HEIGHT)
}

/// The part of a frame under a card.
pub(crate) fn part(frame: &[u16], card: &Card) -> Image {
    cut(frame, card.x, card.y, card.width, card.height)
}

fn cut(frame: &[u16], left: usize, top: usize, width: usize, height: usize) -> Image {
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width as u32, height as u32);
    let lines = frame.as_chunks::<WIDTH>().0.iter().skip(top);
    let pixels = lines.flat_map(|line| &line[left..left + width]);
    for (to, &from) in buffer.make_mut_slice().iter_mut().zip(pixels) {
        let [r, g, b] = rgb565_to_rgb888(from);
        *to = Rgb8Pixel { r, g, b };
    }
    Image::from_rgb8(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luma(p: u16) -> i32 {
        let [r, g, b] = rgb565_to_rgb888(p).map(i32::from);
        (r * 5 + g * 9 + b * 2) / 16
    }

    #[test]
    fn a_plain_screen_stays_plain_behind_the_glass() {
        for colour in [0x0000, 0xFFFF, 0x001F] {
            let out = frost(&[colour; WIDTH * HEIGHT]).paint(&[]);
            let (min, max) = out
                .iter()
                .map(|&p| luma(p))
                .fold((255, 0), |(a, b), l| (a.min(l), b.max(l)));
            assert!(max - min <= 10, "only the dither: {min}..{max}");
        }
    }

    #[test]
    fn glass_is_never_black_and_never_too_bright_for_white_text() {
        let black = frost(&[0x0000; WIDTH * HEIGHT]).paint(&[]);
        assert!(black.iter().all(|&p| luma(p) > 8));
        let white = frost(&[0xFFFF; WIDTH * HEIGHT]).paint(&[]);
        let brightest = white.iter().map(|&p| luma(p)).max().unwrap();
        assert!(brightest < 150, "{brightest}");
    }

    #[test]
    fn a_hard_edge_becomes_a_soft_one() {
        let screen: Vec<u16> = (0..WIDTH * HEIGHT)
            .map(|i| {
                if i % WIDTH < WIDTH / 2 {
                    0x0000
                } else {
                    0xFFFF
                }
            })
            .collect();
        let out = frost(&screen).paint(&[]);
        // Averaged over a few pixels, to see past the dither.
        let line = &out[160 * WIDTH..][..WIDTH];
        let smooth: Vec<i32> = line
            .windows(8)
            .map(|w| w.iter().map(|&p| luma(p)).sum::<i32>() / 8)
            .collect();
        let step = smooth.windows(2).map(|w| (w[1] - w[0]).abs()).max();
        assert!(step.unwrap() <= 8, "{step:?}");
        assert!(smooth[smooth.len() - 1] - smooth[0] > 60);
    }

    #[test]
    fn a_card_is_lighter_than_the_glass_with_round_corners_and_a_rim() {
        let card = Card {
            x: 6,
            y: 28,
            width: 228,
            height: 56,
            radius: 18,
        };
        let frost = frost(&[0x0000; WIDTH * HEIGHT]);
        let (bare, out) = (frost.paint(&[]), frost.paint(&[card]));
        let at = |x: usize, y: usize| luma(out[y * WIDTH + x]);
        // Outside it, and in its very corner, nothing changes.
        for (x, y) in [(5, 50), (120, 27), (120, 84), (6, 28), (233, 83)] {
            assert_eq!(out[y * WIDTH + x], bare[y * WIDTH + x], "{x},{y}");
        }
        assert!(at(120, 60) > luma(bare[60 * WIDTH + 120]) + 20);
        assert!(at(120, 28) > at(120, 32) + 20, "the rim along the top");
        assert!(at(120, 28) > at(120, 83) + 10, "is brighter than below");
        assert!(at(120, 32) > at(120, 80), "and so is the glass under it");
    }

    #[test]
    fn a_card_is_laid_on_a_finished_picture_and_touches_nothing_else() {
        let card = Card {
            x: 12,
            y: 255,
            width: 54,
            height: 54,
            radius: 17,
        };
        let before = glow([0x30, 0x60, 0xd0], (54, 47, 132));
        let mut after = before.clone();
        lay(&[card], &mut after);
        for (i, (&a, &b)) in after.iter().zip(&before).enumerate() {
            let (x, y) = (i % WIDTH, i / WIDTH);
            if !(12..66).contains(&x) || !(255..309).contains(&y) {
                assert_eq!(a, b, "{x},{y}");
            }
        }
        let at = |p: &[u16], x: usize, y: usize| luma(p[y * WIDTH + x]);
        assert!(at(&after, 39, 282) > at(&before, 39, 282) + 15);
        assert_eq!(after[255 * WIDTH + 12], before[255 * WIDTH + 12], "corner");
    }

    #[test]
    fn a_picture_holds_the_very_pixels_of_the_frame() {
        let frame: Vec<u16> = (0..WIDTH * HEIGHT).map(|i| (i * 7) as u16).collect();
        let buffer = picture(&frame).to_rgb8().unwrap();
        for (p, &from) in buffer.as_slice().iter().zip(&frame) {
            let back = u16::from(p.r >> 3) << 11 | u16::from(p.g >> 2) << 5 | u16::from(p.b >> 3);
            assert_eq!(back, from);
        }
    }

    #[test]
    fn the_glow_is_the_albums_colour_and_dark_under_the_controls() {
        let out = glow([0xff, 0x60, 0x20], (54, 47, 132));
        let [r, _, b] = rgb565_to_rgb888(out[30 * WIDTH + 200]);
        assert!(r > b && r > 80, "{r} {b}");
        let brightest = out.iter().map(|&p| luma(p)).max().unwrap();
        assert!(brightest < 160, "{brightest}");
        let bottom = out[300 * WIDTH..].iter().map(|&p| luma(p)).max().unwrap();
        assert!(bottom < 70, "{bottom}");
    }
}
