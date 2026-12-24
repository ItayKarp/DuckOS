//! Crossfade and After an Album in Settings, Sound: their choices, and what
//! they say of themselves.
//!
//! One test function, because Slint's platform can be installed once per
//! process. To accept new images: `DACOS_BLESS=1 cargo test -p dacos-ui --test crossfade`

use std::cell::RefCell;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, Explained, FakePlayer, Press, catalog};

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

fn settle(ui: &mut Ui) {
    ui.advance(16);
    for _ in 0..100 {
        if !ui.is_animating() {
            break;
        }
        ui.advance(16);
    }
    ui.advance(16);
}

fn choose(ui: &mut Ui, title: &str) {
    let list = ui.app().page().list().unwrap();
    let row = list.rows.iter().position(|r| r.title == title);
    let row = row.unwrap_or_else(|| panic!("no row {title}"));
    while ui.app().page().list().unwrap().focus != row {
        ui.walk(Button::Next, Press::Short);
        ui.advance(16);
    }
    ui.walk(Button::Play, Press::Short);
    settle(ui);
}

/// A finger that rests on a place until something comes of it, and is lifted.
fn hold(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    for _ in 0..32 {
        ui.advance(16);
    }
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

#[test]
fn how_long_songs_fade_into_each_other_is_chosen() {
    let kept = Rc::new(RefCell::new(Vec::new()));
    let told = kept.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_mono(false, Box::new(|_| ()))
        .with_crossfade(0, Box::new(move |s| told.borrow_mut().push(s)))
        .with_next_album(false, Box::new(|_| ()))
        .with_dac_filter(Default::default(), Box::new(|_| ()))
        .with_nos(false, Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    choose(&mut ui, "Settings");
    choose(&mut ui, "Sound");
    choose(&mut ui, "Crossfade");
    let titles = |ui: &Ui| -> Vec<String> {
        let rows = &ui.app().page().list().unwrap().rows;
        rows.iter().map(|r| r.title.clone()).collect()
    };
    let all = [
        "Off",
        "2 seconds",
        "4 seconds",
        "6 seconds",
        "8 seconds",
        "12 seconds",
    ];
    assert_eq!(titles(&ui), all);
    choose(&mut ui, "6 seconds");
    // The same again is no choice.
    choose(&mut ui, "6 seconds");
    assert_eq!(*kept.borrow(), [6]);
    check(&ui, "settings_crossfade");

    // The row says what was chosen; held, what it does.
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    let rows = &ui.app().page().list().unwrap().rows;
    assert_eq!(
        (rows[1].title.as_str(), rows[1].subtitle.as_str()),
        ("Crossfade", "6 seconds")
    );
    hold(&mut ui, 78.0, 141.0);
    assert_eq!(ui.app().explained(), Some(Explained::Crossfade));
    check(&ui, "explained_crossfade");
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);

    choose(&mut ui, "Crossfade");
    let list = ui.app().page().list().unwrap();
    assert_eq!(list.focus, 3, "it opens at what was chosen");
    let row = list.rows.iter().position(|r| r.title == "Off").unwrap();
    while ui.app().page().list().unwrap().focus > row {
        ui.walk(Button::Previous, Press::Short);
    }
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(*kept.borrow(), [6, 0]);

    // After an Album, in the row under it.
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    hold(&mut ui, 78.0, 195.0);
    assert_eq!(ui.app().explained(), Some(Explained::AfterAnAlbum));
    check(&ui, "explained_after_an_album");
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    choose(&mut ui, "After an Album");
    choose(&mut ui, "Next Album");
    check(&ui, "settings_after_an_album");
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    let row = &ui.app().page().list().unwrap().rows[2];
    assert_eq!(row.subtitle, "Next Album");
}
