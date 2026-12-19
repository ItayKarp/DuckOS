//! Hebrew titles are drawn, right to left, with the font DACOS carries.
//!
//! A third of the owner's library is tagged in Hebrew. The interface's own
//! font has no Hebrew letters and the player has no system fonts, so without
//! a font of its own DACOS showed those titles blank. This renders a list of
//! Hebrew and mixed titles and compares it with a stored image, which was
//! made with Noto Sans Hebrew: a different font, or no font, fails it.
//!
//! In a file of its own because Slint's platform can be installed once per
//! process. To accept a new image: `DACOS_BLESS=1 cargo test -p dacos-ui --test hebrew`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, TRANSITION_MS, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::catalog::{Album, Artist, Catalog, Track};
use dacos_ui_model::{App, Button, FakePlayer, Press};

fn catalog(titles: &[&str]) -> Catalog {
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
    let tracks = titles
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

fn rgb(ui: &Ui) -> Vec<u8> {
    ui.frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect()
}

/// The first and last column that the title of row `row` of the list has
/// ink in. Rows here are 54 pixels high under a 56-pixel header, the title
/// is in the 22 pixels from 8 down, and its box starts right of the art and
/// ends at 228, short of the round end of the focus bar.
fn title_ink(frame: &[u16], row: usize) -> (usize, usize) {
    let top = 56 + 54 * row + 8;
    // The focus bar's own colour is not quite the same all the way across,
    // so ink is what differs from it clearly.
    let green = |x: usize, y: usize| i32::from(rgb565_to_rgb888(frame[y * WIDTH + x])[1]);
    let inked = |x: usize| (top..top + 22).any(|y| (green(x, y) - green(52, y)).abs() > 24);
    let columns: Vec<usize> = (58..232).filter(|&x| inked(x)).collect();
    (columns[0], *columns.last().unwrap())
}

#[test]
fn hebrew_titles_are_drawn_with_the_font_dacos_carries() {
    let titles = [
        "עומס יתר",
        "Yellow",
        "אל תלכי מכאן (Live at TEDER)",
        "Live at TEDER: אל תלכי מכאן הלילה",
        "שיר ארוך מאוד שלא נכנס בשורה אחת",
        "שלוש תנועות",
        "Feeling Good (из фильма)",
    ];
    let app = App::new(catalog(&titles), Box::new(FakePlayer::new()));
    let mut ui = Ui::new(app).unwrap();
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
    assert!(!ui.is_animating());
    let actual = rgb(&ui);

    // The font really was handed to the toolkit.
    let fonts = std::env::var_os("SLINT_FONT_PATH").expect("the font folder was set");
    assert!(Path::new(&fonts).join("NotoSansHebrew.ttf").exists());

    // A line that reads right to left is set against the right edge of its
    // box, and one that reads left to right against the left edge. Which way
    // a mixed line reads is decided by its first letter.
    let (left, right) = (58, 228);
    let (hebrew, english) = (title_ink(ui.frame(), 0), title_ink(ui.frame(), 1));
    assert!(hebrew.1 >= right - 3, "ends at {}", hebrew.1);
    assert!(hebrew.0 > left + 40, "starts at {}", hebrew.0);
    assert!(english.0 <= left + 3, "starts at {}", english.0);
    assert!(english.1 < right - 40, "ends at {}", english.1);
    let hebrew_first = title_ink(ui.frame(), 2);
    assert!(hebrew_first.1 >= right - 3, "ends at {}", hebrew_first.1);
    let english_first = title_ink(ui.frame(), 3);
    assert!(english_first.0 <= left + 3, "starts at {}", english_first.0);

    // A title too long for its row loses its end, in reading order, whichever
    // way its letters run. (The toolkit's own cut takes the left or right of
    // the picture, which for a mixed title is the middle of the text.)
    let room = ui.row_title_box();
    for title in &titles[2..5] {
        assert!(
            ui.row_title_width(title) > room,
            "{title} is meant not to fit"
        );
        let shown = ui.fitted_row_title(title);
        let kept = shown.trim_end_matches(['…', '\u{200E}', '\u{200F}']);
        assert!(shown.contains('…'), "{shown}");
        assert!(
            kept.len() < title.len() && title.starts_with(kept),
            "{shown}"
        );
        assert!(
            ui.row_title_width(&shown) <= room,
            "{shown} still does not fit"
        );
        // And it is the longest beginning that fits: one more letter is too many.
        let rest = &title[kept.len()..];
        let more = rest.trim_start().chars().next().unwrap();
        let gap = &rest[..rest.len() - rest.trim_start().len()];
        let longer = format!("{kept}{gap}{more}…");
        assert!(
            ui.row_title_width(&longer) > room,
            "{shown} could be longer"
        );
    }
    assert_eq!(ui.fitted_row_title("עומס יתר"), "עומס יתר");
    let english = "A long English title that the toolkit shortens by itself";
    assert_eq!(ui.fitted_row_title(english), english);
    // Drawing more frames measures nothing more.
    let measured = ui.text_measurements();
    for _ in 0..30 {
        ui.advance(33);
    }
    assert_eq!(ui.text_measurements(), measured);

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/hebrew_songs.png");
    if std::env::var_os("DACOS_BLESS").is_some() || !path.exists() {
        let mut encoder = png::Encoder::new(
            BufWriter::new(File::create(&path).unwrap()),
            WIDTH as u32,
            HEIGHT as u32,
        );
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&actual)
            .unwrap();
        eprintln!("wrote {}", path.display());
        return;
    }
    let mut reader = png::Decoder::new(BufReader::new(File::open(&path).unwrap()))
        .read_info()
        .unwrap();
    let mut expected = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut expected).unwrap();
    expected.truncate(info.buffer_size());
    let different = actual
        .chunks(3)
        .zip(expected.chunks(3))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        different,
        0,
        "{different} pixels differ from {}",
        path.display()
    );
}
