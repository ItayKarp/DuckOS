//! Software Update: its page, the message about a new version and the mark
//! on Settings. One test function, because only one interface can exist at
//! a time.
//!
//! The pictures are in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test updates`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{BANNER_MS, HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{
    App, Button, Command, Ending, FakeClock, FakePlayer, FakeUpdates, FakeWifi, Page, Press, Wifi,
    catalog,
};

fn pass(ui: &mut Ui, ms: u64) {
    for _ in 0..ms.div_ceil(16) {
        ui.advance(16);
    }
}

fn settle(ui: &mut Ui) {
    pass(ui, TRANSITION_MS + 50);
    assert!(!ui.is_animating());
}

fn tap(ui: &mut Ui, y: f32) {
    ui.touch(Touch::Down, 120.0, y);
    ui.advance(16);
    ui.touch(Touch::Up, 120.0, y);
    ui.advance(16);
}

/// The middle of a row of a page with two lines a row.
fn row(n: f32) -> f32 {
    56.0 + (n + 0.5) * 54.0
}

fn title(ui: &Ui) -> &str {
    match ui.app().page() {
        Page::List(list) => &list.title,
        _ => "",
    }
}

fn check(ui: &Ui, name: &str, failures: &mut Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/golden/{name}.png"));
    let pixels = ui.frame().iter();
    let actual: Vec<u8> = pixels.flat_map(|&p| rgb565_to_rgb888(p)).collect();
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
fn a_new_version_is_said_shown_downloaded_and_installed() {
    let mut failures = Vec::new();
    let mut wifi = FakeWifi::new();
    wifi.set_power(true);
    for _ in 0..40 {
        wifi.tick(100);
    }
    wifi.join("Corner Cafe", None);
    wifi.tick(5_000);
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_version("0.3.0")
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_wifi(Box::new(wifi))
        .with_updates(Box::new(FakeUpdates::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_battery(82);

    // It finds one by itself, and says so over Home.
    pass(&mut ui, 2_000);
    check(&ui, "update_message", &mut failures);
    // A finger pushes it away, and nothing is pressed.
    ui.touch(Touch::Down, 120.0, 50.0);
    ui.touch(Touch::Move, 120.0, 36.0);
    ui.touch(Touch::Up, 120.0, 30.0);
    pass(&mut ui, 400);
    assert_eq!(ui.app().depth(), 1);
    // It does not come back; the mark on Settings stays.
    pass(&mut ui, BANNER_MS);
    // The first press shows where the buttons are.
    for _ in 0..9 {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    pass(&mut ui, 100);
    check(&ui, "update_mark_on_home", &mut failures);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    ui.touch(Touch::Down, 120.0, 250.0);
    ui.touch(Touch::Move, 120.0, 120.0);
    ui.touch(Touch::Up, 120.0, 120.0);
    pass(&mut ui, 1_500);
    check(&ui, "update_mark_in_settings", &mut failures);
    let Page::List(settings) = ui.app().page() else {
        panic!("Settings")
    };
    let at = settings.rows.iter().position(|r| r.badge).unwrap();
    while ui.app().page().list().unwrap().focus != at {
        let up = ui.app().page().list().unwrap().focus > at;
        let button = if up { Button::Previous } else { Button::Next };
        ui.button(button, Press::Short);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(title(&ui), "Software Update");
    tap(&mut ui, row(0.0));
    pass(&mut ui, 100);
    check(&ui, "update_offered", &mut failures);

    // What is new, in lines that fit.
    tap(&mut ui, row(2.0));
    settle(&mut ui);
    assert_eq!(title(&ui), "What's New");
    check(&ui, "update_whats_new", &mut failures);
    ui.command(Command::Back);
    settle(&mut ui);

    tap(&mut ui, row(1.0));
    pass(&mut ui, 3_400);
    check(&ui, "update_downloading", &mut failures);
    // It goes on elsewhere, and says when it is done.
    ui.command(Command::Back);
    settle(&mut ui);
    pass(&mut ui, 5_200);
    check(&ui, "update_ready_message", &mut failures);
    tap(&mut ui, 50.0);
    settle(&mut ui);
    assert_eq!(title(&ui), "Software Update");
    check(&ui, "update_ready", &mut failures);

    // The way back asks first.
    tap(&mut ui, row(4.0));
    settle(&mut ui);
    check(&ui, "update_go_back", &mut failures);
    tap(&mut ui, row(1.0));
    settle(&mut ui);
    assert_eq!(ui.app().ending(), None);
    tap(&mut ui, row(1.0));
    assert_eq!(ui.app().ending(), Some(Ending::Change));
    assert!(failures.is_empty(), "{failures:#?}");
}
