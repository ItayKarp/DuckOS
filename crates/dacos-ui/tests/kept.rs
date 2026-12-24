//! Screens that are left stay laid out, so that going back to one is quick:
//! laying out text is most of the work of drawing a screen on the player.
//! What is kept must not be seen, touched or drawn while it is hidden.

use dacos_ui::{Touch, Ui};
use dacos_ui_model::{App, Button, Command, FakePlayer, Page, Press, catalog};

fn settle(ui: &mut Ui) {
    for _ in 0..40 {
        ui.advance(16);
    }
}

fn press(ui: &mut Ui, button: Button) {
    ui.walk(button, Press::Short);
    settle(ui);
}

fn title(ui: &Ui) -> &str {
    ui.app().page().list().map_or("", |list| &list.title)
}

#[test]
fn a_screen_gone_back_to_is_as_it_was_left() {
    let mut ui = Ui::new(App::new(catalog::demo(), Box::new(FakePlayer::new()))).unwrap();
    settle(&mut ui);

    // Into a mix and some way down it, with the bar on the row.
    press(&mut ui, Button::Play);
    ui.command(Command::Back);
    settle(&mut ui);
    let home = ui.frame().to_vec();
    press(&mut ui, Button::Play);
    let mix = title(&ui).to_string();
    for _ in 0..9 {
        press(&mut ui, Button::Next);
    }
    ui.command(Command::Back);
    settle(&mut ui);
    assert_eq!(ui.frame(), home, "Home is as it was");
    let written = ui.window_writes();

    // The same mix again: its rows are still there, but for those that the
    // list had been scrolled to.
    press(&mut ui, Button::Play);
    assert_eq!(title(&ui), mix);
    for _ in 0..9 {
        press(&mut ui, Button::Next);
    }
    let deep = ui.frame().to_vec();

    // Now Playing over it and away again: the song that has begun to play is
    // marked, and the list moves up a row for the mini player. No other row
    // is given anew.
    press(&mut ui, Button::Play);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    let before = ui.window_writes();
    ui.command(Command::Back);
    settle(&mut ui);
    assert!(
        ui.window_writes() <= before + 2,
        "{} rows",
        ui.window_writes() - before
    );
    assert_ne!(ui.frame(), deep, "the song is marked and the bar is there");
    // A touch takes the bar off the row; one on the title does no more.
    ui.touch(Touch::Down, 120.0, 40.0);
    ui.touch(Touch::Up, 120.0, 40.0);
    ui.advance(16);
    let playing = ui.frame().to_vec();
    // By the mini player.
    ui.touch(Touch::Down, 100.0, 300.0);
    ui.advance(16);
    ui.touch(Touch::Up, 100.0, 300.0);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    ui.command(Command::Back);
    settle(&mut ui);
    assert!(ui.frame() == playing, "the list is as it was");
    assert!(ui.window_writes() > written, "the count counts");

    // The song plays on. Now Playing would show it, but is hidden, and the
    // list has nothing new to show until the song's name begins to scroll.
    let drawn = (0..100).filter(|_| ui.advance(16)).count();
    assert_eq!(drawn, 0, "nothing is drawn for a hidden screen");

    // A swipe back leaves nothing behind that holds the finger: the next
    // tap is taken where it is.
    ui.touch(Touch::Down, 20.0, 150.0);
    ui.advance(16);
    for step in 1..=8 {
        ui.touch(Touch::Move, 20.0 + 15.0 * step as f32, 151.0);
        ui.advance(16);
    }
    ui.touch(Touch::Up, 140.0, 151.0);
    settle(&mut ui);
    assert_eq!(title(&ui), "Today");
    ui.touch(Touch::Down, 110.0, 110.0);
    ui.advance(16);
    ui.touch(Touch::Up, 110.0, 110.0);
    settle(&mut ui);
    assert_eq!(ui.app().depth(), 2, "the tap opened a page");
}
