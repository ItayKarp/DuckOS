//! The first-time set-up. One test function, because only one interface can
//! exist at a time.
//!
//! The pictures are in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test set_up`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, FakeClock, FakePlayer, FakeWifi, Press, catalog};

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
    ui.advance(16);
    assert!(!ui.is_animating());
}

fn touch(ui: &mut Ui, kind: Touch, x: f32, y: f32) -> bool {
    ui.touch(kind, x, y);
    ui.advance(16)
}

fn check(ui: &Ui, name: &str, failures: &mut Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    let actual: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    if std::env::var_os("DACOS_BLESS").is_some() {
        let file = BufWriter::new(File::create(&path).unwrap());
        let mut encoder = png::Encoder::new(file, WIDTH as u32, HEIGHT as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&actual).unwrap();
        return;
    }
    let mut reader = png::Decoder::new(BufReader::new(File::open(&path).unwrap()))
        .read_info()
        .unwrap();
    let mut expected = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut expected).unwrap();
    if expected != actual {
        failures.push(name.to_string());
    }
}

#[test]
fn the_set_up_leads_to_home() {
    let mut failures = Vec::new();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_clock(Box::new(FakeClock::new(1_583_178_083, 0)))
        .with_wifi(Box::new(FakeWifi::new()))
        .with_set_up(Box::new(|| ()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_battery(82);
    let wait = |ui: &mut Ui| {
        for _ in 0..50 {
            ui.advance(100);
        }
    };
    let tap = |ui: &mut Ui, (x, y): (f32, f32)| {
        touch(ui, Touch::Down, x, y);
        touch(ui, Touch::Up, x, y);
        settle(ui);
    };
    let title = |ui: &Ui| ui.app().page().list().unwrap().title.clone();
    wait(&mut ui);
    check(&ui, "set_up_welcome", &mut failures);

    // Neither the panel nor a swipe leads out of it.
    touch(&mut ui, Touch::Down, 120.0, 4.0);
    touch(&mut ui, Touch::Move, 120.0, 80.0);
    touch(&mut ui, Touch::Move, 120.0, 200.0);
    touch(&mut ui, Touch::Up, 120.0, 200.0);
    settle(&mut ui);
    touch(&mut ui, Touch::Down, 20.0, 200.0);
    touch(&mut ui, Touch::Move, 120.0, 200.0);
    touch(&mut ui, Touch::Up, 200.0, 200.0);
    settle(&mut ui);
    wait(&mut ui);
    assert_eq!(title(&ui), "Welcome");

    let row = |ui: &Ui, title: &str| {
        let rows = &ui.app().page().list().unwrap().rows;
        rows.iter().position(|r| r.title == title).unwrap()
    };
    let press = |ui: &mut Ui, at: usize| {
        while ui.app().page().list().unwrap().focus != at {
            let down = ui.app().page().list().unwrap().focus < at;
            let button = if down { Button::Next } else { Button::Previous };
            ui.button(button, Press::Short);
        }
        ui.button(Button::Play, Press::Short);
        settle(ui);
    };
    // The cafe's network, by finger.
    tap(&mut ui, (100.0, 24.0 + 48.0 + 3.5 * 54.0));
    wait(&mut ui);
    assert!(ui.app().wifi().unwrap().connected().is_some());
    check(&ui, "set_up_connected", &mut failures);
    let next = row(&ui, "Continue");
    press(&mut ui, next);
    assert_eq!(title(&ui), "Time Zone");
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    for (page, button) in [
        ("Welcome", "Continue"),
        ("Time Zone", "Asia"),
        ("Asia", "Jerusalem"),
    ] {
        assert_eq!(title(&ui), page);
        let at = row(&ui, button);
        press(&mut ui, at);
    }
    assert_eq!(title(&ui), "Today");
    wait(&mut ui);
    check(&ui, "set_up_done", &mut failures);

    // Home is whole: down into a list and back, and the panel comes.
    press(&mut ui, 0);
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    assert_eq!(title(&ui), "Today");
    assert!(failures.is_empty(), "{failures:#?}");
}
