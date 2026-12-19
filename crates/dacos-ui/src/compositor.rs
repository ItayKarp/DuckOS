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
    let shift = (((progress * width as f32) + 0.5) as usize).min(width);
    let fixed = (fixed_rows * width).min(out.len());

    let weight = ((progress * 32.0) + 0.5) as u32;
    for ((out, &from), &to) in out[..fixed]
        .iter_mut()
        .zip(&from[..fixed])
        .zip(&to[..fixed])
    {
        *out = mix(from, to, weight);
    }
    let rows = out[fixed..]
        .chunks_exact_mut(width)
        .zip(from[fixed..].chunks_exact(width))
        .zip(to[fixed..].chunks_exact(width));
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

/// Writes one frame of a panel coming down from the top over a screen, or
/// going back up off it.
///
/// * `falling`: `to` is the panel. It comes down from under the status bar,
///   its bottom edge leading, over `from`, which stays where it is.
/// * otherwise: `from` is the panel. It goes back up, uncovering `to`.
/// * `progress` runs from 0.0 (all `from`) to 1.0 (all `to`).
/// * The top `fixed_rows` rows (the status bar) do not travel: they fade
///   from one screen's to the other's, as with [`sheet`].
///
/// All three buffers are `width` pixels wide and the same length.
pub fn curtain(
    out: &mut [u16],
    from: &[u16],
    to: &[u16],
    width: usize,
    falling: bool,
    progress: f32,
    fixed_rows: usize,
) {
    debug_assert!(out.len() == from.len() && out.len() == to.len());
    let progress = progress.clamp(0.0, 1.0);
    let height = out.len() / width;
    let fixed_rows = fixed_rows.min(height);
    let travel = height - fixed_rows;
    let shift = (((progress * travel as f32) + 0.5) as usize).min(travel);
    // The row just below the panel's bottom edge, and which screen is the
    // panel.
    let (edge, panel, under) = if falling {
        (fixed_rows + shift, to, from)
    } else {
        (height - shift, from, to)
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
        let source = if y < edge {
            // The panel's last row is the one just above the edge.
            let row = height - (edge - y);
            &panel[row * width..(row + 1) * width]
        } else {
            &under[y * width..(y + 1) * width]
        };
        out.copy_from_slice(source);
    }
}

/// Writes one frame of `to` showing through `from`, every pixel at once.
///
/// `progress` runs from 0.0 (all `from`) to 1.0 (all `to`). Both buffers and
/// `out` are the same length.
pub fn dissolve(out: &mut [u16], from: &[u16], to: &[u16], progress: f32) {
    debug_assert!(out.len() == from.len() && out.len() == to.len());
    let weight = ((progress.clamp(0.0, 1.0) * 32.0) + 0.5) as u32;
    for ((out, &from), &to) in out.iter_mut().zip(from).zip(to) {
        *out = mix(from, to, weight);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_panel_comes_down_from_the_top_bottom_edge_first() {
        // Four pixels wide, six rows; the first row is the status bar. Each
        // row of the panel holds its own row number, the screen under it 100.
        let (w, h) = (4, 6);
        let under = vec![100u16; w * h];
        let panel: Vec<u16> = (0..h).flat_map(|y| [y as u16; 4]).collect();
        let mut out = vec![0u16; w * h];
        let rows = |out: &[u16]| out.chunks(w).map(|r| r[0]).collect::<Vec<u16>>();

        curtain(&mut out, &under, &panel, w, true, 0.0, 1);
        assert_eq!(rows(&out)[1..], [100, 100, 100, 100, 100]);
        // Two of five rows down: the panel's last two rows show at the top.
        curtain(&mut out, &under, &panel, w, true, 0.4, 1);
        assert_eq!(rows(&out)[1..], [4, 5, 100, 100, 100]);
        curtain(&mut out, &under, &panel, w, true, 1.0, 1);
        assert_eq!(rows(&out)[1..], [1, 2, 3, 4, 5]);

        // Going back up is the same film run backwards.
        curtain(&mut out, &panel, &under, w, false, 0.6, 1);
        assert_eq!(rows(&out)[1..], [4, 5, 100, 100, 100]);
        curtain(&mut out, &panel, &under, w, false, 1.0, 1);
        assert_eq!(rows(&out)[1..], [100, 100, 100, 100, 100]);
    }
}
