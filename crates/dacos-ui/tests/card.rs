//! The message that nothing can be kept on the card.
//!
//! The picture is in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test card`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{BANNER_MS, HEIGHT, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, FakePlayer, catalog};

fn pass(ui: &mut Ui, ms: u64) {
    for _ in 0..ms.div_ceil(16) {
        ui.advance(16);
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
fn a_card_that_cannot_be_written_is_said_over_home() {
    let mut failures = Vec::new();
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new())).with_card(Box::new(|| true));
    let mut ui = Ui::new(app).unwrap();
    ui.set_battery(82);
    let before = ui.frame().to_vec();
    pass(&mut ui, 1_000);
    check(&ui, "card_message", &mut failures);
    assert!(ui.frame() != before);
    // Said once, it goes and stays away.
    pass(&mut ui, BANNER_MS + 1_000);
    let after = ui.frame().to_vec();
    pass(&mut ui, 1_000);
    assert!(ui.frame() == after);
    assert!(failures.is_empty(), "differs: {failures:?}");
}
