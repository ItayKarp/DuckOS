//! The sleep timer, from Settings and from the song that is on.
//!
//! One test: the toolkit allows one interface a process.

use std::cmp::Ordering;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{
    App, Button, Command, Explained, FakeClock, FakePlayer, Page, Press, SleepAfter, TextSize,
    catalog,
};

fn check(ui: &Ui, name: &str) {
    check_pixels(ui.frame(), name);
}

/// A picture as wide as the screen, however many rows it has.
fn check_pixels(pixels: &[u16], name: &str) {
    let got: Vec<u8> = pixels.iter().flat_map(|&p| rgb565_to_rgb888(p)).collect();
    let rows = pixels.len() / WIDTH;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, rows as u32);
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
    loop {
        let way = match row.cmp(&ui.app().page().list().unwrap().focus) {
            Ordering::Less => Button::Previous,
            Ordering::Equal => break,
            Ordering::Greater => Button::Next,
        };
        ui.walk(way, Press::Short);
        ui.advance(16);
    }
    ui.walk(Button::Play, Press::Short);
    settle(ui);
}

fn back(ui: &mut Ui) {
    ui.walk(Button::Play, Press::Long);
    settle(ui);
}

/// As a finger sees it: no bar.
fn by_hand(ui: &mut Ui) {
    ui.touch(Touch::Down, 120.0, 40.0);
    ui.advance(16);
    ui.touch(Touch::Up, 120.0, 40.0);
    settle(ui);
}

#[test]
fn the_sleep_timer_is_in_settings_and_with_the_song() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_text_size(Default::default(), Box::new(|_| ()))
        .with_screen_off_after(None, Box::new(|_| ()))
        .with_sleep_timer();
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    choose(&mut ui, "Songs");
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);

    // From the song that is on.
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    ui.command(Command::SongMenu);
    settle(&mut ui);
    by_hand(&mut ui);
    check(&ui, "sleep_timer_song_menu");
    choose(&mut ui, "Sleep Timer");
    by_hand(&mut ui);
    check(&ui, "sleep_timer_off");
    choose(&mut ui, "30 Minutes");
    assert_eq!(ui.app().sleeps_after(), SleepAfter::Minutes(30));
    // What is left is said as it goes.
    for _ in 0..5 * 60 + 5 {
        ui.advance(1_000);
    }
    check(&ui, "sleep_timer_30");
    let left = |ui: &Ui, title: &str| {
        let rows = &ui.app().page().list().unwrap().rows;
        let row = rows.iter().find(|r| r.title == title).unwrap();
        row.value.clone()
    };
    assert_eq!(left(&ui, "30 Minutes"), "25 min left");
    // Back in the menu it was opened from.
    back(&mut ui);
    let rows = &ui.app().page().list().unwrap().rows;
    assert_eq!(rows.last().unwrap().value, "25 min");

    while ui.app().depth() > 1 {
        back(&mut ui);
    }
    choose(&mut ui, "Settings");
    by_hand(&mut ui);
    check(&ui, "sleep_timer_settings");
    for y in (65..310).step_by(20) {
        ui.touch(Touch::Down, 60.0, y as f32);
        for _ in 0..32 {
            ui.advance(16);
        }
        if ui.app().explained().is_some() {
            ui.touch(Touch::Up, 60.0, y as f32);
            settle(&mut ui);
            break;
        }
        ui.touch(Touch::Move, 60.0, 30.0);
        ui.touch(Touch::Up, 60.0, 30.0);
        settle(&mut ui);
    }
    assert_eq!(ui.app().explained(), Some(Explained::SleepTimer));
    check(&ui, "sleep_timer_explained");
    back(&mut ui);
    choose(&mut ui, "Display");
    choose(&mut ui, "Text Size");
    choose(&mut ui, TextSize::Large.name());
    back(&mut ui);
    back(&mut ui);
    choose(&mut ui, "Sleep Timer");
    by_hand(&mut ui);
    check(&ui, "sleep_timer_large");
    choose(&mut ui, "End of Song");
    assert_eq!(left(&ui, "30 Minutes"), "");
    check(&ui, "sleep_timer_song");
}
