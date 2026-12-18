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
}
