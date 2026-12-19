//! What the panel shows while DACOS starts: its logo, a flower of six looped
//! petals, drawn one petal after another.
//!
//! The drawing is the owner's (`ui/logo.svg`), and the way it moves is their
//! web loader's: a petal is drawn along its length in 260 ms, and as the next
//! one starts the one before it fades away, round and round. When the host
//! says the rest of DACOS is ready ([`Boot::finish`]) the petals that are
//! missing are drawn in, the whole logo is held for a moment, and the host
//! moves on to the home screen ([`crate::Ui::appear_from`]).
//!
//! Nothing here needs the toolkit: the film has to run before the interface
//! exists, while the library is being read. Each petal is turned once into a
//! list of the pixels it covers, with how far along the stroke the pen is
//! when it first reaches each one, so a frame is a few thousand pixel mixes
//! and no geometry. Time only moves when the host says so, as in [`crate::Ui`].

use crate::{HEIGHT, WIDTH};

/// How long one petal takes to draw.
pub const DRAW_MS: u64 = 260;
/// How long a petal takes to fade once the next one starts.
pub const FADE_MS: u64 = 180;
/// The pause between one petal and the next.
pub const GAP_MS: u64 = 52;
/// The pause after the last petal has gone, before the first is drawn again.
pub const REST_MS: u64 = 200;
/// From one petal's start to the next one's.
pub const STEP_MS: u64 = DRAW_MS + GAP_MS;
/// All six petals drawn, once.
pub const PASS_MS: u64 = PETALS as u64 * STEP_MS;
/// One whole round, back to an empty flower.
pub const LOOP_MS: u64 = PASS_MS + FADE_MS + REST_MS;
/// At the end, the gap between one missing petal starting and the next.
pub const BLOOM_STAGGER_MS: u64 = 70;
/// From the end of the loop to the whole logo being drawn.
pub const BLOOM_MS: u64 = (PETALS as u64 - 2) * BLOOM_STAGGER_MS + DRAW_MS;
/// How long the whole logo is held before the film is over.
pub const HOLD_MS: u64 = 500;

const PETALS: usize = 6;

/// The colour behind the flower.
const BACKGROUND: [u8; 3] = [0x0D, 0x0D, 0x12];

/// Panel pixels per unit of the drawing, and where the drawing's hub
/// (400, 400) sits on the panel. The flower comes out 176 pixels wide and
/// 214 tall, with the same margin above and below.
const SCALE: f32 = 0.42;
/// The petals are drawn this much of the width the drawing gives them: the
/// owner found the drawing's own strokes a little heavy on the panel. At
/// three quarters the wide ones are 5.7 pixels across and the narrow 4.7.
const STROKE: f32 = 0.75;
const HUB: [f32; 2] = [120.0, 165.0];

/// The pen is put down this often along a stroke, in panel pixels. At half a
/// pixel the edge is within a hundredth of a pixel of the true curve.
const SPACING: f32 = 0.5;
/// Straight pieces each curve of a petal is cut into before it is walked.
const CURVE_STEPS: usize = 48;
/// Parts of a pixel that lengths along a stroke are counted in.
const SUB: u32 = 64;

/// One petal as drawn: a start point and three curves (three points each),
/// in the drawing's own units.
struct Petal {
    path: [[f32; 2]; 10],
    color: [u8; 3],
    width: f32,
    opacity: f32,
    /// The dot at the petal's tip: where, its colour and its centre's colour.
    dot: [f32; 2],
    dot_color: [u8; 3],
    dot_core: [u8; 3],
}

#[rustfmt::skip]
const FLOWER: [Petal; PETALS] = [
    Petal {
        path: [[400.0, 388.0], [310.0, 310.0], [270.0, 210.0], [330.0, 168.0], [368.0, 142.0],
               [405.0, 165.0], [405.0, 210.0], [405.0, 248.0], [396.0, 290.0], [396.0, 388.0]],
        color: [0x7F, 0x96, 0x7D], width: 18.0, opacity: 0.95,
        dot: [345.0, 168.0], dot_color: [0xA4, 0xAE, 0x86], dot_core: [0xE1, 0xDE, 0xC2],
    },
    Petal {
        path: [[408.0, 390.0], [470.0, 300.0], [520.0, 215.0], [488.0, 168.0], [462.0, 132.0],
               [428.0, 155.0], [428.0, 198.0], [428.0, 238.0], [408.0, 280.0], [404.0, 388.0]],
        color: [0x91, 0x85, 0xA8], width: 18.0, opacity: 0.85,
        dot: [478.0, 162.0], dot_color: [0xB1, 0xA6, 0xC1], dot_core: [0xE3, 0xDD, 0xEA],
    },
    Petal {
        path: [[412.0, 400.0], [510.0, 370.0], [588.0, 370.0], [594.0, 408.0], [600.0, 442.0],
               [568.0, 465.0], [530.0, 460.0], [495.0, 455.0], [455.0, 432.0], [404.0, 412.0]],
        color: [0xA8, 0x79, 0x78], width: 15.0, opacity: 0.75,
        dot: [592.0, 408.0], dot_color: [0xC3, 0x9A, 0x91], dot_core: [0xE8, 0xD4, 0xC9],
    },
    Petal {
        path: [[404.0, 414.0], [466.0, 492.0], [490.0, 574.0], [450.0, 608.0], [420.0, 634.0],
               [390.0, 614.0], [390.0, 572.0], [390.0, 535.0], [400.0, 490.0], [396.0, 414.0]],
        color: [0xA6, 0x8D, 0x5F], width: 18.0, opacity: 0.95,
        dot: [452.0, 606.0], dot_color: [0xC9, 0x9B, 0x19], dot_core: [0xC9, 0x9B, 0x19],
    },
    Petal {
        path: [[396.0, 412.0], [335.0, 488.0], [305.0, 565.0], [340.0, 602.0], [365.0, 628.0],
               [398.0, 610.0], [400.0, 568.0], [402.0, 532.0], [398.0, 492.0], [400.0, 414.0]],
        color: [0x71, 0x8D, 0x9B], width: 18.0, opacity: 0.85,
        dot: [342.0, 600.0], dot_color: [0x9E, 0xB1, 0xB5], dot_core: [0xDC, 0xE1, 0xDD],
    },
    Petal {
        path: [[390.0, 402.0], [300.0, 378.0], [222.0, 380.0], [210.0, 414.0], [198.0, 448.0],
               [228.0, 470.0], [265.0, 462.0], [300.0, 455.0], [348.0, 432.0], [396.0, 406.0]],
        color: [0xA9, 0x6F, 0x62], width: 15.0, opacity: 0.75,
        dot: [210.0, 414.0], dot_color: [0xC2, 0x8F, 0x7D], dot_core: [0xE5, 0xC5, 0xB4],
    },
];

/// The hub, from the outside in: radius, colour, opacity.
const HUB_RINGS: [(f32, [u8; 3], f32); 4] = [
    (28.0, [0xC8, 0xBF, 0xA8], 0.2),
    (18.0, [0xA9, 0x9A, 0x78], 0.25),
    (12.0, [0x8C, 0x78, 0x60], 0.9),
    (5.0, [0xF0, 0xE7, 0xD2], 1.0),
];
const DOT_RADIUS: f32 = 7.0;
const DOT_OPACITY: f32 = 0.9;
const DOT_CORE_RADIUS: f32 = 3.0;
const DOT_CORE_OPACITY: f32 = 0.8;

/// A petal ready to draw.
struct Stroke {
    /// Every pixel the finished stroke touches: which one, how much of it is
    /// covered (0 to 255), and how far along the stroke the pen is when it
    /// first reaches it, in 64ths of a pixel.
    pixels: Vec<(u32, u8, u16)>,
    /// The stroke's whole length, in 64ths of a pixel.
    length: u32,
    color: [u8; 3],
    /// 0 to 256.
    opacity: u32,
}

/// One pixel of the parts that never move (the hub and the tip dots).
struct Spot {
    index: u32,
    color: [u8; 3],
    /// 0 to 256.
    alpha: u16,
}

/// The film. Make one, [`advance`](Boot::advance) it at frame rate and show
/// [`frame`](Boot::frame) whenever it changed.
pub struct Boot {
    clock_ms: u64,
    /// When the loop gives way to the ending, once that is known.
    bloom_at: Option<u64>,
    strokes: Vec<Stroke>,
    spots: Vec<Spot>,
    frame: Vec<u16>,
    /// What each petal looked like in the frame as last drawn.
    drawn: Option<[(u32, u32); PETALS]>,
}

impl Default for Boot {
    fn default() -> Self {
        Self::new()
    }
}

impl Boot {
    pub fn new() -> Boot {
        let mut scratch = Scratch::new();
        let strokes = FLOWER.iter().map(|p| scratch.stroke(p)).collect();
        let mut spots = Vec::new();
        for (radius, color, opacity) in HUB_RINGS {
            disc(&mut spots, [400.0, 400.0], radius, color, opacity);
        }
        for petal in &FLOWER {
            disc(
                &mut spots,
                petal.dot,
                DOT_RADIUS,
                petal.dot_color,
                DOT_OPACITY,
            );
            disc(
                &mut spots,
                petal.dot,
                DOT_CORE_RADIUS,
                petal.dot_core,
                DOT_CORE_OPACITY,
            );
        }
        let mut boot = Boot {
            clock_ms: 0,
            bloom_at: None,
            strokes,
            spots,
            frame: vec![0; WIDTH * HEIGHT],
            drawn: None,
        };
        boot.advance(0);
        boot
    }

    /// The current frame: `WIDTH × HEIGHT` RGB565 pixels, row by row.
    pub fn frame(&self) -> &[u16] {
        &self.frame
    }

    /// The rest of DACOS is ready. The film does not stop at once: every
    /// petal is shown being drawn at least once, the one being drawn now is
    /// finished, and then the logo is completed and held.
    pub fn finish(&mut self) {
        if self.bloom_at.is_some() {
            return;
        }
        let from = self.clock_ms.max(PASS_MS);
        let (lap, into) = (from / LOOP_MS, from % LOOP_MS);
        self.bloom_at = Some(if into > PASS_MS {
            // The last petal is already fading: wait for the first again.
            (lap + 1) * LOOP_MS + STEP_MS
        } else {
            lap * LOOP_MS + into.div_ceil(STEP_MS).max(1) * STEP_MS
        });
    }

    /// The whole logo has been shown and held: time for the home screen.
    pub fn is_done(&self) -> bool {
        self.bloom_at
            .is_some_and(|at| self.clock_ms >= at + BLOOM_MS + HOLD_MS)
    }

    /// Lets `elapsed_ms` pass. Returns true if [`frame`](Self::frame) is
    /// different from before.
    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        self.clock_ms += u64::from(elapsed_ms);
        let mut state = [(0u32, 0u32); PETALS];
        for (i, (state, stroke)) in state.iter_mut().zip(&self.strokes).enumerate() {
            let (drawn, alpha) = self.petal(i);
            let reach = (drawn * (stroke.length + SUB) as f32) as u32;
            let alpha = (alpha * stroke.opacity as f32 + 0.5) as u32;
            // A petal that shows nothing is the same petal however it got there.
            *state = if reach == 0 || alpha == 0 {
                (0, 0)
            } else {
                (reach, alpha)
            };
        }
        if self.drawn == Some(state) {
            return false;
        }
        self.drawn = Some(state);

        self.frame.fill(pack(BACKGROUND));
        for (stroke, (reach, alpha)) in self.strokes.iter().zip(state) {
            if reach == 0 {
                continue;
            }
            for &(index, coverage, first) in &stroke.pixels {
                let first = u32::from(first);
                if first >= reach {
                    continue;
                }
                // The leading end is one pixel soft, so it glides, not steps.
                let edge = (reach - first).min(SUB);
                let coverage = u32::from(coverage) + u32::from(coverage >> 7);
                let amount = (coverage * alpha * edge) >> 14;
                blend(&mut self.frame[index as usize], stroke.color, amount);
            }
        }
        for spot in &self.spots {
            blend(
                &mut self.frame[spot.index as usize],
                spot.color,
                u32::from(spot.alpha),
            );
        }
        true
    }

    /// How much of petal `i` is drawn (0 to 1 along its length) and how
    /// strongly it shows (0 to 1), now.
    fn petal(&self, i: usize) -> (f32, f32) {
        let now = self.clock_ms;
        if let Some(at) = self.bloom_at
            && now >= at
        {
            // The ending starts as a petal is finished. That petal stays, and
            // the others are drawn in after it, in their usual order.
            let kept = ((at % LOOP_MS) / STEP_MS) as usize - 1;
            if i == kept {
                return (1.0, 1.0);
            }
            let turn = ((i + PETALS - kept - 1) % PETALS) as u64;
            let since = now.saturating_sub(at + turn * BLOOM_STAGGER_MS);
            return (ease_in_out(since as f32 / DRAW_MS as f32), 1.0);
        }
        let into = now % LOOP_MS;
        let start = i as u64 * STEP_MS;
        if into < start {
            return (0.0, 0.0);
        }
        let drawn = ease_in_out((into - start) as f32 / DRAW_MS as f32);
        let fade_from = start + STEP_MS;
        let alpha = if into <= fade_from {
            1.0
        } else {
            1.0 - ((into - fade_from) as f32 / FADE_MS as f32).min(1.0)
        };
        (drawn, alpha)
    }
}

/// Slow, fast, slow.
fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        2.0 * t * t
    } else {
        -1.0 + (4.0 - 2.0 * t) * t
    }
}

/// A point of the drawing, on the panel.
fn place(point: [f32; 2]) -> [f32; 2] {
    [
        HUB[0] + (point[0] - 400.0) * SCALE,
        HUB[1] + (point[1] - 400.0) * SCALE,
    ]
}

fn pack(color: [u8; 3]) -> u16 {
    (u16::from(color[0] >> 3) << 11) | (u16::from(color[1] >> 2) << 5) | u16::from(color[2] >> 3)
}

/// Mixes `amount` parts in 256 of `color` into the pixel.
fn blend(pixel: &mut u16, color: [u8; 3], amount: u32) {
    if amount == 0 {
        return;
    }
    let amount = amount.min(256);
    let p = u32::from(*pixel);
    let (r, g, b) = (p >> 11, (p >> 5) & 0x3F, p & 0x1F);
    // To eight bits each, as `rgb565_to_rgb888` does it.
    let under = [
        (r << 3) | (r >> 2),
        (g << 2) | (g >> 4),
        (b << 3) | (b >> 2),
    ];
    let mixed = |c: usize| (under[c] * (256 - amount) + u32::from(color[c]) * amount + 128) >> 8;
    *pixel = (((mixed(0) >> 3) << 11) | ((mixed(1) >> 2) << 5) | (mixed(2) >> 3)) as u16;
}

/// Adds a filled circle of the drawing to `spots`.
fn disc(spots: &mut Vec<Spot>, centre: [f32; 2], radius: f32, color: [u8; 3], opacity: f32) {
    let [cx, cy] = place(centre);
    let reach = radius * SCALE + 0.5;
    for y in rows(cy, reach) {
        for x in columns(cx, reach) {
            let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
            let coverage = (reach - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            let alpha = (coverage * opacity * 256.0 + 0.5) as u16;
            if alpha > 0 {
                spots.push(Spot {
                    index: (y * WIDTH + x) as u32,
                    color,
                    alpha,
                });
            }
        }
    }
}

/// The panel rows within `reach` of `y`.
fn rows(y: f32, reach: f32) -> std::ops::Range<usize> {
    span(y, reach, HEIGHT)
}

/// The panel columns within `reach` of `x`.
fn columns(x: f32, reach: f32) -> std::ops::Range<usize> {
    span(x, reach, WIDTH)
}

fn span(centre: f32, reach: f32, limit: usize) -> std::ops::Range<usize> {
    let first = (centre - reach - 0.5).floor().max(0.0) as usize;
    let last = ((centre + reach + 0.5).ceil().max(0.0) as usize).min(limit);
    first.min(last)..last
}

/// Working memory for turning petals into pixel lists, one panel in size.
struct Scratch {
    /// The square of the distance from each pixel to the nearest pen point.
    nearest: Vec<f32>,
    /// How far along the stroke the pen was when it first covered each pixel.
    first: Vec<f32>,
}

impl Scratch {
    fn new() -> Scratch {
        Scratch {
            nearest: vec![f32::INFINITY; WIDTH * HEIGHT],
            first: vec![f32::INFINITY; WIDTH * HEIGHT],
        }
    }

    fn stroke(&mut self, petal: &Petal) -> Stroke {
        self.nearest.fill(f32::INFINITY);
        self.first.fill(f32::INFINITY);

        // The three curves, as one line of short straight pieces.
        let mut line = vec![place(petal.path[0])];
        for curve in 0..3 {
            let [a, b, c, d] = [0, 1, 2, 3].map(|k| place(petal.path[curve * 3 + k]));
            for step in 1..=CURVE_STEPS {
                let t = step as f32 / CURVE_STEPS as f32;
                let u = 1.0 - t;
                let at = |k: usize| {
                    u * u * u * a[k]
                        + 3.0 * u * u * t * b[k]
                        + 3.0 * u * t * t * c[k]
                        + t * t * t * d[k]
                };
                line.push([at(0), at(1)]);
            }
        }

        // Walk it, putting the pen down every half pixel. A round pen gives
        // the round ends the drawing has.
        let reach = petal.width * STROKE * SCALE / 2.0 + 0.5;
        let mut walked = 0.0f32;
        let mut next = 0.0f32;
        for piece in line.windows(2) {
            let (a, b) = (piece[0], piece[1]);
            let length = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            while next <= walked + length {
                let t = if length > 0.0 {
                    (next - walked) / length
                } else {
                    0.0
                };
                self.pen(
                    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t],
                    reach,
                    next,
                );
                next += SPACING;
            }
            walked += length;
        }
        let end = line[line.len() - 1];
        self.pen(end, reach, walked);

        let mut pixels = Vec::new();
        for (index, (&nearest, &first)) in self.nearest.iter().zip(&self.first).enumerate() {
            if !first.is_finite() {
                continue;
            }
            let coverage = ((reach - nearest.sqrt()).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            if coverage > 0 {
                pixels.push((index as u32, coverage, (first * SUB as f32) as u16));
            }
        }
        Stroke {
            pixels,
            length: (walked * SUB as f32) as u32,
            color: petal.color,
            opacity: (petal.opacity * 256.0 + 0.5) as u32,
        }
    }

    /// The pen is at `point`, `along` pixels into the stroke.
    fn pen(&mut self, point: [f32; 2], reach: f32, along: f32) {
        for y in rows(point[1], reach) {
            for x in columns(point[0], reach) {
                let (dx, dy) = (x as f32 + 0.5 - point[0], y as f32 + 0.5 - point[1]);
                let distance = dx * dx + dy * dy;
                if distance >= reach * reach {
                    continue;
                }
                let index = y * WIDTH + x;
                if distance < self.nearest[index] {
                    self.nearest[index] = distance;
                }
                // The pen only moves forward, so the first time is the earliest.
                if !self.first[index].is_finite() {
                    self.first[index] = along;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many pixels differ from the background.
    fn lit(boot: &Boot) -> usize {
        boot.frame()
            .iter()
            .filter(|&&p| p != pack(BACKGROUND))
            .count()
    }

    #[test]
    fn the_lengths_are_the_loaders() {
        assert_eq!(STEP_MS, 312);
        assert_eq!(PASS_MS, 1872);
        assert_eq!(LOOP_MS, 2252);
    }

    #[test]
    fn one_petal_is_drawn_while_the_one_before_fades() {
        let mut boot = Boot::new();
        // Nothing but the hub and the dots at the very start.
        assert_eq!(boot.petal(0), (0.0, 1.0));
        boot.advance(130);
        assert_eq!(boot.petal(0), (0.5, 1.0), "half way, by the easing curve");
        assert_eq!(boot.petal(1), (0.0, 0.0));
        boot.advance(130);
        assert_eq!(boot.petal(0), (1.0, 1.0));
        // The second petal starts after the gap, and the first starts to go.
        boot.advance(52 + 90);
        assert_eq!(boot.petal(0), (1.0, 0.5));
        assert!(boot.petal(1).0 > 0.0 && boot.petal(1).0 < 0.5);
        boot.advance(90);
        assert_eq!(boot.petal(0).1, 0.0, "gone 180 ms after the next began");
    }

    #[test]
    fn the_loop_comes_back_to_an_empty_flower() {
        let mut boot = Boot::new();
        let empty = boot.frame().to_vec();
        assert!(lit(&boot) > 0, "the hub and the dots are always there");
        boot.advance(1000);
        assert_ne!(boot.frame(), empty);
        // The last petal has faded and the rest has begun.
        boot.advance((PASS_MS + FADE_MS) as u32 - 1000);
        assert_eq!(boot.frame(), empty);
        assert!(
            !boot.advance(REST_MS as u32 - 1),
            "nothing moves in the rest"
        );
        boot.advance(1 + 130);
        assert_eq!(boot.petal(0), (0.5, 1.0), "round again");
        assert!(!boot.is_done());
    }

    #[test]
    fn an_early_finish_still_shows_every_petal_once() {
        let mut boot = Boot::new();
        boot.advance(100);
        boot.finish();
        assert_eq!(boot.bloom_at, Some(PASS_MS));
        boot.advance(PASS_MS as u32 - 100 - 1);
        assert_eq!(boot.petal(4).1, 0.0, "still the loop: the fifth has faded");
        boot.advance(1);
        // The sixth petal stays and the others come back, first to last.
        assert_eq!(boot.petal(5), (1.0, 1.0));
        boot.advance(BLOOM_STAGGER_MS as u32);
        assert!(boot.petal(0).0 > 0.0 && boot.petal(1).0 == 0.0);
        boot.advance((BLOOM_MS - BLOOM_STAGGER_MS) as u32);
        for i in 0..PETALS {
            assert_eq!(boot.petal(i), (1.0, 1.0), "petal {i}");
        }
        assert!(!boot.is_done());
        assert!(!boot.advance(HOLD_MS as u32 - 1), "the logo is held still");
        boot.advance(1);
        assert!(boot.is_done());
    }

    #[test]
    fn a_later_finish_waits_for_the_petal_being_drawn() {
        // In the second round, part way through the third petal.
        let mut boot = Boot::new();
        boot.advance((LOOP_MS + 2 * STEP_MS + 40) as u32);
        boot.finish();
        assert_eq!(boot.bloom_at, Some(LOOP_MS + 3 * STEP_MS));
        boot.finish();
        assert_eq!(boot.bloom_at, Some(LOOP_MS + 3 * STEP_MS), "asked twice");
        boot.advance(STEP_MS as u32 - 40);
        assert_eq!(boot.petal(2), (1.0, 1.0), "the third petal stays");
        assert_eq!(boot.petal(3).0, 0.0, "the fourth is the first to come");

        // While the last petal fades there is nothing to keep: one more petal.
        let mut boot = Boot::new();
        boot.advance((PASS_MS + 50) as u32);
        boot.finish();
        assert_eq!(boot.bloom_at, Some(LOOP_MS + STEP_MS));
    }

    #[test]
    fn a_whole_petal_is_as_wide_as_the_drawing_says() {
        // The first petal's stroke is 18 units wide, thinned: 5.67 pixels. Its length
        // times that is near enough the area it covers.
        let stroke = Scratch::new().stroke(&FLOWER[0]);
        let area: f32 = stroke
            .pixels
            .iter()
            .map(|&(_, c, _)| f32::from(c) / 255.0)
            .sum();
        let length = stroke.length as f32 / SUB as f32;
        let expected = length * 18.0 * STROKE * SCALE;
        assert!(
            (area / expected - 1.0).abs() < 0.12,
            "covers {area:.0} pixels, about {expected:.0} expected"
        );
        assert!(
            stroke
                .pixels
                .iter()
                .all(|&(_, _, at)| u32::from(at) <= stroke.length)
        );
    }

    #[test]
    fn mixing_all_the_way_gives_the_colour() {
        let mut pixel = pack(BACKGROUND);
        blend(&mut pixel, [0x7F, 0x96, 0x7D], 256);
        assert_eq!(pixel, pack([0x7F, 0x96, 0x7D]));
        let before = pixel;
        blend(&mut pixel, [0xFF, 0xFF, 0xFF], 0);
        assert_eq!(pixel, before);
    }

    #[test]
    fn the_flower_stays_inside_the_panel() {
        let mut boot = Boot::new();
        boot.finish();
        boot.advance((PASS_MS + BLOOM_MS) as u32);
        let (mut left, mut right, mut top, mut bottom) = (WIDTH, 0, HEIGHT, 0);
        for (i, &p) in boot.frame().iter().enumerate() {
            if p != pack(BACKGROUND) {
                left = left.min(i % WIDTH);
                right = right.max(i % WIDTH);
                top = top.min(i / WIDTH);
                bottom = bottom.max(i / WIDTH);
            }
        }
        assert!(left >= 20 && right < WIDTH - 20, "columns {left}..={right}");
        assert!(top >= 40 && bottom < HEIGHT - 40, "rows {top}..={bottom}");
        // Centred, to a pixel or two.
        assert!((left as i32 - (WIDTH - 1 - right) as i32).abs() <= 6);
        assert!((top as i32 - (HEIGHT - 1 - bottom) as i32).abs() <= 6);
    }
}
