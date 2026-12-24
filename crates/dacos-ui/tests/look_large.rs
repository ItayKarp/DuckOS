//! With large text, every setting's name and all that is said of it still
//! fit. It is large from the start here, as when it was chosen before.
//!
//! One test: the toolkit allows one interface a process.

use dacos_ui::{HEIGHT, Touch, Ui, WIDTH};
use dacos_ui_model::charging::Charger;
use dacos_ui_model::{
    App, Button, ChargeLimit, Explained, FakeBluetooth, FakeClock, FakePlayer, FakeUpdates,
    FakeWifi, Press, TextSize, catalog,
};

fn settle(ui: &mut Ui) {
    for _ in 0..40 {
        ui.advance(16);
    }
}

fn step(ui: &mut Ui, button: Button) {
    ui.walk(button, Press::Short);
    ui.advance(16);
}

fn back(ui: &mut Ui) {
    ui.walk(Button::Play, Press::Long);
    settle(ui);
}

/// The first row the panel covers (as in `explained.rs`).
fn panel_top(ui: &Ui) -> usize {
    const CORNER: usize = 18;
    let at = |y: usize| ui.frame()[y * WIDTH + CORNER];
    let panel = at(HEIGHT - 1);
    (24..HEIGHT)
        .find(|&y| (y..y + 4).all(|y| y >= HEIGHT || at(y) == panel))
        .unwrap()
}

/// Goes over a page of settings and those it opens.
fn look(ui: &mut Ui, deep: usize, cut: &mut Vec<String>, said: &mut Vec<(Explained, usize)>) {
    let rows = ui.app().page().list().unwrap().rows.clone();
    let page = ui.app().page().list().unwrap().title.clone();
    for (n, row) in rows.iter().enumerate() {
        while ui.app().page().list().unwrap().focus < n {
            let before = ui.app().page().list().unwrap().focus;
            step(ui, Button::Next);
            if ui.app().page().list().unwrap().focus <= before {
                return;
            }
        }
        if ui.app().page().list().unwrap().focus != n {
            continue;
        }
        cut.extend(
            ui.titles_cut()
                .iter()
                .map(|title| format!("{page}: {title}")),
        );
        if let Some(what) = row.explained
            && !said.iter().any(|(known, _)| *known == what)
        {
            // Wherever its row has come to.
            for y in (65..310).step_by(20) {
                ui.touch(Touch::Down, 60.0, y as f32);
                for _ in 0..32 {
                    ui.advance(16);
                }
                let found = ui.app().explained();
                if found.is_some() {
                    ui.touch(Touch::Up, 60.0, y as f32);
                    settle(ui);
                    if found == Some(what) {
                        said.push((what, panel_top(ui)));
                    }
                    back(ui);
                } else {
                    // Let go of elsewhere, it presses nothing.
                    ui.touch(Touch::Move, 60.0, 30.0);
                    ui.touch(Touch::Up, 60.0, 30.0);
                    settle(ui);
                }
                if said.iter().any(|(known, _)| *known == what) {
                    break;
                }
            }
            while ui.app().page().list().unwrap().focus < n {
                step(ui, Button::Next);
            }
        }
        if row.chevron && deep > 0 && row.switch.is_none() {
            let depth = ui.app().depth();
            ui.walk(Button::Play, Press::Short);
            settle(ui);
            if ui.app().depth() > depth {
                if ui.app().page().list().is_some() {
                    look(ui, deep - 1, cut, said);
                }
                while ui.app().depth() > depth {
                    back(ui);
                }
            }
        }
    }
}

struct NoCharger;

impl Charger for NoCharger {
    fn allow(&mut self, _: bool) {}
}

/// A card that can be looked through.
struct Card;

impl dacos_ui_model::Arrivals for Card {
    fn take(&mut self) -> Option<dacos_ui_model::Arrival> {
        None
    }
    fn can_look(&self) -> bool {
        true
    }
}

#[test]
fn every_setting_fits_with_large_text() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::bit_perfect()))
        .with_text_size(TextSize::Large, Box::new(|_| ()))
        .with_battery_percentage(true, Box::new(|_| ()))
        .with_hours(Default::default(), Box::new(|_| ()))
        .with_accent(Default::default(), Box::new(|_| ()))
        .with_charge_limit(
            ChargeLimit::Smart,
            Default::default(),
            Box::new(NoCharger),
            Box::new(|_| ()),
        )
        .with_clock(Box::new(FakeClock::new(1_800_000_420, 0)))
        .with_version("0.3.0")
        .with_space(Box::new(|| {
            Some(dacos_ui_model::Space {
                free: 74_200_000_000,
                all: 255_800_000_000,
            })
        }))
        .with_screen_off_after(Some(30), Box::new(|_| ()))
        .with_song_staying(true, Box::new(|_| ()))
        .with_sleep_timer()
        .with_reset()
        .with_arrivals(Box::new(Card))
        .with_dark_buttons(Default::default(), Box::new(|_| ()))
        .with_double_press(dacos_ui_model::DoublePress::Like, Box::new(|_| ()))
        .with_power_off_after(Some(1_800), Box::new(|_| ()))
        .with_adventurousness(Default::default(), Box::new(|_| ()))
        .with_volume_limit(100, Box::new(|_| ()))
        .with_start_volume(None, Box::new(|_| ()))
        .with_balance(Default::default(), Box::new(|_| ()))
        .with_dac_filter(Default::default(), Box::new(|_| ()))
        .with_equalizer(Default::default(), Box::new(|_| ()))
        .with_mono(false, Box::new(|_| ()))
        .with_crossfade(0, Box::new(|_| ()))
        .with_next_album(false, Box::new(|_| ()))
        .with_nos(false, Box::new(|_| ()))
        .with_wifi(Box::new(FakeWifi::new()))
        .with_updates(Box::new(FakeUpdates::new()))
        .with_bluetooth(Box::new(FakeBluetooth::new()));
    let mut ui = Ui::new(app).unwrap();
    settle(&mut ui);
    let rows = &ui.app().page().list().unwrap().rows;
    let settings = rows.iter().position(|r| r.title == "Settings").unwrap();
    while ui.app().page().list().unwrap().focus != settings {
        step(&mut ui, Button::Next);
    }
    ui.walk(Button::Play, Press::Short);
    settle(&mut ui);

    let (mut cut, mut said) = (Vec::new(), Vec::new());
    look(&mut ui, 2, &mut cut, &mut said);
    cut.sort();
    cut.dedup();
    println!("{said:?}");
    assert!(cut.is_empty(), "{cut:#?}");
    for what in Explained::ALL {
        let found = said.iter().find(|(known, _)| *known == what);
        let top = found.unwrap_or_else(|| panic!("{what:?} was not opened")).1;
        // Under the status bar and the page's title.
        assert!(top >= 56, "{what:?} begins at {top}");
    }
}
