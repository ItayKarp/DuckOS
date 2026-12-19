//! Wi-Fi: the list of networks, and the keyboard a password is typed with.
//! One test function, because only one interface can exist at a time.
//!
//! The pictures are in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test wifi`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, FakePlayer, FakeWifi, Page, Press, catalog};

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

/// The middle of a key of the first letters, by its row and place there.
fn key(row: f32, at: f32) -> (f32, f32) {
    (at * 24.0 + 12.0, 140.0 + row * 45.0 + 19.0)
}

#[test]
fn a_password_is_typed_with_a_finger_and_with_the_buttons() {
    let mut failures = Vec::new();
    let app =
        App::new(catalog::demo(), Box::new(FakePlayer::new())).with_wifi(Box::new(FakeWifi::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);

    let tap = |ui: &mut Ui, (x, y): (f32, f32)| {
        touch(ui, Touch::Down, x, y);
        touch(ui, Touch::Up, x, y);
    };
    let typed = |ui: &Ui| match ui.app().page() {
        Page::Keyboard(keyboard) => keyboard.text().to_string(),
        other => panic!("not the keyboard: {other:?}"),
    };
    // Settings, Wi-Fi, on.
    let Page::List(home) = ui.app().page() else {
        panic!("Home")
    };
    let settings = home.rows.iter().position(|r| r.title == "Settings");
    for _ in 0..settings.unwrap() {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    for _ in 0..2 {
        ui.button(Button::Play, Press::Short);
        settle(&mut ui);
    }
    ui.button(Button::Play, Press::Short);
    for _ in 0..60 {
        ui.advance(100);
    }
    // The open one is joined at a tap.
    let row = |n: f32| (100.0, 56.0 + (n + 0.5) * 54.0);
    tap(&mut ui, row(2.0));
    for _ in 0..30 {
        ui.advance(100);
    }
    assert!(ui.app().wifi().unwrap().connected().is_some());
    check(&ui, "wifi_networks", &mut failures);

    // The other asks for its password.
    tap(&mut ui, row(2.0));
    settle(&mut ui);
    assert_eq!(typed(&ui), "");
    check(&ui, "wifi_keyboard_empty", &mut failures);
    // Delete and Join have nothing to do yet.
    tap(&mut ui, (220.0, 249.0));
    tap(&mut ui, (220.0, 294.0));
    assert_eq!(typed(&ui), "");

    // A finger that lands beside the letter it means moves over to it: what
    // it is lifted from is typed.
    let (x, y) = key(0.0, 1.0);
    touch(&mut ui, Touch::Down, x, y);
    touch(&mut ui, Touch::Move, x + 24.0, y);
    check(&ui, "wifi_key_under_a_finger", &mut failures);
    assert_eq!(typed(&ui), "");
    touch(&mut ui, Touch::Up, x + 24.0, y);
    assert_eq!(typed(&ui), "e");
    // A drag across the keys is no swipe back, nor up from the edge.
    touch(&mut ui, Touch::Down, 5.0, 180.0);
    touch(&mut ui, Touch::Move, 120.0, 180.0);
    touch(&mut ui, Touch::Move, 227.0, 30.0);
    touch(&mut ui, Touch::Up, 227.0, 30.0);
    assert_eq!(typed(&ui), "ep");

    // A capital for one letter, then figures, which stay.
    tap(&mut ui, (15.0, 249.0));
    tap(&mut ui, key(0.0, 0.0));
    tap(&mut ui, key(0.0, 0.0));
    tap(&mut ui, (20.0, 294.0));
    for n in 0..5 {
        tap(&mut ui, key(0.0, n as f32));
    }
    assert_eq!(typed(&ui), "epQq12345");
    ui.advance(16);
    check(&ui, "wifi_password_typed", &mut failures);

    // Delete takes one at a tap, and goes on while it is held.
    let delete = (220.0, 249.0);
    tap(&mut ui, delete);
    assert_eq!(typed(&ui), "epQq1234");
    touch(&mut ui, Touch::Down, delete.0, delete.1);
    for _ in 0..40 {
        ui.advance(16);
    }
    let held = typed(&ui);
    assert!(held.len() < 7 && !held.is_empty(), "{held}");
    touch(&mut ui, Touch::Up, delete.0, delete.1);
    assert_eq!(typed(&ui), held, "lifting it takes no more");

    // With the buttons: the first press shows where they are.
    ui.button(Button::Next, Press::Short);
    ui.button(Button::Next, Press::Short);
    ui.button(Button::Play, Press::Short);
    assert_eq!(typed(&ui), format!("{held}2"));
    ui.advance(16);
    check(&ui, "wifi_keyboard_buttons", &mut failures);
    for _ in 0..8 {
        ui.button(Button::Play, Press::Short);
    }
    // Join, and the network is joined.
    tap(&mut ui, (220.0, 294.0));
    settle(&mut ui);
    for _ in 0..30 {
        ui.advance(100);
    }
    let joined = ui.app().wifi().unwrap().connected().unwrap();
    assert_eq!(joined.name, "Olive Tree");
    assert!(failures.is_empty(), "{failures:#?}");
}
