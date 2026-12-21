//! A code to be scanned with a phone, black on white.

use qrcode::{Color, EcLevel, QrCode};
use slint::{Image, Rgb8Pixel, SharedPixelBuffer};

/// Empty modules that have to be left around a code.
const QUIET: usize = 4;

/// `text` as a square picture of `side` pixels: every module as many whole
/// pixels as there is room for. `None` if there is not even one, or the text
/// is too long for any code.
pub(crate) fn picture(text: &str, side: usize) -> Option<Image> {
    let code = QrCode::with_error_correction_level(text, EcLevel::L).ok()?;
    let width = code.width();
    let module = side / (width + 2 * QUIET);
    if module == 0 {
        return None;
    }
    let colors = code.to_colors();
    let edge = (side - width * module) / 2;
    let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(side as u32, side as u32);
    for (at, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let of = |v: usize| {
            v.checked_sub(edge)
                .map(|v| v / module)
                .filter(|&m| m < width)
        };
        let dark = match (of(at % side), of(at / side)) {
            (Some(x), Some(y)) => colors[y * width + x] == Color::Dark,
            _ => false,
        };
        *pixel = if dark { [0; 3] } else { [255; 3] }.into();
    }
    Some(Image::from_rgb8(buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_has_whole_pixels_and_room_around_it() {
        // As long as a real one to sign in with.
        let link = format!("tg://login?token={}", "A".repeat(48));
        let picture = picture(&link, 184).unwrap().to_rgb8().unwrap();
        let dark = |x: usize, y: usize| picture.as_slice()[y * 184 + x].r == 0;
        let rows = (0..184).filter(|&y| (0..184).any(|x| dark(x, y)));
        let rows: Vec<usize> = rows.collect();
        let (first, last) = (rows[0], *rows.last().unwrap());
        // 37 modules at most, of four pixels, and four around them.
        assert!(first >= 16 && last < 184 - 16, "{first} to {last}");
        assert_eq!((last + 1 - first) % 4, 0);
        // The corner's square: seven modules, with an empty one inside.
        let start = first;
        assert!((0..28).all(|x| dark(start + x, start)));
        assert!(!dark(start + 28, start) && !dark(start + 4, start + 4));
        assert!(super::picture(&"x".repeat(5_000), 184).is_none());
    }
}
