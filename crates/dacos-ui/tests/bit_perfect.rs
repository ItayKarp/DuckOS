//! The words under Now Playing's bar while the song reaches the DAC as it is
//! in the file.
//!
//! One test function, because Slint's platform can be installed once per
//! process. To accept new images: `DACOS_BLESS=1 cargo test -p dacos-ui --test bit_perfect`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, FakePlayer, Page, Press, catalog};

fn check(ui: &Ui, name: &str) {
    let got: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&got).unwrap();
        return;
    }
    let file = File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
    let mut want = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut want).unwrap();
    let off = got.iter().zip(&want).filter(|(a, b)| a != b).count();
    assert_eq!(off, 0, "{name}: {off} values differ");
}

/// How much of the place of the words is as light as they are.
fn light(ui: &Ui) -> usize {
    let rows = (243..250).map(|y| &ui.frame()[y * WIDTH + 85..][..70]);
    rows.flatten()
        .filter(|&&p| rgb565_to_rgb888(p).iter().all(|&c| c > 120))
        .count()
}

fn settle(ui: &mut Ui) {
    ui.advance(16);
    // Not for ever: a long name goes on moving.
    for _ in 0..60 {
        if !ui.is_animating() {
            break;
        }
        ui.advance(16);
    }
    ui.advance(16);
}

#[test]
fn now_playing_says_when_the_song_is_bit_perfect() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::bit_perfect()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:41", 82);
    ui.advance(16);
    // Home lists four mixes, then Artists, Albums and Songs: a song.
    for _ in 0..6 {
        ui.walk(Button::Next, Press::Short);
        ui.advance(16);
    }
    for _ in 0..2 {
        ui.walk(Button::Play, Press::Short);
        settle(&mut ui);
    }
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    // The words come with the first song, whose name may still move.
    check(&ui, "now_playing_bit_perfect");
    let said = light(&ui);
    assert!(said > 40, "{said}");

    // While a place in the song is chosen the bar has their place.
    ui.touch(Touch::Down, 120.0, 236.0);
    ui.advance(16);
    ui.touch(Touch::Move, 160.0, 236.0);
    settle(&mut ui);
    assert_eq!(light(&ui), 0);
    ui.touch(Touch::Up, 160.0, 236.0);
    settle(&mut ui);
    assert_eq!(light(&ui), said);
}
