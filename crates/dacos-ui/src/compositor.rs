//! Moving finished frames instead of redrawing them.
//!
//! A push or pop renders the outgoing and incoming screens once each; the
//! animation is then nothing but row copies between three RGB565 buffers.
//! That is what makes iOS-style navigation affordable on a 1 GHz CPU with no
//! GPU (docs/software-architecture.md §10.3).

/// How far the screen underneath moves, as a share of the one on top.
const PARALLAX_NUM: usize = 3;
const PARALLAX_DEN: usize = 10;

/// Decelerating curve: fast at first, settling at the end.
pub fn ease_out_cubic(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Writes one frame of a horizontal slide into `out`.
///
/// * `push`: `to` slides in from the right over `from`, which drifts left.
/// * otherwise (pop): `from` slides out to the right, revealing `to`.
/// * `progress` runs from 0.0 (all `from`) to 1.0 (all `to`).
/// * The top `fixed_rows` rows (the status bar) do not move; they show `to`.
///
/// All three buffers are `width` pixels wide and the same length.
pub fn slide(
    out: &mut [u16],
    from: &[u16],
    to: &[u16],
    width: usize,
    push: bool,
    progress: f32,
    fixed_rows: usize,
) {
    debug_assert!(out.len() == from.len() && out.len() == to.len());
    let shift = ((progress.clamp(0.0, 1.0) * width as f32) + 0.5) as usize;
    let shift = shift.min(width);
    let rows = out
        .chunks_exact_mut(width)
        .zip(from.chunks_exact(width))
        .zip(to.chunks_exact(width));
    for (y, ((out, from), to)) in rows.enumerate() {
        if y < fixed_rows {
            out.copy_from_slice(to);
        } else if push {
            let parallax = shift * PARALLAX_NUM / PARALLAX_DEN;
            let split = width - shift;
            out[..split].copy_from_slice(&from[parallax..parallax + split]);
            out[split..].copy_from_slice(&to[..shift]);
        } else {
            let parallax = (width - shift) * PARALLAX_NUM / PARALLAX_DEN;
            out[..shift].copy_from_slice(&to[parallax..parallax + shift]);
            out[shift..].copy_from_slice(&from[..width - shift]);
        }
    }
}

/// Writes one frame of two screens travelling sideways together, edge to
/// edge: one track of a queue giving way to its neighbour.
///
/// * `leftward`: `from` goes off to the left and `to` follows it in from the
///   right (the next track).
/// * otherwise: `from` goes off to the right and `to` follows it in from the
///   left (the track before).
/// * `progress` runs from 0.0 (all `from`) to 1.0 (all `to`).
/// * The top `fixed_rows` rows (the status bar) do not travel: they fade
///   from one screen's to the other's, as with [`sheet`].
///
/// Unlike [`slide`] neither screen lies over the other, so both move at the
/// same speed. All three buffers are `width` pixels wide and the same length.
pub fn pan(
    out: &mut [u16],
    from: &[u16],
    to: &[u16],
    width: usize,
    leftward: bool,
    progress: f32,
    fixed_rows: usize,
) {
    debug_assert!(out.len() == from.len() && out.len() == to.len());
    let progress = progress.clamp(0.0, 1.0);
    let fixed = (fixed_rows * width).min(out.len());

    let weight = ((progress * 32.0) + 0.5) as u32;
    for ((out, &from), &to) in out[..fixed]
        .iter_mut()
        .zip(&from[..fixed])
        .zip(&to[..fixed])
    {
        *out = mix(from, to, weight);
    }
    pan_rows(
        &mut out[fixed..],
        &from[fixed..],
        &to[fixed..],
        width,
        leftward,
        progress,
    );
}

/// The same for the foot of the screen alone, from row `top` down: the mini
/// player of one track giving way to its neighbour's. Above it the screen is
/// `to`, which goes on as it is, scrolling and all.
pub fn pan_foot(
    out: &mut [u16],
    from: &[u16],
    to: &[u16],
    width: usize,
    leftward: bool,
    progress: f32,
    top: usize,
) {
    debug_assert!(out.len() == from.len() && out.len() == to.len());
    let still = (top * width).min(out.len());
    out[..still].copy_from_slice(&to[..still]);
    pan_rows(
        &mut out[still..],
        &from[still..],
        &to[still..],
        width,
        leftward,
        progress,
    );
}

/// Writes one frame of a screen that was pushed where there is nothing: it
/// gives a little and comes back.
///
/// * `leftward`: which way it was pushed.
/// * `progress` runs from 0.0 to 1.0; at both it is in its place.
/// * Rows above `top` stay.
///
/// What it uncovers at the side goes on in the colour of its edge.
pub fn nudge(
    out: &mut [u16],
    screen: &[u16],
    width: usize,
    leftward: bool,
    progress: f32,
    top: usize,
) {
    debug_assert!(out.len() == screen.len());
    let give = (progress.clamp(0.0, 1.0) * std::f32::consts::PI).sin();
    let shift = ((give * NUDGE as f32 + 0.5) as usize).min(width);
    let rows = out.chunks_exact_mut(width).zip(screen.chunks_exact(width));
    for (y, (out, screen)) in rows.enumerate() {
        if y < top || shift == 0 {
            out.copy_from_slice(screen);
        } else if leftward {
            out[..width - shift].copy_from_slice(&screen[shift..]);
            out[width - shift..].fill(screen[width - 1]);
        } else {
            out[shift..].copy_from_slice(&screen[..width - shift]);
            out[..shift].fill(screen[0]);
        }
    }
}

/// How far a screen gives that has nowhere to go, in pixels.
const NUDGE: usize = 24;

/// Rows of `from` going off to one side, and those of `to` coming after them.
fn pan_rows(
    out: &mut [u16],
    from: &[u16],
    to: &[u16],
    width: usize,
    leftward: bool,
    progress: f32,
) {
    let shift = (((progress.clamp(0.0, 1.0) * width as f32) + 0.5) as usize).min(width);
    let rows = out
        .chunks_exact_mut(width)
        .zip(from.chunks_exact(width))
        .zip(to.chunks_exact(width));
    for ((out, from), to) in rows {
        let stays = width - shift;
        if leftward {
            out[..stays].copy_from_slice(&from[shift..]);
            out[stays..].copy_from_slice(&to[..shift]);
        } else {
            out[..shift].copy_from_slice(&to[stays..]);
            out[shift..].copy_from_slice(&from[..stays]);
        }
    }
}

/// Writes one frame of a sheet rising over a screen, or falling away from it.
///
/// * `rising`: `to` comes up from the bottom edge over `from`, which stays
///   where it is.
/// * otherwise: `from` drops away to the bottom, uncovering `to`, which is
///   already in place.
/// * `progress` runs from 0.0 (all `from`) to 1.0 (all `to`).
/// * The top `fixed_rows` rows (the status bar) do not travel with the
///   sheet: they fade from one screen's to the other's as it moves, so the
///   clock stays put and the bar's colour does not jump.
///
/// All three buffers are `width` pixels wide and the same length.
pub fn sheet(
    out: &mut [u16],
    from: &[u16],
    to: &[u16],
    width: usize,
    rising: bool,
    progress: f32,
    fixed_rows: usize,
) {
    debug_assert!(out.len() == from.len() && out.len() == to.len());
    let progress = progress.clamp(0.0, 1.0);
    let height = out.len() / width;
    let fixed_rows = fixed_rows.min(height);
    let travel = height - fixed_rows;
    let shift = (((progress * travel as f32) + 0.5) as usize).min(travel);
    // The row of the screen the sheet's top edge is at, and which of the
    // two screens is the sheet.
    let (top, sheet, under) = if rising {
        (height - shift, to, from)
    } else {
        (fixed_rows + shift, from, to)
    };

    let weight = ((progress * 32.0) + 0.5) as u32;
    let fixed = fixed_rows * width;
    for ((out, &from), &to) in out[..fixed]
        .iter_mut()
        .zip(&from[..fixed])
        .zip(&to[..fixed])
    {
        *out = mix(from, to, weight);
    }
    for (y, out) in out.chunks_exact_mut(width).enumerate().skip(fixed_rows) {
        let source = if y < top {
            &under[y * width..(y + 1) * width]
        } else {
            let row = fixed_rows + (y - top);
            &sheet[row * width..(row + 1) * width]
        };
        out.copy_from_slice(source);
    }
}

/// Writes one frame of a panel over the lower part of a screen, coming up or
/// going down.
///
/// * `bare` is the screen without it, and `covered` the same with the panel in
///   its place, from row `top` down, and the rest of it darkened by
///   [`SHADE`].
/// * `shown` is how far up the panel is: 0.0 not at all, 1.0 in its place.
/// * The top `fixed_rows` rows (the status bar) are the same with both.
///
/// All three buffers are `width` pixels wide and the same length.
pub fn cover(
    out: &mut [u16],
    bare: &[u16],
    covered: &[u16],
    width: usize,
    top: usize,
    shown: f32,
    fixed_rows: usize,
) {
    debug_assert!(out.len() == bare.len() && out.len() == covered.len());
    let shown = shown.clamp(0.0, 1.0);
    let height = out.len() / width;
    let top = top.min(height);
    let edge = height - ((height - top) as f32 * shown).round() as usize;
    let shade = (shown * SHADE * 32.0 + 0.5) as u32;
    for (y, out) in out.chunks_exact_mut(width).enumerate() {
        if y < fixed_rows {
            out.copy_from_slice(&covered[y * width..(y + 1) * width]);
        } else if y < edge {
            for (out, &pixel) in out.iter_mut().zip(&bare[y * width..]) {
                *out = mix(pixel, 0, shade);
            }
        } else {
            let row = top + (y - edge);
            out.copy_from_slice(&covered[row * width..(row + 1) * width]);
        }
    }
}

/// How dark the screen is beside such a panel, as `app.slint` draws it.
const SHADE: f32 = 0.6;

/// `a` and `b` mixed, `weight` parts of `b` in 32. Both are RGB565.
///
/// The three colours are spread into one 32-bit word with room between them,
/// so that one multiplication does all three.
fn mix(a: u16, b: u16, weight: u32) -> u16 {
    const SPREAD: u32 = 0x07E0_F81F;
    if a == b {
        return a;
    }
    let a = (u32::from(a) | u32::from(a) << 16) & SPREAD;
    let b = (u32::from(b) | u32::from(b) << 16) & SPREAD;
    let mixed = (a + (b.wrapping_sub(a).wrapping_mul(weight.min(32)) >> 5)) & SPREAD;
    (mixed | mixed >> 16) as u16
}

/// How far above its place the panel's content starts, in rows.
pub const PANEL_RISE: f32 = 72.0;

/// Writes one frame of the glass panel over the screen it covers.
///
/// * `under` is the screen, `glass` the same screen frosted, and `panel` the
///   finished panel, which is drawn on that glass.
/// * `shown` is how far down the panel is: 0.0 is the bare screen, 1.0 the
///   panel in its place. A little over 1.0 pulls the content lower still,
///   which is the give it has at the end of a pull.
/// * The top `fixed_rows` rows (the status bar) fade but do not travel.
///
/// The screen frosts over first, and the content comes down onto it, fading
/// in when the screen's own text is all but gone, so that the two are never
/// read through each other. It travels together with the glass it was drawn
/// on: that is so soft that nobody can see it move, and moving whole rows is
/// what makes this one mix a pixel, for a moment two, and nothing more.
///
/// All buffers are `width` pixels wide and the same length.
pub fn glass_panel(
    out: &mut [u16],
    under: &[u16],
    glass: &[u16],
    panel: &[u16],
    width: usize,
    shown: f32,
    fixed_rows: usize,
) {
    debug_assert!(out.len() == under.len() && out.len() == glass.len());
    debug_assert!(out.len() == panel.len());
    const FROSTED_AT: f32 = 0.35;
    const CONTENT: std::ops::Range<f32> = 0.3..0.9;
    /// Content that is still under the status bar fades out towards it.
    const FEATHER: usize = 24;
    let height = out.len() / width;
    let part = |of: f32, whole: f32| ((of / whole).clamp(0.0, 1.0) * 32.0 + 0.5) as u32;
    let frosted = part(shown, FROSTED_AT);
    let content_at_rest = part(shown - CONTENT.start, CONTENT.end - CONTENT.start);
    let lift = ((1.0 - shown) * PANEL_RISE).round() as i32;
    let feather = (2 * lift.max(0) as usize).min(FEATHER);
    for (y, out) in out.chunks_exact_mut(width).enumerate() {
        let row = |y: usize| y * width..(y + 1) * width;
        let (from, content) = if y < fixed_rows {
            (y, content_at_rest)
        } else {
            let below_bar = y - fixed_rows;
            let content = if below_bar < feather {
                content_at_rest * below_bar as u32 / feather as u32
            } else {
                content_at_rest
            };
            // Past either end of the panel its outermost four rows, which
            // are plain glass, are repeated: four, because that is how often
            // the glass's dither repeats.
            let from = y as i32 + lift;
            let from = if from >= height as i32 {
                height - 4 + from as usize % 4
            } else if from < fixed_rows as i32 {
                fixed_rows + from.rem_euclid(4) as usize
            } else {
                from as usize
            };
            (from, content)
        };
        let under = &under[row(y)];
        let glass = &glass[row(y)];
        let panel = &panel[row(from)];
        match (frosted, content) {
            (0, 0) => out.copy_from_slice(under),
            (_, 32) => out.copy_from_slice(panel),
            (_, 0) => dissolve_by(out, under, glass, frosted),
            (32, _) => dissolve_by(out, glass, panel, content),
            _ => {
                for (((out, &u), &g), &p) in out.iter_mut().zip(under).zip(glass).zip(panel) {
                    *out = mix(mix(u, g, frosted), p, content);
                }
            }
        }
    }
}

/// Writes one frame of the song on a dark screen giving way to the screen it
/// covered, as the light comes up.
///
/// `to` shows through `from` while both go up by `rise` rows, `from` out of
/// its place and `to` into it. So what lies `rise` rows higher in `to` than
/// in `from` (the cover, on Now Playing) is one thing that moves, not two
/// that fade. With no `rise` this is a [`dissolve`].
///
/// * `progress` runs from 0.0 (all `from`) to 1.0 (all `to`).
/// * The top `fixed_rows` rows (the status bar) fade but do not travel.
/// * `ground` is `from` without its texts, and the row they begin at. They
///   go first, so that the two screens' texts are not read through each
///   other.
///
/// All the buffers are `width` pixels wide and the same length.
#[allow(clippy::too_many_arguments)]
pub fn wake(
    out: &mut [u16],
    from: &[u16],
    to: &[u16],
    width: usize,
    rise: usize,
    progress: f32,
    fixed_rows: usize,
    ground: Option<(&[u16], usize)>,
) {
    debug_assert!(out.len() == from.len() && out.len() == to.len());
    debug_assert!(ground.is_none_or(|(ground, _)| ground.len() == out.len()));
    /// The texts are gone when the next screen is this far through.
    const TEXT_GONE: f32 = 0.4;
    let progress = progress.clamp(0.0, 1.0);
    let weight = ((progress * 32.0) + 0.5) as u32;
    let text_gone = (((progress / TEXT_GONE).min(1.0) * 32.0) + 0.5) as u32;
    let height = out.len() / width;
    let risen = ((progress * rise as f32) + 0.5) as usize;
    let to_come = rise - risen;
    for (y, out) in out.chunks_exact_mut(width).enumerate() {
        // Past an end of either screen its outermost four rows are repeated:
        // four, because that is how often the ground's dither repeats.
        let (mut above, mut below) = (y, y);
        if y >= fixed_rows {
            above = y + risen;
            if above >= height {
                above = height - 4 + above % 4;
            }
            below = match y.checked_sub(to_come) {
                Some(row) if row >= fixed_rows => row,
                _ => fixed_rows + y % 4,
            };
        }
        let row = |y: usize| y * width..(y + 1) * width;
        let (from, to) = (&from[row(above)], &to[row(below)]);
        match ground {
            Some((ground, texts)) if above >= texts && weight < 32 => {
                let ground = &ground[row(above)];
                for (((out, &f), &g), &t) in out.iter_mut().zip(from).zip(ground).zip(to) {
                    *out = mix(mix(f, g, text_gone), t, weight);
                }
            }
            _ => dissolve_by(out, from, to, weight),
        }
    }
}

/// Writes one frame of `to` showing through `from`, every pixel at once.
///
/// `progress` runs from 0.0 (all `from`) to 1.0 (all `to`). Both buffers and
/// `out` are the same length.
pub fn dissolve(out: &mut [u16], from: &[u16], to: &[u16], progress: f32) {
    debug_assert!(out.len() == from.len() && out.len() == to.len());
    let weight = ((progress.clamp(0.0, 1.0) * 32.0) + 0.5) as u32;
    dissolve_by(out, from, to, weight);
}

/// The same, with `weight` parts of `to` in 32.
fn dissolve_by(out: &mut [u16], from: &[u16], to: &[u16], weight: u32) {
    for ((out, &from), &to) in out.iter_mut().zip(from).zip(to) {
        *out = mix(from, to, weight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_covers_the_lower_part_and_darkens_the_rest() {
        let bare = vec![0xffff; 4 * 10];
        let covered: Vec<u16> = (0..40u16).collect();
        let mut out = vec![0; 40];
        cover(&mut out, &bare, &covered, 4, 6, 0.0, 1);
        assert_eq!(out[..4], covered[..4], "the status bar");
        assert_eq!(out[4..], bare[4..]);
        // Half way up its upper edge is two rows below its place.
        cover(&mut out, &bare, &covered, 4, 6, 0.5, 1);
        assert!(out[4..32].iter().all(|&p| p != 0xffff && p > 0x7000));
        assert_eq!(out[32..], covered[24..32]);
        cover(&mut out, &bare, &covered, 4, 6, 1.0, 1);
        assert_eq!(out[24..], covered[24..]);
    }

    const W: usize = 8;
    const H: usize = 4;

    fn buffers() -> (Vec<u16>, Vec<u16>) {
        let from: Vec<u16> = (0..W * H).map(|i| 0x1000 + i as u16).collect();
        let to: Vec<u16> = (0..W * H).map(|i| 0x2000 + i as u16).collect();
        (from, to)
    }

    #[test]
    fn a_slide_starts_on_the_old_screen_and_ends_on_the_new_one() {
        let (from, to) = buffers();
        for push in [true, false] {
            let mut out = vec![0u16; W * H];
            slide(&mut out, &from, &to, W, push, 0.0, 0);
            assert_eq!(out, from, "push={push}");
            slide(&mut out, &from, &to, W, push, 1.0, 0);
            assert_eq!(out, to, "push={push}");
        }
    }

    #[test]
    fn halfway_through_a_push_the_new_screen_covers_the_right_half() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        slide(&mut out, &from, &to, W, true, 0.5, 0);
        // shift = 4, parallax = 1
        assert_eq!(
            out[..4],
            from[1..5],
            "old screen, drifted left by the parallax"
        );
        assert_eq!(out[4..8], to[..4], "new screen's left edge");
    }

    #[test]
    fn halfway_through_a_pop_the_old_screen_has_moved_right() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        slide(&mut out, &from, &to, W, false, 0.5, 0);
        assert_eq!(out[4..8], from[..4], "old screen's left edge, moved right");
        assert_eq!(
            out[..4],
            to[1..5],
            "screen underneath, still offset by the parallax"
        );
    }

    #[test]
    fn the_status_bar_rows_do_not_move() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        slide(&mut out, &from, &to, W, true, 0.25, 1);
        assert_eq!(out[..W], to[..W]);
        assert_ne!(out[W..2 * W], to[W..2 * W]);
    }

    #[test]
    fn a_pan_starts_on_the_old_screen_and_ends_on_the_new_one() {
        let (from, to) = buffers();
        for leftward in [true, false] {
            for fixed in [0, 1] {
                let mut out = vec![0u16; W * H];
                pan(&mut out, &from, &to, W, leftward, 0.0, fixed);
                assert_eq!(out, from, "leftward={leftward} fixed={fixed}");
                pan(&mut out, &from, &to, W, leftward, 1.0, fixed);
                assert_eq!(out, to, "leftward={leftward} fixed={fixed}");
            }
        }
    }

    #[test]
    fn a_pan_moves_both_screens_together_the_way_it_is_going() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        // A quarter of the way: 2 pixels of 8.
        pan(&mut out, &from, &to, W, true, 0.25, 0);
        for y in 0..H {
            let row = y * W..(y + 1) * W;
            let (out, from, to) = (&out[row.clone()], &from[row.clone()], &to[row]);
            assert_eq!(out[..6], from[2..], "the old screen, gone 2 to the left");
            assert_eq!(out[6..], to[..2], "the new one's left edge behind it");
        }
        pan(&mut out, &from, &to, W, false, 0.25, 0);
        for y in 0..H {
            let row = y * W..(y + 1) * W;
            let (out, from, to) = (&out[row.clone()], &from[row.clone()], &to[row]);
            assert_eq!(out[2..], from[..6], "the old screen, gone 2 to the right");
            assert_eq!(out[..2], to[6..], "the new one's right edge behind it");
        }
    }

    #[test]
    fn a_pan_of_the_foot_leaves_what_is_over_it_alone() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        let foot = (H - 1) * W;
        for leftward in [true, false] {
            pan_foot(&mut out, &from, &to, W, leftward, 0.25, H - 1);
            assert_eq!(out[..foot], to[..foot], "as it is now");
            let (out, from, to) = (&out[foot..], &from[foot..], &to[foot..]);
            if leftward {
                assert_eq!((&out[..6], &out[6..]), (&from[2..], &to[..2]));
            } else {
                assert_eq!((&out[2..], &out[..2]), (&from[..6], &to[6..]));
            }
        }
    }

    #[test]
    fn a_nudged_screen_gives_and_comes_back() {
        const WIDE: usize = 60;
        let screen: Vec<u16> = (0..2 * WIDE as u16).collect();
        let mut out = vec![0u16; screen.len()];
        for leftward in [true, false] {
            for end in [0.0, 1.0] {
                nudge(&mut out, &screen, WIDE, leftward, end, 1);
                assert_eq!(out, screen);
            }
            nudge(&mut out, &screen, WIDE, leftward, 0.5, 1);
            assert_eq!(out[..WIDE], screen[..WIDE], "above it nothing moves");
            let (out, screen) = (&out[WIDE..], &screen[WIDE..]);
            if leftward {
                assert_eq!(out[..WIDE - NUDGE], screen[NUDGE..]);
                assert!(out[WIDE - NUDGE..].iter().all(|&p| p == screen[WIDE - 1]));
            } else {
                assert_eq!(out[NUDGE..], screen[..WIDE - NUDGE]);
                assert!(out[..NUDGE].iter().all(|&p| p == screen[0]));
            }
        }
    }

    #[test]
    fn the_status_bar_fades_while_a_pan_moves() {
        let from = vec![0x0000u16; W * H];
        let to = vec![0xFFFFu16; W * H];
        let mut out = vec![0u16; W * H];
        pan(&mut out, &from, &to, W, true, 0.5, 1);
        // Half way between black and white, in every pixel of the bar.
        assert!(out[..W].iter().all(|&p| p == mix(0x0000, 0xFFFF, 16)));
        // Under it the screens are whole: black on the left, white following.
        assert_eq!(out[W..2 * W], [0, 0, 0, 0, 0xFFFF, 0xFFFF, 0xFFFF, 0xFFFF]);
    }

    #[test]
    fn a_sheet_starts_on_the_old_screen_and_ends_on_the_new_one() {
        let (from, to) = buffers();
        for rising in [true, false] {
            for fixed in [0, 1] {
                let mut out = vec![0u16; W * H];
                sheet(&mut out, &from, &to, W, rising, 0.0, fixed);
                assert_eq!(out, from, "rising={rising} fixed={fixed}");
                sheet(&mut out, &from, &to, W, rising, 1.0, fixed);
                assert_eq!(out, to, "rising={rising} fixed={fixed}");
            }
        }
    }

    #[test]
    fn a_rising_sheet_covers_the_bottom_and_leaves_the_rest_still() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        sheet(&mut out, &from, &to, W, true, 0.5, 0);
        // Half way: the top two rows are the old screen, unmoved; the bottom
        // two are the top two rows of the sheet.
        assert_eq!(out[..2 * W], from[..2 * W]);
        assert_eq!(out[2 * W..], to[..2 * W]);
    }

    #[test]
    fn a_falling_sheet_uncovers_the_screen_underneath_from_the_top() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        sheet(&mut out, &from, &to, W, false, 0.5, 0);
        assert_eq!(out[..2 * W], to[..2 * W], "underneath, already in place");
        assert_eq!(out[2 * W..], from[..2 * W], "the sheet's top, moved down");
    }

    #[test]
    fn the_status_bar_fades_while_a_sheet_moves() {
        // One row of status bar, black on the old screen and white on the new.
        let from = vec![0x0000u16; W * H];
        let to = vec![0xFFFFu16; W * H];
        let mut out = vec![0u16; W * H];
        sheet(&mut out, &from, &to, W, true, 0.5, 1);
        // Half way between, rounded down: mid grey (15, 31, 15), the same
        // across the row.
        assert_eq!(out[0], 0x7BEF);
        assert!(out[..W].iter().all(|&p| p == out[0]));
        // Below it the sheet has come half way up the three rows left:
        // rounded, two of them.
        assert_eq!(out[W..2 * W], from[W..2 * W]);
        assert_eq!(out[2 * W..], to[2 * W..]);
    }

    #[test]
    fn mixing_ends_exactly_on_each_colour() {
        for (a, b) in [
            (0x0000, 0xFFFF),
            (0xFFFF, 0x0000),
            (0x1234, 0xFEDC),
            (0xF800, 0x001F),
        ] {
            assert_eq!(mix(a, b, 0), a);
            assert_eq!(mix(a, b, 32), b);
        }
        // A quarter of the way from black to pure red (31): 7.
        assert_eq!(mix(0x0000, 0xF800, 8), 7 << 11);
    }

    #[test]
    fn a_dissolve_starts_on_the_old_screen_and_ends_on_the_new_one() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        dissolve(&mut out, &from, &to, 0.0);
        assert_eq!(out, from);
        dissolve(&mut out, &from, &to, 1.0);
        assert_eq!(out, to);
        // Half way from black to white is mid grey everywhere.
        dissolve(&mut out, &[0x0000; W * H], &[0xFFFF; W * H], 0.5);
        assert!(out.iter().all(|&p| p == 0x7BEF));
    }

    #[test]
    fn a_wake_takes_the_cover_along_from_one_screen_to_the_other() {
        // Black screens, 40 rows; the cover is four white rows, at row 20 on
        // the song's and eight rows higher on the one it gives way to.
        let (w, h, rise) = (4, 40, 8);
        let screen = |top: usize| -> Vec<u16> {
            let white = |y: usize| (top..top + 4).contains(&y);
            (0..h)
                .flat_map(|y| [if white(y) { 0xFFFF } else { 0 }; 4])
                .collect()
        };
        let (from, to) = (screen(20), screen(12));
        let mut out = vec![0u16; w * h];
        for step in 0..=8 {
            wake(&mut out, &from, &to, w, rise, step as f32 / 8.0, 2, None);
            assert_eq!(out, screen(20 - step), "whole and once, at step {step}");
        }
        // The ends are the two screens, whatever is on them, and the bar
        // fades where it is.
        let from: Vec<u16> = (0..w * h).map(|i| 0x1000 + i as u16).collect();
        let to: Vec<u16> = (0..w * h).map(|i| 0x2000 + i as u16).collect();
        wake(&mut out, &from, &to, w, rise, 0.0, 2, None);
        assert_eq!(out, from);
        wake(&mut out, &from, &to, w, rise, 1.0, 2, None);
        assert_eq!(out, to);
        wake(&mut out, &from, &to, w, rise, 0.5, 2, None);
        let mut faded = vec![0u16; w * h];
        dissolve(&mut faded, &from, &to, 0.5);
        assert_eq!(out[..2 * w], faded[..2 * w]);
        // With nowhere to go it is a dissolve.
        wake(&mut out, &from, &to, w, 0, 0.5, 2, None);
        assert_eq!(out, faded);
        // Texts from row 30 on are gone before the next screen is half there.
        let (from, ground, to) = (vec![0xFFFF; w * h], vec![0; w * h], vec![0; w * h]);
        wake(&mut out, &from, &to, w, 0, 0.5, 2, Some((&ground, 30)));
        assert!(out[..30 * w].iter().all(|&p| p == mix(0xFFFF, 0, 16)));
        assert!(out[30 * w..].iter().all(|&p| p == 0));
    }

    #[test]
    fn out_of_range_progress_is_clamped() {
        let (from, to) = buffers();
        let mut out = vec![0u16; W * H];
        slide(&mut out, &from, &to, W, true, -3.0, 0);
        assert_eq!(out, from);
        slide(&mut out, &from, &to, W, false, 7.0, 0);
        assert_eq!(out, to);
    }

    #[test]
    fn easing_decelerates() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert!(
            ease_out_cubic(0.5) > 0.8,
            "most of the distance is covered in the first half"
        );
        assert_eq!(ease_out_cubic(2.0), 1.0);
    }

    #[test]
    fn the_glass_panel_starts_as_the_screen_and_ends_in_its_place() {
        // Four pixels wide, 100 rows; the panel's rows hold their own number.
        let (w, h) = (4, 100);
        let under = vec![0x0000u16; w * h];
        let glass = vec![0x2104u16; w * h];
        let panel: Vec<u16> = (0..h).flat_map(|y| [y as u16; 4]).collect();
        let mut out = vec![0u16; w * h];

        glass_panel(&mut out, &under, &glass, &panel, w, 0.0, 1);
        assert_eq!(out, under);
        glass_panel(&mut out, &under, &glass, &panel, w, 1.0, 1);
        assert_eq!(out, panel);
        // A little way down the screen only frosts over: no content yet.
        glass_panel(&mut out, &under, &glass, &panel, w, 0.175, 1);
        assert!(out.iter().all(|&p| p == mix(0x0000, 0x2104, 16)));
        // Half way it is all glass, the content lies 36 rows above its
        // place, fading towards the status bar, whose row stays put.
        glass_panel(&mut out, &under, &glass, &panel, w, 0.5, 1);
        assert_eq!(out[0], mix(0x2104, 0, 11));
        assert_eq!(out[w], 0x2104, "right under the bar there is none of it");
        assert_eq!(out[40 * w], mix(0x2104, 76, 11));
        // Below its end its last four rows are repeated.
        assert_eq!(out[70 * w], mix(0x2104, 98, 11));
        // Pulled past its place, the content is lower by the same rule.
        glass_panel(&mut out, &under, &glass, &panel, w, 1.125, 1);
        assert_eq!(out[0], 0);
        assert_eq!(out[50 * w], 41);
        assert!((1..5).contains(&out[2 * w]), "its first rows fill the top");
    }
}
