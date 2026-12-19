//! Now Playing's controls by touch: three blocks side by side, each of which
//! answers over all of itself and on down to the edge of the screen, with no
//! dead strip between them.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use dacos_ui::{HEIGHT, TRANSITION_MS, Touch, Ui, WIDTH};
use dacos_ui_model::{App, Button, FakePlayer, Page, Press, catalog};

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    ui.advance(16);
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    ui.advance(16);
}

fn at(ui: &Ui) -> usize {
    ui.app().player_state().queue_index
}

#[test]
fn the_three_blocks_answer_wherever_they_are_touched() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.advance(16);
    // Home lists four mixes, then Artists, Albums and Songs: a song.
    for _ in 0..6 {
        ui.button(Button::Next, Press::Short);
        ui.advance(16);
    }
    for _ in 0..2 {
        ui.button(Button::Play, Press::Short);
        settle(&mut ui);
    }
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    assert_eq!(at(&ui), 0);

    // The next block: its middle, near its corners, and the screen's corner.
    let (right, bottom) = (WIDTH as f32 - 1.0, HEIGHT as f32 - 1.0);
    let next = [
        (201.0, 282.0),
        (172.0, 256.0),
        (227.0, 307.0),
        (right, bottom),
    ];
    for (n, (x, y)) in next.into_iter().enumerate() {
        tap(&mut ui, x, y);
        assert_eq!(at(&ui), n + 1, "next at {x},{y}");
    }
    // The one before, the same way, down to the screen's other corner.
    for (n, (x, y)) in [(39.0, 282.0), (68.0, 256.0), (12.0, 307.0), (0.0, bottom)]
        .into_iter()
        .enumerate()
    {
        tap(&mut ui, x, y);
        assert_eq!(at(&ui), 3 - n, "previous at {x},{y}");
    }
    // Play and pause: the whole wide block, and half way to its neighbours.
    for (n, x) in [120.0, 76.0, 164.0, 72.0, 168.0].into_iter().enumerate() {
        tap(&mut ui, x, 282.0);
        assert_eq!(ui.app().player_state().playing, n % 2 == 1, "at {x}");
        assert_eq!(at(&ui), 0, "and it skips nothing");
    }

    // Pressed, the solid block gives: its edge shows the ground behind it.
    let edge = 282 * WIDTH + 75;
    let before = ui.frame()[edge];
    ui.touch(Touch::Down, 120.0, 282.0);
    ui.advance(16);
    assert_ne!(ui.frame()[edge], before);
    ui.touch(Touch::Up, 120.0, 282.0);
    ui.advance(16);
    assert_eq!(ui.frame()[edge], before);
    // Just above the blocks is nothing to press.
    let playing = ui.app().player_state().playing;
    tap(&mut ui, 120.0, 243.0);
    assert_eq!(ui.app().player_state().playing, playing);
}
