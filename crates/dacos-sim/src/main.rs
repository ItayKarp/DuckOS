//! The DACOS simulator.
//!
//! Shows the interface in a desktop window at the panel's exact 240×320
//! pixels, enlarged with nearest-neighbour scaling so every pixel is visible.
//! The frame comes from the same software renderer and RGB565 buffer the
//! player will use; only the last step (showing the buffer) differs.
//!
//! Keys stand in for the six buttons:
//!
//! | Key            | Device button                              |
//! |----------------|--------------------------------------------|
//! | Up / Down      | Previous / Next                            |
//! | Enter or Space | Play (hold for a long press: back)         |
//! | `=` / `-`      | Volume up / down                           |
//! | P              | Power (screen off and on)                  |
//! | S              | Save a screenshot (not a device button)    |
//! | Esc            | Quit                                       |
//!
//! The mouse is the touchscreen.

use std::fs::File;
use std::io::BufWriter;
use std::process::ExitCode;
use std::time::Instant;

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, Button, FakePlayer, PressDetector, catalog};
use minifb::{Key, MouseButton, MouseMode, Scale, Window, WindowOptions};

const KEYS: [(Key, Button); 9] = [
    (Key::Up, Button::Previous),
    (Key::Down, Button::Next),
    (Key::Enter, Button::Play),
    (Key::Space, Button::Play),
    (Key::Equal, Button::VolumeUp),
    (Key::NumPadPlus, Button::VolumeUp),
    (Key::Minus, Button::VolumeDown),
    (Key::NumPadMinus, Button::VolumeDown),
    (Key::P, Button::Power),
];

struct Options {
    scale: Scale,
    /// Quit after this many milliseconds (for automated smoke tests).
    exit_after_ms: Option<u64>,
}

fn parse_args() -> Result<Options, String> {
    let mut options = Options {
        scale: Scale::X2,
        exit_after_ms: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--scale" => {
                options.scale = match args.next().as_deref() {
                    Some("1") => Scale::X1,
                    Some("2") => Scale::X2,
                    Some("4") => Scale::X4,
                    other => return Err(format!("--scale takes 1, 2 or 4, not {other:?}")),
                }
            }
            "--exit-after-ms" => {
                let value = args.next().ok_or("--exit-after-ms needs a number")?;
                options.exit_after_ms = Some(
                    value
                        .parse()
                        .map_err(|_| format!("not a number: {value}"))?,
                );
            }
            "-h" | "--help" => {
                println!("usage: dacos-sim [--scale 1|2|4]\n");
                println!("  Up / Down       Previous / Next");
                println!("  Enter or Space  Play (hold: back)");
                println!("  = / -           Volume up / down");
                println!("  P               Power (screen off and on)");
                println!("  S               Save a screenshot to the current folder");
                println!("  Esc             Quit");
                println!("  Mouse           Touch");
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(options)
}

/// Local wall-clock time as `H:MM`.
fn local_clock() -> String {
    // SAFETY: `time` and `localtime_r` are given valid pointers to locals, and
    // `tm` is fully written by `localtime_r` before it is read.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return "--:--".to_string();
        }
        format!("{}:{:02}", tm.tm_hour, tm.tm_min)
    }
}

fn save_screenshot(ui: &Ui, number: u32) -> std::io::Result<String> {
    let name = format!("dacos-screenshot-{number:02}.png");
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(&name)?),
        WIDTH as u32,
        HEIGHT as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = ui
        .frame()
        .iter()
        .flat_map(|&p| rgb565_to_rgb888(p))
        .collect();
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(&data))
        .map_err(std::io::Error::other)?;
    Ok(name)
}

fn run(options: Options) -> Result<(), Box<dyn std::error::Error>> {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()));
    let mut ui = Ui::new(app)?;
    ui.set_status(&local_clock(), 82);

    let mut window = Window::new(
        "DACOS simulator · ↑↓ move · Enter select (hold: back) · = − volume · P screen",
        WIDTH,
        HEIGHT,
        WindowOptions {
            scale: options.scale,
            ..WindowOptions::default()
        },
    )?;
    window.set_target_fps(60);

    let mut pixels = vec![0u32; WIDTH * HEIGHT];
    let mut dirty = true;
    let mut detector = PressDetector::new();
    let mut touching = false;
    let mut last_touch = (0.0f32, 0.0f32);
    let mut screenshots = 0;
    let started = Instant::now();
    let mut last = started;
    let mut last_clock_check = 0u64;

    while window.is_open() && !window.is_key_down(Key::Escape) {
        let now = Instant::now();
        let now_ms = now.duration_since(started).as_millis() as u64;
        let elapsed_ms = now.duration_since(last).as_millis() as u32;
        last = now;
        if options.exit_after_ms.is_some_and(|limit| now_ms >= limit) {
            break;
        }

        // Keys → button presses.
        for key in window.get_keys_pressed(minifb::KeyRepeat::No) {
            if key == Key::S {
                screenshots += 1;
                match save_screenshot(&ui, screenshots) {
                    Ok(name) => println!("saved {name}"),
                    Err(e) => eprintln!("could not save a screenshot: {e}"),
                }
            }
            if let Some(&(_, button)) = KEYS.iter().find(|(k, _)| *k == key)
                && let Some(press) = detector.down(button, now_ms, ui.app().context())
            {
                ui.button(button, press);
            }
        }
        for key in window.get_keys_released() {
            if let Some(&(_, button)) = KEYS.iter().find(|(k, _)| *k == key)
                && let Some(press) = detector.up(button)
            {
                ui.button(button, press);
            }
        }
        for (button, press) in detector.poll(now_ms) {
            ui.button(button, press);
        }

        // Mouse → touch.
        let down = window.get_mouse_down(MouseButton::Left);
        if let Some((x, y)) = window.get_mouse_pos(MouseMode::Clamp) {
            if down && !touching {
                ui.touch(Touch::Down, x, y);
            } else if down && (x, y) != last_touch {
                ui.touch(Touch::Move, x, y);
            } else if !down && touching {
                ui.touch(Touch::Up, x, y);
            }
            last_touch = (x, y);
        } else if touching && !down {
            ui.touch(Touch::Up, last_touch.0, last_touch.1);
        }
        touching = down;

        // The status bar clock, checked once a second.
        if now_ms - last_clock_check >= 1_000 {
            last_clock_check = now_ms;
            ui.set_status(&local_clock(), 82);
        }

        if ui.advance(elapsed_ms) {
            dirty = true;
        }
        if dirty {
            for (out, &pixel) in pixels.iter_mut().zip(ui.frame()) {
                let [r, g, b] = rgb565_to_rgb888(pixel);
                *out = (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b);
            }
            window.update_with_buffer(&pixels, WIDTH, HEIGHT)?;
            dirty = false;
        } else {
            // Nothing changed: keep the window responsive without redrawing.
            window.update();
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let options = match parse_args() {
        Ok(options) => options,
        Err(message) => {
            eprintln!("dacos-sim: {message}");
            return ExitCode::from(64);
        }
    };
    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("dacos-sim: {e}");
            ExitCode::FAILURE
        }
    }
}
