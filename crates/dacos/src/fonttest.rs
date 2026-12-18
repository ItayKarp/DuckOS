//! `dacos fonttest`: draws a list of Hebrew, Latin and Cyrillic titles
//! off-screen and prints a checksum of the picture.
//!
//! The same command on the Mac and on the player must print the same
//! checksum. The player has no system fonts, so if it matches the Mac the
//! letters came from the fonts DACOS carries, on both.

use std::path::Path;

use dacos_ui::{TRANSITION_MS, Ui};
use dacos_ui_model::catalog::{Album, Artist, Catalog, Track};
use dacos_ui_model::{App, Button, FakePlayer, Press};

/// Titles from the owner's kind of library: Hebrew, Hebrew with Latin in
/// brackets, Latin and then Hebrew, Hebrew too long for the row, Latin, and
/// Latin with Cyrillic. The third, fourth and fifth do not fit their row.
pub const TITLES: [&str; 7] = [
    "עומס יתר",
    "שלוש תנועות",
    "אל תלכי מכאן (Live at TEDER)",
    "Live at TEDER: אל תלכי מכאן הלילה",
    "שיר ארוך מאוד שלא נכנס בשורה אחת",
    "Yellow",
    "Feeling Good (из фильма)",
];

fn catalog() -> Catalog {
    let artists = vec![Artist {
        id: 1,
        name: "אביתר בנאי".into(),
    }];
    let albums = vec![Album {
        id: 1,
        artist: 1,
        title: "לשונות של אש".into(),
        year: 2017,
        tint: [200, 120, 60],
    }];
    let tracks = TITLES
        .iter()
        .enumerate()
        .map(|(n, title)| Track {
            id: n as u32 + 1,
            album: 1,
            artist: 1,
            title: title.to_string(),
            duration_s: 200,
            number: 1000 + n as u32 + 1,
        })
        .collect();
    Catalog::new(artists, albums, tracks, Vec::new())
}

/// What drawing the list showed besides the picture.
pub struct Drawn {
    pub frame: Vec<u16>,
    /// Each title as it was given to the toolkit, cut to fit where needed.
    pub shown: Vec<String>,
    /// How many times a text was measured to cut the titles.
    pub measurements: u64,
    /// Opening the list: building its rows, cutting included.
    pub open_ms: f64,
}

/// Draws the Songs list of that library.
pub fn draw() -> Result<Drawn, String> {
    let app = App::new(catalog(), Box::new(FakePlayer::new()));
    let mut ui = Ui::new(app).map_err(|e| format!("the interface did not start: {e:?}"))?;
    ui.set_status("9:07", 82);
    ui.advance(16);
    // Home is Artists, Albums, Songs, Settings: open Songs.
    for _ in 0..2 {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    let before = ui.text_measurements();
    let start = std::time::Instant::now();
    ui.button(Button::Play, Press::Short);
    let open_ms = start.elapsed().as_secs_f64() * 1000.0;
    let measurements = ui.text_measurements() - before;
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
    Ok(Drawn {
        frame: ui.frame().to_vec(),
        shown: TITLES.iter().map(|t| ui.fitted_row_title(t)).collect(),
        measurements,
        open_ms,
    })
}

/// FNV-1a over the frame's pixels.
pub fn checksum(frame: &[u16]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for pixel in frame {
        for byte in pixel.to_le_bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

pub fn run(raw: Option<&Path>) -> Result<String, String> {
    let drawn = draw()?;
    let frame = &drawn.frame;
    if let Some(path) = raw {
        let bytes: Vec<u8> = frame.iter().flat_map(|p| p.to_le_bytes()).collect();
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    // How much of the picture is not background: blank titles would show here.
    let lit = frame.iter().filter(|&&p| p != 0).count();
    let mut out = format!(
        "dacos fonttest: {} titles drawn\n  lit pixels              {lit}\n  frame checksum          {:016x}\n  \
         texts measured          {} times, opening the list took {:.1} ms\n",
        TITLES.len(),
        checksum(frame),
        drawn.measurements,
        drawn.open_ms,
    );
    for (title, shown) in TITLES.iter().zip(&drawn.shown) {
        if title != shown {
            // Counted, not printed: a terminal would reorder the letters.
            let kept = shown.trim_end_matches(['…', '\u{200E}', '\u{200F}']);
            out.push_str(&format!(
                "  cut to {} of {} characters, then \"…\"\n",
                kept.chars().count(),
                title.chars().count()
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checksum_is_of_the_pixels() {
        assert_eq!(checksum(&[]), 0xcbf2_9ce4_8422_2325);
        assert_ne!(checksum(&[1, 2]), checksum(&[2, 1]));
    }
}
