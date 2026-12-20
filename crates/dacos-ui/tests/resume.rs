//! DACOS turned on with a song paused where it was when it was turned off.
//!
//! The picture is in `tests/golden/`. To accept a change:
//! `DACOS_BLESS=1 cargo test -p dacos-ui --test resume`

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use dacos_ui::{HEIGHT, Ui, WIDTH, rgb565_to_rgb888};
use dacos_ui_model::{App, FakePlayer, PlayedFrom, Player, catalog};

#[test]
fn the_song_is_there_from_the_first_picture() {
    let songs = catalog::demo();
    let mix = &songs.mixes()[0];
    let queue = songs.queue_of(&mix.tracks);
    let mut player = FakePlayer::new();
    player.play_queue(queue, 1, PlayedFrom::Mix(mix.slot));
    player.tick(83_000);
    player.toggle();
    let was = player.state();
    let app = App::new(songs, Box::new(player));
    let mut ui = Ui::new(app).unwrap();
    ui.set_status("9:07", 82);
    for _ in 0..40 {
        ui.advance(16);
    }
    assert_eq!(ui.app().now_playing().unwrap().state, was);

    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/resume_home.png");
    let frame = ui.frame().iter();
    let actual: Vec<u8> = frame.flat_map(|&p| rgb565_to_rgb888(p)).collect();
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
    assert!(expected == actual, "resume_home is not as it was");
}
