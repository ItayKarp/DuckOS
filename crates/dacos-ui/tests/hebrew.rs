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

#[test]
fn hebrew_titles_are_drawn_with_the_font_dacos_carries() {
    let titles = [
        "עומס יתר",
        "שלוש תנועות",
        "אל תלכי מכאן (Live at TEDER)",
        "ה' יברך אותך",
        "Yellow",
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
