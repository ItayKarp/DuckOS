//! The start-up film, frame by frame, against golden images, and its hand
//! over to the home screen.
//!
//! The film needs no toolkit, so its frames are exact by construction. The
//! hand-over needs the interface, and Slint's platform can be installed once
//! per process, so everything is in one test function.
//!
//! To accept new images after an intended change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test boot`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};

use dacos_ui::boot::{BLOOM_MS, HOLD_MS, LOOP_MS, PASS_MS, STEP_MS};
use dacos_ui::{Boot, HEIGHT, TRANSITION_MS, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, FakePlayer, catalog};

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn write_png(path: &Path, data: &[u8]) {
    let mut encoder = png::Encoder::new(
        BufWriter::new(File::create(path).unwrap()),
        WIDTH as u32,
        HEIGHT as u32,
    );
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(data)
        .unwrap();
}

fn read_png(path: &Path) -> Vec<u8> {
    let mut reader = png::Decoder::new(BufReader::new(File::open(path).unwrap()))
        .read_info()
        .unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    data.truncate(info.buffer_size());
    data
}

/// Compares `frame` with `tests/golden/<name>.png`.
fn check(frame: &[u16], name: &str, failures: &mut Vec<String>) {
    let path = golden_dir().join(format!("{name}.png"));
    let actual: Vec<u8> = frame.iter().flat_map(|&p| rgb565_to_rgb888(p)).collect();
    if std::env::var_os("DACOS_BLESS").is_some() || !path.exists() {
        write_png(&path, &actual);
        eprintln!("wrote {}", path.display());
        return;
    }
    let expected = read_png(&path);
    if expected != actual {
        let differing = expected
            .chunks(3)
            .zip(actual.chunks(3))
            .filter(|(a, b)| a != b)
            .count();
        let actual_path = std::env::temp_dir().join(format!("dacos-golden-{name}.actual.png"));
        write_png(&actual_path, &actual);
        failures.push(format!(
            "{name}: {differing} pixels differ; actual frame at {}",
            actual_path.display()
        ));
    }
}

#[test]
fn the_film_matches_its_golden_images_and_gives_way_to_home() {
    let mut failures = Vec::new();
    let mut boot = Boot::new();

    // Before anything is drawn: the hub and the six dots.
    check(boot.frame(), "boot_01_empty", &mut failures);

    // The first petal, half drawn.
    boot.advance(130);
    check(boot.frame(), "boot_02_first_petal_half", &mut failures);

    // The second petal on its way while the first fades.
    boot.advance(STEP_MS as u32 - 130 + 100);
    check(
        boot.frame(),
        "boot_03_second_petal_first_fading",
        &mut failures,
    );

    // The interface is ready half way through the fifth petal of the second
    // round. That petal is finished, then the rest come back.
    boot.advance((LOOP_MS + 4 * STEP_MS + 130) as u32 - (STEP_MS as u32 + 100));
    boot.finish();
    check(
        boot.frame(),
        "boot_04_fifth_petal_second_round",
        &mut failures,
    );
    boot.advance(STEP_MS as u32 - 130 + 200);
    check(boot.frame(), "boot_05_the_rest_coming_back", &mut failures);
    assert!(!boot.is_done());

    // The whole logo, held.
    boot.advance(BLOOM_MS as u32 - 200);
    check(boot.frame(), "boot_06_logo", &mut failures);
    assert!(!boot.is_done());
    assert!(
        !boot.advance(HOLD_MS as u32),
        "nothing moves while it is held"
    );
    assert!(boot.is_done());

    // A film that is told at once still draws every petal first.
    let mut quick = Boot::new();
    quick.finish();
    let mut frames = 0;
    let mut clock = 0;
    while !quick.is_done() {
        quick.advance(33);
        clock += 33;
        frames += 1;
        assert!(frames < 1000, "the film does not end");
    }
    assert!(clock >= PASS_MS + BLOOM_MS + HOLD_MS);
    assert!(clock < PASS_MS + BLOOM_MS + HOLD_MS + 33);
    assert_eq!(quick.frame(), boot.frame(), "both end on the logo");

    // Home shows through the logo.
    let mut ui = Ui::new(App::new(catalog::demo(), Box::new(FakePlayer::new()))).unwrap();
    ui.set_status("9:07", 82);
    ui.advance(16);
    let home = ui.frame().to_vec();
    ui.appear_from(boot.frame());
    assert!(ui.is_animating());
    assert!(ui.advance(0));
    assert_eq!(
        ui.frame(),
        boot.frame(),
        "it starts on the film's last frame"
    );
    ui.advance(TRANSITION_MS as u32 / 4);
    check(ui.frame(), "boot_07_home_showing_through", &mut failures);
    ui.advance(TRANSITION_MS as u32);
    ui.advance(16);
    assert!(!ui.is_animating());
    assert_eq!(ui.frame(), home, "and ends on home, untouched");

    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
