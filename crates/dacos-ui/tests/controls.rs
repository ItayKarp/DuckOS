//! The pull-down panel: a swipe down from the top edge of any screen brings
//! it down, and Bluetooth is turned on and a device connected to by touch
//! and with the buttons.
//!
//! One test function, because Slint's platform can be installed once per
//! process.

use dacos_ui::{PULL_BAND, TRANSITION_MS, Touch, Ui};
use dacos_ui_model::bluetooth::{FAKE_CONNECT_MS, FAKE_POWER_ON_MS, Link, Power};
use dacos_ui_model::{App, Button, FakeBluetooth, FakePlayer, Page, Press, catalog};

/// Lets a transition, or a list that was flicked, come to rest.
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

fn press(ui: &mut Ui, button: Button) {
    ui.button(button, Press::Short);
    ui.advance(16);
}

fn tap(ui: &mut Ui, x: f32, y: f32) {
    ui.touch(Touch::Down, x, y);
    ui.advance(16);
    ui.touch(Touch::Up, x, y);
    settle(ui);
}

/// A finger down at `from`, across to `to` in eight steps a frame apart, and
/// up again.
fn swipe(ui: &mut Ui, from: (f32, f32), to: (f32, f32)) {
    ui.touch(Touch::Down, from.0, from.1);
    ui.advance(16);
    for step in 1..=8 {
        let t = step as f32 / 8.0;
        ui.touch(
            Touch::Move,
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t,
        );
        ui.advance(16);
    }
    ui.touch(Touch::Up, to.0, to.1);
    settle(ui);
}

fn panel_down(ui: &Ui) -> bool {
    matches!(ui.app().page(), Page::Controls(_))
}

// Where things are on the panel, in screen pixels.
const SWITCH: (f32, f32) = (120.0, 56.0);
const FIRST_DEVICE: (f32, f32) = (120.0, 139.0);
const HANDLE: (f32, f32) = (120.0, 310.0);

#[test]
fn the_panel_is_pulled_down_and_bluetooth_is_used() {
    let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
        .with_bluetooth(Box::new(FakeBluetooth::new()));
    let mut ui = Ui::new(app).unwrap();
    ui.advance(16);

    // A swipe down that begins on the list is the list's own business.
    swipe(&mut ui, (120.0, 120.0), (122.0, 230.0));
    assert!(!panel_down(&ui));
    assert_eq!(ui.app().depth(), 1);
    // So is one that begins just under the band at the top.
    swipe(&mut ui, (120.0, PULL_BAND + 2.0), (122.0, 160.0));
    assert!(!panel_down(&ui));

    // From the top edge it pulls the panel down, under the finger, once it
    // has gone far enough.
    ui.touch(Touch::Down, 120.0, 6.0);
    ui.advance(16);
    ui.touch(Touch::Move, 120.0, 30.0);
    ui.advance(16);
    assert!(!panel_down(&ui), "24 pixels is not yet a swipe");
    ui.touch(Touch::Move, 122.0, 52.0);
    assert!(panel_down(&ui), "46 pixels is");
    ui.advance(16);
    assert!(ui.is_animating(), "the panel comes down");
    ui.touch(Touch::Move, 124.0, 200.0);
    ui.touch(Touch::Up, 124.0, 200.0);
    settle(&mut ui);
    assert!(panel_down(&ui));
    assert_eq!(ui.app().depth(), 2);
    // Pulling again does nothing more.
    swipe(&mut ui, (120.0, 6.0), (120.0, 120.0));
    assert_eq!(ui.app().depth(), 2);

    // A tap on the switch turns Bluetooth on.
    assert_eq!(ui.app().bluetooth().power, Power::Off);
    tap(&mut ui, SWITCH.0, SWITCH.1);
    assert_ne!(ui.app().bluetooth().power, Power::Off);
    ui.advance(FAKE_POWER_ON_MS);
    assert_eq!(ui.app().bluetooth().power, Power::On);
    assert_eq!(ui.app().bluetooth().devices.len(), 2);

    // Swipe up puts the panel away, anywhere on it, while the list is
    // short enough not to need scrolling. Then down again.
    swipe(&mut ui, (120.0, 180.0), (118.0, 80.0));
    assert!(!panel_down(&ui), "up puts it away");
    assert_eq!(ui.app().bluetooth().power, Power::On, "and changes nothing");
    swipe(&mut ui, (120.0, 4.0), (120.0, 90.0));
    assert!(panel_down(&ui));

    // A tap on a device connects to it; another lets it go.
    tap(&mut ui, FIRST_DEVICE.0, FIRST_DEVICE.1);
    ui.advance(FAKE_CONNECT_MS);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Connected);
    tap(&mut ui, FIRST_DEVICE.0, FIRST_DEVICE.1);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Paired);

    // A sideways swipe across a device is not a tap on it, and does not
    // put the panel away.
    swipe(
        &mut ui,
        (30.0, FIRST_DEVICE.1),
        (170.0, FIRST_DEVICE.1 + 3.0),
    );
    assert!(panel_down(&ui));
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Paired);

    // The buttons. The first press after a touch only shows the focus,
    // which is on the device that was tapped; Play chooses it.
    press(&mut ui, Button::Next);
    assert_eq!(ui.app().controls_focus(), Some(1));
    press(&mut ui, Button::Play);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Connecting);
    ui.advance(FAKE_CONNECT_MS);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Connected);
    press(&mut ui, Button::Previous);
    assert_eq!(ui.app().controls_focus(), Some(0));

    // By now the search has found everything: five devices, more than fit.
    // A swipe up on the list scrolls it; the handle under it is the way
    // out. Bluetooth stays as it was.
    ui.advance(6_000);
    assert_eq!(ui.app().bluetooth().devices.len(), 5);
    swipe(&mut ui, (120.0, 240.0), (118.0, 150.0));
    assert!(panel_down(&ui), "that scrolled the list");
    swipe(&mut ui, (HANDLE.0, HANDLE.1), (118.0, 220.0));
    assert!(!panel_down(&ui), "up from the handle");
    assert_eq!(ui.app().depth(), 1);
    assert_eq!(ui.app().bluetooth().devices[0].link, Link::Connected);

    // A tap on the handle does it too.
    swipe(&mut ui, (120.0, 4.0), (120.0, 90.0));
    assert!(panel_down(&ui));
    tap(&mut ui, HANDLE.0, HANDLE.1);
    assert!(!panel_down(&ui));

    // The switch turns it all off again.
    swipe(&mut ui, (120.0, 4.0), (120.0, 90.0));
    tap(&mut ui, SWITCH.0, SWITCH.1);
    assert_eq!(ui.app().bluetooth().power, Power::Off);
    assert!(ui.app().bluetooth().devices.is_empty());
    // A long press of Play is Back: it puts the panel away.
    ui.button(Button::Play, Press::Long);
    settle(&mut ui);
    assert!(!panel_down(&ui));

    // Over Now Playing, a swipe down from the top edge is the panel, not
    // the way out of Now Playing; and putting the panel away returns there.
    // (Home lists five mixes, then Artists, Albums and Songs.)
    for _ in 0..6 {
        press(&mut ui, Button::Next);
    }
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    ui.button(Button::Play, Press::Short);
    settle(&mut ui);
    assert_eq!(*ui.app().page(), Page::NowPlaying, "a song from Songs");
    let depth = ui.app().depth();
    swipe(&mut ui, (150.0, 5.0), (152.0, 120.0));
    assert!(panel_down(&ui));
    assert_eq!(ui.app().depth(), depth + 1);
    tap(&mut ui, HANDLE.0, HANDLE.1);
    assert_eq!(*ui.app().page(), Page::NowPlaying);
    // Lower down, the same swipe still leaves Now Playing.
    swipe(&mut ui, (150.0, 90.0), (152.0, 200.0));
    assert!(matches!(ui.app().page(), Page::List(_)));
}
