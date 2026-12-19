//! The drill-down stack: Home → Artists → an artist → an album → Now Playing.
//!
//! One screen type, a list with a title, does most of the work, as on an
//! iPod. [`App`] owns the stack and the player; it takes [`Command`]s and
//! reports an [`Effect`] so the renderer knows which transition to run.

use crate::bluetooth::{self, Bluetooth, Link, NoBluetooth, Power};
use crate::catalog::{AlbumId, ArtistId, Catalog, Tint, TrackId};
use crate::input::{Command, Context};
use crate::player::{PlayedFrom, Player, PlayerState};

/// One row of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub title: String,
    /// Empty for single-line rows.
    pub subtitle: String,
    /// Opens another list (shows a chevron).
    pub chevron: bool,
    /// Colour of the art thumbnail, if the row has one.
    pub tint: Option<Tint>,
    /// The track this row plays, if any; lets the renderer mark the one playing.
    pub track: Option<TrackId>,
    action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Action {
    None,
    Open(Target),
    /// Play this page's tracks starting from the row's own track.
    PlayHere,
    NowPlaying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Target {
    Artists,
    Albums,
    Songs,
    Settings,
    Artist(ArtistId),
    Album(AlbumId),
    Mix(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListPage {
    pub title: String,
    /// The root page shows its title large, iOS-style.
    pub large_title: bool,
    pub rows: Vec<Row>,
    /// Row the button focus is on.
    pub focus: usize,
    /// The mix this page lists, if it is one.
    pub mix: Option<u8>,
    /// What playing a track from this page is playing from.
    pub from: PlayedFrom,
}

/// The panel that is pulled down from the top of any screen: quick
/// controls, of which Bluetooth is the first. What it shows is live (see
/// [`App::bluetooth`]); the page itself only remembers the button focus.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ControlsPage {
    /// 0 is the Bluetooth switch; 1 onwards are the devices under it.
    pub focus: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    List(ListPage),
    NowPlaying,
    Controls(ControlsPage),
}

/// What a command did, from the renderer's point of view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing visible changed.
    None,
    /// The current screen changed in place (focus moved, playback state, …).
    Changed,
    /// A new screen was pushed: slide in from the right.
    Pushed,
    /// The top screen was popped: slide out to the right.
    Popped,
}

/// What Now Playing shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub tint: Tint,
    /// Why this track is playing, when it came from a mix ("New to you").
    /// Empty otherwise.
    pub reason: String,
    pub state: PlayerState,
}

pub struct App {
    catalog: Catalog,
    player: Box<dyn Player>,
    bluetooth: Box<dyn Bluetooth>,
    stack: Vec<Page>,
    screen_on: bool,
    /// The mix the current queue was started from, if any.
    queue_mix: Option<u8>,
}

impl App {
    pub fn new(catalog: Catalog, player: Box<dyn Player>) -> App {
        let mut app = App {
            catalog,
            player,
            bluetooth: Box::new(NoBluetooth::default()),
            stack: Vec::new(),
            screen_on: true,
            queue_mix: None,
        };
        let home = app.home();
        app.stack.push(Page::List(home));
        app
    }

    /// Gives the app a Bluetooth backend. Without one the panel shows
    /// Bluetooth as unavailable.
    pub fn with_bluetooth(mut self, bluetooth: Box<dyn Bluetooth>) -> App {
        self.bluetooth = bluetooth;
        self
    }

    /// The radio and its devices, as they are now.
    pub fn bluetooth(&self) -> &bluetooth::State {
        self.bluetooth.state()
    }

    /// How many things on the panel can be focused: the Bluetooth switch
    /// and each device listed under it.
    pub fn controls_len(&self) -> usize {
        1 + self.bluetooth.state().devices.len()
    }

    /// The panel's focused item, if the panel is showing. The list under
    /// the switch can shrink on its own, so this is never past its end.
    pub fn controls_focus(&self) -> Option<usize> {
        match self.page() {
            Page::Controls(c) => Some(c.focus.min(self.controls_len() - 1)),
            _ => None,
        }
    }

    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The screen on top of the stack.
    pub fn page(&self) -> &Page {
        self.stack.last().expect("the home page is never popped")
    }

    /// How many screens are on the stack; 1 means Home.
    pub fn depth(&self) -> usize {
        self.stack.len()
    }

    pub fn screen_on(&self) -> bool {
        self.screen_on
    }

    /// Which key mapping applies right now.
    pub fn context(&self) -> Context {
        if !self.screen_on {
            Context::ScreenOff
        } else {
            match self.page() {
                Page::List(_) => Context::List,
                Page::NowPlaying => Context::NowPlaying,
                // The panel is a list to the buttons: up, down, choose, back.
                Page::Controls(_) => Context::List,
            }
        }
    }

    pub fn player_state(&self) -> PlayerState {
        self.player.state()
    }

    pub fn now_playing(&self) -> Option<NowPlaying> {
        let state = self.player.state();
        let track = self.catalog.track(state.track?)?;
        let album = self.catalog.album(track.album)?;
        Some(NowPlaying {
            title: track.title.clone(),
            artist: self.catalog.artist_name(track.artist).to_string(),
            album: album.title.clone(),
            tint: album.tint,
            reason: self
                .queue_mix
                .and_then(|slot| self.catalog.mix(slot))
                .map_or(String::new(), |mix| mix.reason_for(track.id).to_string()),
            state,
        })
    }

    /// Lets playback time pass. Returns true if the playing track changed.
    pub fn tick(&mut self, elapsed_ms: u32) -> bool {
        let before = self.player.state().track;
        self.player.tick(elapsed_ms);
        self.bluetooth.tick(elapsed_ms);
        self.player.state().track != before
    }

    pub fn handle(&mut self, command: Command) -> Effect {
        // Volume, transport and the screen toggle work on every screen.
        match command {
            Command::VolumeUp => return self.changed(|p| p.volume_by(1)),
            Command::VolumeDown => return self.changed(|p| p.volume_by(-1)),
            Command::PlayPause => return self.changed(|p| p.toggle()),
            Command::NextTrack => return self.changed(|p| p.next()),
            Command::PreviousTrack => return self.changed(|p| p.previous()),
            Command::Seek(seconds) => return self.changed(|p| p.seek_by(i32::from(seconds))),
            Command::ToggleScreen => {
                self.screen_on = !self.screen_on;
                return Effect::Changed;
            }
            Command::Back => return self.back(),
            Command::Up | Command::Down | Command::Select => {}
        }
        if !self.screen_on {
            return Effect::None;
        }
        if let Some(focus) = self.controls_focus() {
            let last = self.controls_len() - 1;
            let moved = match command {
                Command::Up if focus > 0 => focus - 1,
                Command::Down if focus < last => focus + 1,
                Command::Select => return self.activate_control(focus),
                _ => return Effect::None,
            };
            if let Some(Page::Controls(c)) = self.stack.last_mut() {
                c.focus = moved;
            }
            return Effect::Changed;
        }
        let Some(Page::List(list)) = self.stack.last_mut() else {
            return Effect::None;
        };
        match command {
            Command::Up if list.focus > 0 => {
                list.focus -= 1;
                Effect::Changed
            }
            Command::Down if list.focus + 1 < list.rows.len() => {
                list.focus += 1;
                Effect::Changed
            }
            Command::Select => {
                let focus = list.focus;
                self.activate(focus)
            }
            _ => Effect::None,
        }
    }

    /// Activates a row, as a tap or Select does.
    pub fn activate(&mut self, row: usize) -> Effect {
        let Some(Page::List(list)) = self.stack.last_mut() else {
            return Effect::None;
        };
        let Some(action) = list.rows.get(row).map(|r| r.action.clone()) else {
            return Effect::None;
        };
        list.focus = row;
        match action {
            Action::None => Effect::Changed,
            Action::Open(target) => {
                let page = self.list_for(target);
                self.stack.push(Page::List(page));
                Effect::Pushed
            }
            Action::NowPlaying => self.open_now_playing(),
            Action::PlayHere => {
                let tracks: Vec<TrackId> = list.rows.iter().filter_map(|r| r.track).collect();
                let Some(wanted) = list.rows[row].track else {
                    return Effect::None;
                };
                // The song that is already loaded is not started again: it is
                // shown, where it has got to, in the queue it is playing from.
                // If it was paused it carries on, since choosing a song is
                // asking to hear it.
                let state = self.player.state();
                if state.track == Some(wanted) {
                    if !state.playing {
                        self.player.toggle();
                    }
                    return self.open_now_playing();
                }
                let start = tracks.iter().position(|&t| t == wanted).unwrap_or(0);
                let queue = self.catalog.queue_of(&tracks);
                self.queue_mix = list.mix;
                let from = list.from;
                self.player.play_queue(queue, start, from);
                self.open_now_playing()
            }
        }
    }

    /// Pulls the panel down over whatever screen is showing.
    pub fn open_controls(&mut self) -> Effect {
        if matches!(self.page(), Page::Controls(_)) {
            return Effect::None;
        }
        self.stack.push(Page::Controls(ControlsPage::default()));
        Effect::Pushed
    }

    /// Activates an item of the panel, as a tap or Select does: item 0
    /// turns Bluetooth on or off, and a device is connected to, or let go
    /// if it is the one connected (or being connected to).
    pub fn activate_control(&mut self, item: usize) -> Effect {
        if !matches!(self.page(), Page::Controls(_)) || item >= self.controls_len() {
            return Effect::None;
        }
        if let Some(Page::Controls(c)) = self.stack.last_mut() {
            c.focus = item;
        }
        let state = self.bluetooth.state();
        if item == 0 {
            match state.power {
                Power::Unavailable => {}
                Power::Off => self.bluetooth.set_power(true),
                Power::TurningOn | Power::On => self.bluetooth.set_power(false),
            }
        } else {
            let device = &state.devices[item - 1];
            let id = device.id.clone();
            match device.link {
                Link::Connected | Link::Connecting => self.bluetooth.disconnect(&id),
                Link::New | Link::Paired | Link::Failed => self.bluetooth.connect(&id),
            }
        }
        Effect::Changed
    }

    /// Shows Now Playing, if anything is loaded.
    pub fn open_now_playing(&mut self) -> Effect {
        if self.player.state().track.is_none() || matches!(self.page(), Page::NowPlaying) {
            return Effect::None;
        }
        self.stack.push(Page::NowPlaying);
        Effect::Pushed
    }

    pub fn back(&mut self) -> Effect {
        if self.stack.len() <= 1 {
            return Effect::None;
        }
        self.stack.pop();
        if self.stack.len() == 1 {
            // Home shows a "Now Playing" row once something is loaded.
            let focus_title = match &self.stack[0] {
                Page::List(l) => l.rows.get(l.focus).map(|r| r.title.clone()),
                Page::NowPlaying | Page::Controls(_) => None,
            };
            let mut home = self.home();
            if let Some(title) = focus_title {
                home.focus = home.rows.iter().position(|r| r.title == title).unwrap_or(0);
            }
            self.stack[0] = Page::List(home);
        }
        Effect::Popped
    }

    fn changed(&mut self, f: impl FnOnce(&mut dyn Player)) -> Effect {
        f(self.player.as_mut());
        Effect::Changed
    }

    fn home(&self) -> ListPage {
        let mut rows = Vec::new();
        if self.player.state().track.is_some() {
            rows.push(row("Now Playing", "", true, None, None, Action::NowPlaying));
        }
        for mix in self.catalog.mixes() {
            rows.push(row(
                &mix.title,
                &mix.subtitle,
                true,
                Some(mix.tint),
                None,
                Action::Open(Target::Mix(mix.slot)),
            ));
        }
        for (title, target) in [
            ("Artists", Target::Artists),
            ("Albums", Target::Albums),
            ("Songs", Target::Songs),
            ("Settings", Target::Settings),
        ] {
            rows.push(row(title, "", true, None, None, Action::Open(target)));
        }
        ListPage {
            title: "Today".to_string(),
            large_title: true,
            rows,
            focus: 0,
            mix: None,
            from: PlayedFrom::Library,
        }
    }

    fn list_for(&self, target: Target) -> ListPage {
        let c = &self.catalog;
        let track_row = |id: TrackId, with_artist: bool| {
            let t = c.track(id).expect("row tracks come from the catalogue");
            // Inside an album every row would show the same art, so it shows none.
            let tint = if with_artist {
                c.album(t.album).map(|a| a.tint)
            } else {
                None
            };
            let subtitle = if with_artist {
                c.artist_name(t.artist)
            } else {
                ""
            };
            row(
                &t.title,
                subtitle,
                false,
                tint,
                Some(t.id),
                Action::PlayHere,
            )
        };
        let (title, rows): (String, Vec<Row>) = match target {
            Target::Artists => (
                "Artists".into(),
                c.artists()
                    .iter()
                    .map(|a| {
                        row(
                            &a.name,
                            "",
                            true,
                            None,
                            None,
                            Action::Open(Target::Artist(a.id)),
                        )
                    })
                    .collect(),
            ),
            Target::Albums => (
                "Albums".into(),
                c.albums()
                    .iter()
                    .map(|a| {
                        let action = Action::Open(Target::Album(a.id));
                        row(
                            &a.title,
                            c.artist_name(a.artist),
                            true,
                            Some(a.tint),
                            None,
                            action,
                        )
                    })
                    .collect(),
            ),
            Target::Songs => (
                "Songs".into(),
                c.tracks().iter().map(|t| track_row(t.id, true)).collect(),
            ),
            Target::Settings => (
                "Settings".into(),
                ["Output", "Adventurousness", "Buttons", "Display", "About"]
                    .iter()
                    .map(|&title| row(title, "", false, None, None, Action::None))
                    .collect(),
            ),
            Target::Artist(id) => (
                c.artist_name(id).to_string(),
                c.albums_by(id)
                    .map(|a| {
                        let action = Action::Open(Target::Album(a.id));
                        row(
                            &a.title,
                            &a.year.to_string(),
                            true,
                            Some(a.tint),
                            None,
                            action,
                        )
                    })
                    .collect(),
            ),
            Target::Album(id) => (
                c.album(id).map_or(String::new(), |a| a.title.clone()),
                c.tracks_on(id).map(|t| track_row(t.id, false)).collect(),
            ),
            Target::Mix(slot) => {
                let mix = c.mix(slot);
                (
                    mix.map_or(String::new(), |m| m.title.clone()),
                    mix.map_or(Vec::new(), |m| {
                        m.tracks.iter().map(|&t| track_row(t, true)).collect()
                    }),
                )
            }
        };
        ListPage {
            title,
            large_title: false,
            rows,
            focus: 0,
            mix: match target {
                Target::Mix(slot) => Some(slot),
                _ => None,
            },
            from: match target {
                Target::Mix(slot) => PlayedFrom::Mix(slot),
                Target::Album(_) => PlayedFrom::Album,
                _ => PlayedFrom::Library,
            },
        }
    }
}

fn row(
    title: &str,
    subtitle: &str,
    chevron: bool,
    tint: Option<Tint>,
    track: Option<TrackId>,
    action: Action,
) -> Row {
    Row {
        title: title.to_string(),
        subtitle: subtitle.to_string(),
        chevron,
        tint,
        track,
        action,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::demo;
    use crate::player::FakePlayer;

    fn app() -> App {
        App::new(demo(), Box::new(FakePlayer::new()))
    }

    fn list(app: &App) -> &ListPage {
        match app.page() {
            Page::List(l) => l,
            Page::NowPlaying | Page::Controls(_) => panic!("expected a list"),
        }
    }

    fn focus_on(app: &mut App, title: &str) {
        let index = list(app)
            .rows
            .iter()
            .position(|r| r.title == title)
            .expect(title);
        while list(app).focus < index {
            assert_eq!(app.handle(Command::Down), Effect::Changed);
        }
        while list(app).focus > index {
            assert_eq!(app.handle(Command::Up), Effect::Changed);
        }
    }

    #[test]
    fn home_lists_mixes_then_the_library() {
        let app = app();
        let home = list(&app);
        assert!(home.large_title);
        let titles: Vec<&str> = home.rows.iter().map(|r| r.title.as_str()).collect();
        assert_eq!(
            &titles[..4],
            [
                "Hard Bop · Modal",
                "Dream Pop · Shoegaze",
                "Trip Hop · Downtempo",
                "Ambient · Drone"
            ]
        );
        assert_eq!(&titles[4..], ["Artists", "Albums", "Songs", "Settings"]);
        assert_eq!(app.context(), Context::List);
    }

    #[test]
    fn focus_stops_at_both_ends() {
        let mut app = app();
        assert_eq!(app.handle(Command::Up), Effect::None);
        let last = list(&app).rows.len() - 1;
        for _ in 0..last {
            assert_eq!(app.handle(Command::Down), Effect::Changed);
        }
        assert_eq!(app.handle(Command::Down), Effect::None);
        assert_eq!(list(&app).focus, last);
    }

    #[test]
    fn drill_down_to_a_track_with_buttons_only_and_come_back() {
        let mut app = app();
        focus_on(&mut app, "Artists");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Artists");

        focus_on(&mut app, "Marrow Lake");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).title, "Marrow Lake");

        assert_eq!(app.handle(Command::Select), Effect::Pushed, "first album");
        app.handle(Command::Down);
        app.handle(Command::Down);
        let wanted = list(&app).rows[2].track.unwrap();
        assert_eq!(
            app.handle(Command::Select),
            Effect::Pushed,
            "plays and shows Now Playing"
        );

        assert_eq!(*app.page(), Page::NowPlaying);
        assert_eq!(app.context(), Context::NowPlaying);
        let np = app.now_playing().unwrap();
        assert_eq!(np.state.track, Some(wanted));
        assert_eq!(np.artist, "Marrow Lake");
        assert!(np.state.playing);
        assert_eq!(
            np.state.queue_index, 2,
            "the queue is the whole album, started at the third track"
        );

        // Back up the stack: each level remembers its focus.
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(list(&app).focus, 2);
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(list(&app).rows[list(&app).focus].title, "Marrow Lake");
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(app.depth(), 1);
        assert_eq!(
            app.handle(Command::Back),
            Effect::None,
            "Home is never popped"
        );
    }

    #[test]
    fn home_gains_a_now_playing_row_and_keeps_its_focus() {
        let mut app = app();
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.handle(Command::Select); // play the first song
        app.handle(Command::Back);
        app.handle(Command::Back);
        let home = list(&app);
        assert_eq!(home.rows[0].title, "Now Playing");
        assert_eq!(
            home.rows[home.focus].title, "Songs",
            "focus followed its row"
        );

        focus_on(&mut app, "Now Playing");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(*app.page(), Page::NowPlaying);
    }

    #[test]
    fn choosing_the_song_that_is_playing_shows_it_without_starting_it_again() {
        let mut app = app();
        app.handle(Command::Select); // the first mix
        app.handle(Command::Down);
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed); // its third song
        let playing = app.player_state();
        assert_eq!(playing.queue_index, 2);
        app.tick(42_000);
        app.handle(Command::Back);

        // The same row again: Now Playing opens, 42 seconds in, same queue.
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(*app.page(), Page::NowPlaying);
        let now = app.player_state();
        assert_eq!(now.track, playing.track);
        assert_eq!(now.position_ms, 42_000, "not started again");
        assert_eq!(now.queue_index, 2);
        assert_eq!(now.queue_len, playing.queue_len);
        assert!(now.playing);

        // Paused, and chosen again: it carries on from where it was.
        app.handle(Command::PlayPause);
        app.handle(Command::Back);
        assert!(!app.player_state().playing);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let now = app.player_state();
        assert!(now.playing, "choosing a song is asking to hear it");
        assert_eq!(now.position_ms, 42_000);

        // Found in another list, it is still the song that is playing: the
        // queue stays the mix it was started from.
        while app.depth() > 1 {
            app.handle(Command::Back);
        }
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        let row = list(&app)
            .rows
            .iter()
            .position(|r| r.track == playing.track)
            .unwrap();
        assert_eq!(app.activate(row), Effect::Pushed);
        let now = app.player_state();
        assert_eq!(now.position_ms, 42_000);
        assert_eq!(now.queue_len, playing.queue_len);

        // Any other song starts from its beginning, as before.
        app.handle(Command::Back);
        let other = (0..list(&app).rows.len())
            .find(|&r| list(&app).rows[r].track != playing.track)
            .unwrap();
        assert_eq!(app.activate(other), Effect::Pushed);
        let now = app.player_state();
        assert_ne!(now.track, playing.track);
        assert_eq!(now.position_ms, 0);
        assert!(now.playing);
    }

    #[test]
    fn a_mix_opens_as_a_track_list_with_artists() {
        let mut app = app();
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let mix = list(&app);
        assert_eq!(mix.title, "Hard Bop · Modal");
        assert!(mix.rows.len() >= 20);
        assert!(
            mix.rows
                .iter()
                .all(|r| r.track.is_some() && !r.subtitle.is_empty())
        );
    }

    #[test]
    fn transport_and_volume_work_from_any_screen() {
        let mut app = app();
        app.handle(Command::Select);
        app.handle(Command::Select);
        app.handle(Command::Back); // back on the mix list, still playing
        let first = app.player_state().track;
        assert_eq!(app.handle(Command::NextTrack), Effect::Changed);
        assert_ne!(app.player_state().track, first);
        assert_eq!(app.handle(Command::PlayPause), Effect::Changed);
        assert!(!app.player_state().playing);
        let volume = app.player_state().volume;
        app.handle(Command::VolumeUp);
        assert!(app.player_state().volume > volume);
    }

    #[test]
    fn with_the_screen_off_only_transport_and_volume_respond() {
        let mut app = app();
        app.handle(Command::Select);
        app.handle(Command::Select);
        assert_eq!(app.handle(Command::ToggleScreen), Effect::Changed);
        assert_eq!(app.context(), Context::ScreenOff);
        assert_eq!(app.handle(Command::Down), Effect::None);
        assert_eq!(app.handle(Command::PlayPause), Effect::Changed);
        assert!(!app.player_state().playing);
        app.handle(Command::ToggleScreen);
        assert!(app.screen_on());
    }

    #[test]
    fn tapping_a_row_moves_the_focus_there() {
        let mut app = app();
        let albums = list(&app)
            .rows
            .iter()
            .position(|r| r.title == "Albums")
            .unwrap();
        assert_eq!(app.activate(albums), Effect::Pushed);
        assert_eq!(list(&app).title, "Albums");
        assert_eq!(app.activate(9_999), Effect::None);
        app.handle(Command::Back);
        assert_eq!(list(&app).focus, albums);
    }

    #[test]
    fn tick_reports_track_changes() {
        let mut app = app();
        app.handle(Command::Select);
        app.handle(Command::Select);
        assert!(!app.tick(1_000));
        assert!(
            app.tick(10 * 60 * 1000),
            "ten minutes is past the end of any demo track"
        );
    }

    #[test]
    fn now_playing_explains_a_track_only_when_it_was_started_from_a_mix() {
        let d = demo();
        let mut mixes = d.mixes().to_vec();
        mixes[0].reasons = (0..mixes[0].tracks.len())
            .map(|i| format!("reason {i}"))
            .collect();
        let shared = mixes[0].tracks[1];
        let catalog = crate::Catalog::new(
            d.artists().to_vec(),
            d.albums().to_vec(),
            d.tracks().to_vec(),
            mixes,
        );
        let mut app = App::new(catalog, Box::new(FakePlayer::new()));

        // Open the first mix and play its second track.
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).mix, Some(0));
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let np = app.now_playing().unwrap();
        assert_eq!(np.state.track, Some(shared));
        assert_eq!(np.reason, "reason 1");

        // The reason follows the queue.
        app.handle(Command::NextTrack);
        assert_eq!(app.now_playing().unwrap().reason, "reason 2");

        // The same track played from Songs carries no reason.
        app.handle(Command::Back);
        app.handle(Command::Back);
        focus_on(&mut app, "Songs");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(list(&app).mix, None);
        let row = list(&app)
            .rows
            .iter()
            .position(|r| r.track == Some(shared))
            .unwrap();
        assert_eq!(app.activate(row), Effect::Pushed);
        let np = app.now_playing().unwrap();
        assert_eq!(np.state.track, Some(shared));
        assert_eq!(np.reason, "");
    }

    /// A player that notes where each queue was started from.
    struct Noting(
        FakePlayer,
        std::rc::Rc<std::cell::RefCell<Vec<(usize, PlayedFrom)>>>,
    );

    impl Player for Noting {
        fn state(&self) -> crate::PlayerState {
            self.0.state()
        }
        fn play_queue(&mut self, tracks: Vec<(TrackId, u32)>, start: usize, from: PlayedFrom) {
            self.1.borrow_mut().push((start, from));
            self.0.play_queue(tracks, start, from);
        }
        fn toggle(&mut self) {
            self.0.toggle();
        }
        fn next(&mut self) {
            self.0.next();
        }
        fn previous(&mut self) {
            self.0.previous();
        }
        fn seek_by(&mut self, seconds: i32) {
            self.0.seek_by(seconds);
        }
        fn volume_by(&mut self, steps: i8) {
            self.0.volume_by(steps);
        }
        fn tick(&mut self, elapsed_ms: u32) {
            self.0.tick(elapsed_ms);
        }
    }

    #[test]
    fn the_panel_opens_over_any_screen_and_works_with_the_buttons() {
        use crate::bluetooth::{FAKE_CONNECT_MS, FAKE_POWER_ON_MS, FakeBluetooth};
        let mut app = app().with_bluetooth(Box::new(FakeBluetooth::new()));
        assert_eq!(app.controls_focus(), None);

        // Over Home.
        assert_eq!(app.open_controls(), Effect::Pushed);
        assert_eq!(app.open_controls(), Effect::None, "it is already down");
        assert_eq!(app.depth(), 2);
        assert_eq!(app.context(), Context::List);
        assert_eq!(app.controls_focus(), Some(0));
        assert_eq!(app.controls_len(), 1, "only the switch while it is off");
        assert_eq!(app.handle(Command::Down), Effect::None);

        // Select on the switch turns Bluetooth on.
        assert_eq!(app.handle(Command::Select), Effect::Changed);
        assert_eq!(app.bluetooth().power, Power::TurningOn);
        app.tick(FAKE_POWER_ON_MS);
        assert_eq!(app.bluetooth().power, Power::On);
        assert_eq!(app.controls_len(), 3, "the two remembered devices");

        // Down to the first device and connect to it.
        assert_eq!(app.handle(Command::Down), Effect::Changed);
        assert_eq!(app.controls_focus(), Some(1));
        app.handle(Command::Select);
        assert_eq!(app.bluetooth().devices[0].link, Link::Connecting);
        app.tick(FAKE_CONNECT_MS);
        assert_eq!(app.bluetooth().connected().unwrap().name, "Kitchen Speaker");
        // Select again lets it go.
        app.handle(Command::Select);
        assert!(app.bluetooth().connected().is_none());

        // The volume keys still work with the panel down.
        let before = app.player_state().volume;
        app.handle(Command::VolumeUp);
        assert_eq!(app.player_state().volume, before + 1);

        // Turning it off empties the list; the focus is never left past its end.
        app.handle(Command::Down);
        assert_eq!(app.controls_focus(), Some(2));
        assert_eq!(app.activate_control(0), Effect::Changed);
        assert_eq!(app.bluetooth().power, Power::Off);
        assert_eq!(app.controls_len(), 1);
        assert_eq!(app.controls_focus(), Some(0));
        assert_eq!(app.activate_control(3), Effect::None, "no such item");

        // Back puts the panel away, and Home is as it was.
        assert_eq!(app.handle(Command::Back), Effect::Popped);
        assert_eq!(app.depth(), 1);
        assert!(matches!(app.page(), Page::List(l) if l.title == "Today"));
        assert_eq!(app.activate_control(0), Effect::None, "the panel is away");

        // Over Now Playing, and back to it.
        focus_on(&mut app, "Songs");
        app.handle(Command::Select);
        app.handle(Command::Select);
        assert_eq!(*app.page(), Page::NowPlaying);
        let depth = app.depth();
        assert_eq!(app.open_controls(), Effect::Pushed);
        assert!(matches!(app.page(), Page::Controls(_)));
        assert_eq!(app.back(), Effect::Popped);
        assert_eq!(*app.page(), Page::NowPlaying);
        assert_eq!(app.depth(), depth);
    }

    #[test]
    fn with_no_bluetooth_backend_the_switch_does_nothing() {
        let mut app = app();
        app.open_controls();
        assert_eq!(app.bluetooth().power, Power::Unavailable);
        app.handle(Command::Select);
        app.tick(5_000);
        assert_eq!(app.bluetooth().power, Power::Unavailable);
        assert_eq!(app.controls_len(), 1);
    }

    #[test]
    fn the_player_is_told_where_a_queue_was_started_from() {
        let noted = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let mut app = App::new(demo(), Box::new(Noting(FakePlayer::new(), noted.clone())));

        // The second mix, its third track.
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        let slot = list(&app).mix.expect("a mix");
        app.handle(Command::Down);
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);

        // An album, its first track.
        app.handle(Command::Back);
        app.handle(Command::Back);
        focus_on(&mut app, "Albums");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);

        // Songs, its second track.
        app.handle(Command::Back);
        app.handle(Command::Back);
        app.handle(Command::Back);
        focus_on(&mut app, "Songs");
        assert_eq!(app.handle(Command::Select), Effect::Pushed);
        app.handle(Command::Down);
        assert_eq!(app.handle(Command::Select), Effect::Pushed);

        assert_eq!(
            *noted.borrow(),
            [
                (2, PlayedFrom::Mix(slot)),
                (0, PlayedFrom::Album),
                (1, PlayedFrom::Library)
            ]
        );
    }
}
