//! The equaliser in Settings, Sound: its presets, a new one with a name, and
//! the sliders, which go with a finger that moves up or down on them.
//!
//! One test function, because Slint's platform can be installed once per
//! process. To accept new images: `DACOS_BLESS=1 cargo test -p dacos-ui --test equalizer`

use std::cell::RefCell;
use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;
use std::rc::Rc;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, Equalizer, Explained, FakePlayer, Key, Page, Press, catalog};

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
    for _ in 0..40 {
        let focus = ui.app().page().list().unwrap().focus;
        if focus == row {
            break;
        }
        let way = if focus < row {
            Button::Next
        } else {
            Button::Previous
        };
        ui.walk(way, Press::Short);
        ui.advance(16);
    }
    assert_eq!(ui.app().page().list().unwrap().focus, row, "{title}");
    ui.walk(Button::Play, Press::Short);
    settle(ui);
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

/// A finger that goes somewhere, a frame at a time, and stays down.
fn slide(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    ui.touch(Touch::Down, from.0, from.1);
    ui.advance(16);
    for step in 1..=10 {
        let part = step as f32 / 10.0;
        let x = from.0 + (to.0 - from.0) * part;
        let y = from.1 + (to.1 - from.1) * part;
        ui.touch(Touch::Move, x, y);
        ui.advance(16);
    }
}

/// Presses a key of the keyboard on the screen, by the buttons.
fn press(ui: &mut Ui, key: Key) {
    let Page::Keyboard(keyboard) = ui.app().page() else {
        panic!("no keyboard");
    };
    let keys = keyboard.layer.keys();
    let to = keys.iter().position(|&k| k == key).unwrap();
    for _ in 0..(to + keys.len() - keyboard.focus) % keys.len() {
        ui.walk(Button::Next, Press::Short);
    }
    ui.walk(Button::Play, Press::Short);
    settle(ui);
}

fn levels(ui: &Ui) -> Vec<i8> {
    let curve = ui.app().equalizer().unwrap().curve().unwrap();
    curve.levels().to_vec()
}

/// Chooses with a finger, as nothing is marked then.
fn tap_row(ui: &mut Ui, title: &str) {
    choose(ui, title);
    // The buttons' mark goes with the first touch.
    ui.touch(Touch::Down, 120.0, 12.0);
    ui.touch(Touch::Up, 120.0, 12.0);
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
fn a_preset_is_made_and_its_sliders_go_with_a_finger() {
    let kept = Rc::new(RefCell::new(Vec::new()));
    let told = kept.clone();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::bit_perfect()))
        .with_equalizer(
            Equalizer::default(),
            Box::new(move |now| told.borrow_mut().push(now.clone())),
        )
        .with_volume_limit(100, Box::new(|_| ()))
        .with_start_volume(None, Box::new(|_| ()))
        .with_balance(Default::default(), Box::new(|_| ()))
        .with_mono(false, Box::new(|_| ()));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    choose(&mut ui, "Settings");
    tap_row(&mut ui, "Sound");
    check(&ui, "settings_sound_equalizer");
    hold(&mut ui, 104.0, 79.0);
    assert_eq!(ui.app().explained(), Some(Explained::Equalizer));
    check(&ui, "explained_equalizer");
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);

    // From Bass Boost to one of one's own.
    choose(&mut ui, "Equalizer");
    choose(&mut ui, "Bass Boost");
    choose(&mut ui, "New Preset");
    for c in "Gym".chars() {
        press(&mut ui, Key::Char(c));
    }
    settle(&mut ui);
    check(&ui, "equalizer_name");
    press(&mut ui, Key::Join);
    settle(&mut ui);
    assert!(matches!(ui.app().page(), Page::Bands(_)));
    assert_eq!(levels(&ui), [5, 2, 0, 0, 0]);
    let depth = ui.app().depth();

    // A tap on a slider changes nothing, wherever it is.
    let before = kept.borrow().len();
    for y in [110.0, 168.0, 230.0] {
        tap(&mut ui, 212.0, y);
    }
    assert_eq!(levels(&ui), [5, 2, 0, 0, 0]);

    // Up by three steps, as far as the finger goes. Off its column it is
    // still the finger's, and it stops at the end.
    slide(&mut ui, (212.0, 200.0), (212.0, 164.0));
    assert_eq!(levels(&ui), [5, 2, 0, 0, 3]);
    check(&ui, "equalizer_sliding");
    ui.touch(Touch::Move, 60.0, 30.0);
    ui.advance(16);
    assert_eq!(levels(&ui), [5, 2, 0, 0, 6]);
    ui.touch(Touch::Move, 200.0, 212.0);
    ui.advance(16);
    assert_eq!(levels(&ui), [5, 2, 0, 0, -1]);
    assert_eq!(kept.borrow().len(), before, "not while it moves");
    ui.touch(Touch::Up, 200.0, 212.0);
    settle(&mut ui);
    assert_eq!(kept.borrow().len(), before + 1);
    assert_eq!(
        (levels(&ui), ui.app().depth()),
        (vec![5, 2, 0, 0, -1], depth)
    );
    slide(&mut ui, (120.0, 160.0), (120.0, 184.0));
    ui.touch(Touch::Up, 120.0, 184.0);
    settle(&mut ui);
    assert_eq!(levels(&ui), [5, 2, -2, 0, -1]);
    check(&ui, "equalizer_sliders");

    // Ten of them, each still to be had by itself.
    tap(&mut ui, 180.0, 300.0);
    check(&ui, "equalizer_options");
    tap_row(&mut ui, "Ten Bands");
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    let was = levels(&ui);
    assert_eq!(was.len(), 10);
    for band in [0, 4, 9] {
        let x = 5.0 + 23.0 * (band as f32 + 0.5);
        slide(&mut ui, (x, 180.0), (x, 168.0));
        ui.touch(Touch::Up, x, 168.0);
        settle(&mut ui);
        let mut now = was.clone();
        now[band] += 1;
        assert_eq!(levels(&ui), now);
        slide(&mut ui, (x, 168.0), (x, 180.0));
        ui.touch(Touch::Up, x, 180.0);
        settle(&mut ui);
        assert_eq!(levels(&ui), was);
    }
    check(&ui, "equalizer_ten");

    // Sideways over them it is the way back.
    slide(&mut ui, (40.0, 170.0), (190.0, 172.0));
    ui.touch(Touch::Up, 190.0, 172.0);
    settle(&mut ui);
    assert_eq!(levels(&ui), was);
    assert_eq!(ui.app().page().list().unwrap().title, "Equalizer");
    check(&ui, "settings_equalizer");
    assert_eq!(kept.borrow().last(), ui.app().equalizer());

    // Reset, by its button.
    choose(&mut ui, "Gym");
    tap(&mut ui, 60.0, 300.0);
    assert_eq!(levels(&ui), [0; 10]);

    // Now Playing says so, and that it is bit-perfect once it is off.
    ui.walk(Button::Play, Press::Long);
    settle(&mut ui);
    choose(&mut ui, "Clearer Voices");
    for _ in 0..3 {
        ui.walk(Button::Play, Press::Long);
        settle(&mut ui);
    }
    choose(&mut ui, "Songs");
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);
    assert!(ui.app().player_state().track.is_some());
    check(&ui, "now_playing_equalizer");
}
