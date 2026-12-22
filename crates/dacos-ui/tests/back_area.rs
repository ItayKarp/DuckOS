//! Now Playing's way out is easy to hit: the touch area of its back mark is
//! much larger than the mark, and the picture is no different for it.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use dacos_ui::{TRANSITION_MS, Touch, Ui, WIDTH};
use dacos_ui_model::{App, Button, FakePlayer, Page, Press, catalog};

fn settle(ui: &mut Ui) {
    ui.advance(TRANSITION_MS as u32 + 50);
    for _ in 0..300 {
        ui.advance(16);
        if !ui.is_animating() {
            return;
        }
    }
    panic!("still moving after five seconds");
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

fn on_now_playing(ui: &Ui) -> bool {
    *ui.app().page() == Page::NowPlaying
}

#[test]
fn the_back_mark_on_now_playing_is_easy_to_hit() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.advance(16);

    // Play the first song of the first mix, with the buttons.
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert!(on_now_playing(&ui));
    let list_depth = ui.app().depth() - 1;
    let at_rest = ui.frame().to_vec();

    // Everywhere in the left half of the top, from the screen's very corner
    // (over the status bar) to well below the header, goes back.
    for (x, y) in [
        (20.0, 35.0),  // the mark itself
        (2.0, 2.0),    // the corner, on the status bar
        (110.0, 10.0), // far along the status bar
        (100.0, 40.0), // beside the mark, on the header
        (30.0, 66.0),  // below the header
        (115.0, 66.0), // on the corner of the art
    ] {
        tap(&mut ui, x, y);
        assert!(!on_now_playing(&ui), "a tap at {x},{y} goes back");
        assert_eq!(ui.app().depth(), list_depth);
        // Back in, by the mini player.
        tap(&mut ui, 100.0, 300.0);
        assert!(on_now_playing(&ui), "the mini player opens it again");
    }

    // The right half is the queue's, just as large.
    for (x, y) in [(200.0, 10.0), (130.0, 35.0), (219.0, 37.0), (125.0, 66.0)] {
        tap(&mut ui, x, y);
        let queue = ui.app().page().list().is_some_and(|l| l.is_queue());
        assert!(queue, "a tap at {x},{y} opens the queue");
        tap(&mut ui, 100.0, 300.0);
        assert!(on_now_playing(&ui));
    }

    // Outside them, nothing: the art, the title.
    for (x, y) in [(60.0, 80.0), (180.0, 80.0), (120.0, 150.0), (60.0, 215.0)] {
        tap(&mut ui, x, y);
        assert!(on_now_playing(&ui), "a tap at {x},{y} does nothing");
    }
    // And the pause key under the art still pauses.
    assert!(ui.app().player_state().playing);
    tap(&mut ui, 120.0, 293.0);
    assert!(on_now_playing(&ui));
    assert!(!ui.app().player_state().playing, "pause still works");
    tap(&mut ui, 120.0, 293.0);

    // What is drawn has not grown. At rest the screen is as it was (the
    // golden images say the same), and a finger held far from the mark
    // lights only the small square around the mark.
    ui.touch(Touch::Down, 105.0, 62.0);
    ui.advance(16);
    ui.advance(16);
    let pressed = ui.frame().to_vec();
    let changed: Vec<(usize, usize)> = pressed
        .iter()
        .zip(&at_rest)
        .enumerate()
        .filter(|(i, (a, b))| a != b && i / WIDTH < 200)
        .map(|(i, _)| (i % WIDTH, i / WIDTH))
        .collect();
    assert!(!changed.is_empty(), "the press shows");
    assert!(
        changed
            .iter()
            .all(|&(x, y)| x < 44 && (20..50).contains(&y)),
        "only the 44 by 30 square at the mark lights up"
    );
    // Sliding off it and letting go is not a tap. (Slantwise, so that it is
    // not a swipe either: straight down would close the screen.)
    ui.touch(Touch::Move, 60.0, 90.0);
    ui.advance(16);
    ui.touch(Touch::Up, 60.0, 90.0);
    settle(&mut ui);
    assert!(on_now_playing(&ui));
}
