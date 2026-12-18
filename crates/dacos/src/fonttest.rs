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
/// brackets, Hebrew with punctuation, Latin, and Latin with Cyrillic.
pub const TITLES: [&str; 6] = [
    "עומס יתר",
    "שלוש תנועות",
    "אל תלכי מכאן (Live at TEDER)",
    "ה' יברך אותך",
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

/// The Songs list of that library, as a frame.
pub fn frame() -> Result<Vec<u16>, String> {
    let app = App::new(catalog(), Box::new(FakePlayer::new()));
    let mut ui = Ui::new(app).map_err(|e| format!("the interface did not start: {e:?}"))?;
    ui.set_status("9:07", 82);
    ui.advance(16);
    // Home is Artists, Albums, Songs, Settings: open Songs.
    for _ in 0..2 {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    ui.button(Button::Play, Press::Short);
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
    Ok(ui.frame().to_vec())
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
    let frame = frame()?;
    if let Some(path) = raw {
        let bytes: Vec<u8> = frame.iter().flat_map(|p| p.to_le_bytes()).collect();
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    // How much of the picture is not background: blank titles would show here.
    let lit = frame.iter().filter(|&&p| p != 0).count();
    Ok(format!(
        "dacos fonttest: {} titles drawn\n  lit pixels              {lit}\n  frame checksum          {:016x}\n",
        TITLES.len(),
        checksum(&frame)
    ))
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
