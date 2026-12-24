//! The balance's slider in Settings, Sound: it goes with a finger that slides
//! on it, and with nothing else. And the switch under it, Mono.
//!
//! One test function, because Slint's platform can be installed once per
//! process. To accept new images: `DACOS_BLESS=1 cargo test -p dacos-ui --test balance`

use std::cell::RefCell;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Balance, Button, Explained, FakePlayer, Press, catalog};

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

/// The middle of the slider's row.
const ROW: f32 = 82.0;

/// A finger that slides, a frame at a time, and stays down.
fn slide(ui: &mut Ui, from: f32, to: (f32, f32)) {
    ui.touch(Touch::Down, from, ROW);
    ui.advance(16);
    for step in 1..=10 {
        let part = step as f32 / 10.0;
        let (x, y) = (from + (to.0 - from) * part, ROW + (to.1 - ROW) * part);
        ui.touch(Touch::Move, x, y);
        ui.advance(16);
    }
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
fn the_slider_goes_with_a_finger_and_with_nothing_else() {
    let kept = Rc::new(RefCell::new(Vec::new()));
    let told = kept.clone();
    let mono = Rc::new(RefCell::new(Vec::new()));
    let turned = mono.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_volume_limit(100, Box::new(|_| ()))
        .with_start_volume(None, Box::new(|_| ()))
        .with_balance(
            Balance::default(),
            Box::new(move |b| told.borrow_mut().push(b.at())),
        )
        .with_mono(false, Box::new(move |on| turned.borrow_mut().push(on)))
        .with_dac_filter(Default::default(), Box::new(|_| ()))
        .with_nos(false, Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    choose(&mut ui, "Settings");
    choose(&mut ui, "Sound");
    choose(&mut ui, "Balance");
    let at = |ui: &Ui| ui.app().balance().at();

    // A tap on it, anywhere, changes nothing: it could be a surprise.
    for x in [30.0, 60.0, 120.0, 200.0] {
        ui.touch(Touch::Down, x, ROW);
        ui.advance(16);
        ui.touch(Touch::Up, x, ROW);
        settle(&mut ui);
        assert_eq!(at(&ui), 0, "at {x}");
    }
    check(&ui, "settings_balance_center");

    // It goes as far as the finger does, from wherever that went down; the
    // way back is no swipe, and it is kept once the finger is gone.
    let depth = ui.app().depth();
    slide(&mut ui, 60.0, (84.0, ROW));
    assert_eq!(at(&ui), 3);
    assert!(kept.borrow().is_empty());
    // Off the row it is still the finger's.
    ui.touch(Touch::Move, 220.0, 200.0);
    ui.advance(16);
    assert_eq!(at(&ui), Balance::END);
    ui.touch(Touch::Move, 84.0, 200.0);
    ui.advance(16);
    ui.touch(Touch::Up, 84.0, 200.0);
    settle(&mut ui);
    assert_eq!((at(&ui), ui.app().depth()), (3, depth));
    assert_eq!(*kept.borrow(), [3]);
    check(&ui, "settings_balance");

    slide(&mut ui, 230.0, (5.0, ROW));
    ui.touch(Touch::Up, 5.0, ROW);
    settle(&mut ui);
    assert_eq!(at(&ui), -Balance::END);
    check(&ui, "settings_balance_left");

    // The row under them puts it back.
    ui.touch(Touch::Down, 60.0, 170.0);
    ui.advance(16);
    ui.touch(Touch::Up, 60.0, 170.0);
    settle(&mut ui);
    assert_eq!(at(&ui), 0);
    assert_eq!(*kept.borrow(), [3, -Balance::END, 0]);

    // Beside the slider the swipe back is as ever.
    ui.touch(Touch::Down, 40.0, 240.0);
    for x in 1..=12 {
        ui.touch(Touch::Move, 40.0 + x as f32 * 12.0, 240.0);
        ui.advance(16);
    }
    ui.touch(Touch::Up, 184.0, 240.0);
    settle(&mut ui);
    let list = ui.app().page().list().unwrap();
    assert_eq!(list.title, "Sound");
    check(&ui, "settings_sound_balance");

    // Held, in the third row, it says what it does.
    hold(&mut ui, 92.0, 187.0);
    assert_eq!(ui.app().explained(), Some(Explained::Balance));
    check(&ui, "explained_balance");
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);

    // Mono, in the row after it: held, and tapped.
    let tap = |ui: &mut Ui, x: f32| {
        ui.touch(Touch::Down, x, 249.0);
        ui.advance(16);
        ui.touch(Touch::Up, x, 249.0);
        settle(ui);
    };
    hold(&mut ui, 78.0, 249.0);
    assert_eq!(ui.app().explained(), Some(Explained::Mono));
    check(&ui, "explained_mono");
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    tap(&mut ui, 208.0);
    assert_eq!(*mono.borrow(), [true]);
    check(&ui, "settings_mono_on");
    tap(&mut ui, 208.0);
    assert_eq!(*mono.borrow(), [true, false]);
}
