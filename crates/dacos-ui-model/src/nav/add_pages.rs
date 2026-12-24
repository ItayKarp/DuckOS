//! The pages of Add Music: what is being downloaded, the sources, signing in
//! to one, its places and their songs. What they show comes from
//! [`AddMusic`]; docs/add-music-plan.md §2 and §3 say what they are for.

use crate::add_music::{
    Account, AddMusic, At, Download, Fit, Key as SongKey, Looking, Open, Place, Refused, Secret,
    SignIn, Song, Source, Stage, State, Step, Trouble, Waits,
};
use crate::catalog::Tint;
use crate::keyboard::{Keyboard, Wanted};

use super::{Action, App, Effect, Live, Page, Row, Switch, Tone, muted, plain, row};

/// One of the pages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AddPage {
    /// What is being downloaded, and the sources.
    Root,
    /// Every song in the queue.
    Downloads,
    /// One of them, as it was last known.
    Download(Download),
    /// Signing in to a source, or its places.
    Source(String),
    /// The songs in a place, and what can be set for it.
    Place(At),
    PlaceSettings(At),
    /// The code to be scanned, and the one an ad leads to.
    Scan(String),
    Ad(At),
    /// Whether that is really wanted.
    SignOut(String),
    Clear,
}

/// Something asked from a row of theirs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Ask {
    Source(String),
    /// With a phone number, or with a code.
    SignIn(String, bool),
    SignOut(String),
    Look(String),
    Place(At),
    Pin(At),
    Follow(At),
    /// Opens the page of a song in the queue.
    Show(SongKey),
    Fetch(SongKey),
    /// Begins to mark songs, and ends it.
    Select(At),
    Unselect,
    Mark(String),
    FetchMarked,
    Remove(SongKey),
    Clear,
}

/// What Now Playing, the panel and the lists are not: a code to be scanned
/// with the phone, large, over a line or two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Code {
    /// None while it is being fetched.
    pub link: Option<Secret>,
    pub caption: String,
    /// The caption is long, and the code gives it room.
    pub wordy: bool,
}

/// Songs without a picture have a square in this colour.
const NO_PICTURE: Tint = [58, 58, 60];
/// This many rows before the end of a list more is asked for.
const AHEAD: usize = 6;

/// A page or a keyboard belongs to a source that is being signed in to, or
/// to one that is signed in to.
enum Within<'a> {
    SignIn(&'a str),
    Inside(&'a str),
}

fn within(page: &Page) -> Option<Within<'_>> {
    if let Page::Keyboard(keyboard) = page {
        let signs_in = !matches!(
            keyboard.wanted,
            Wanted::Network | Wanted::Search | Wanted::Preset
        );
        return signs_in.then_some(Within::SignIn(&keyboard.id));
    }
    match page.list()?.live.as_ref()? {
        Live::Add(AddPage::Scan(source)) => Some(Within::SignIn(source)),
        Live::Add(AddPage::SignOut(source)) => Some(Within::Inside(source)),
        Live::Add(AddPage::Place(at) | AddPage::PlaceSettings(at) | AddPage::Ad(at)) => {
            Some(Within::Inside(&at.source))
        }
        _ => None,
    }
}

fn action(title: &str, asked: Ask) -> Row {
    let mut r = plain(title, Action::Add(asked));
    r.tone = Tone::Action;
    r
}

fn switch(title: &str, on: bool, asked: Ask) -> Row {
    let mut r = plain(title, Action::Add(asked));
    r.switch = Some(if on { Switch::On } else { Switch::Off });
    r
}

fn leads_to(title: &str, page: AddPage) -> Row {
    let mut r = plain(title, Action::OpenLive(Live::Add(page)));
    r.chevron = true;
    r
}

fn megabytes(bytes: u64) -> String {
    format!("{} MB", (bytes as f64 / 1e6).round().max(1.0))
}

/// "3 Songs".
fn songs(n: usize) -> String {
    match n {
        1 => "1 Song".to_string(),
        n => format!("{n} Songs"),
    }
}

/// A size and an artist, if there is one: the size is what would be cut off
/// at the end.
fn by(artist: &str, bytes: u64) -> String {
    match artist {
        "" => megabytes(bytes),
        artist => format!("{} · {artist}", megabytes(bytes)),
    }
}

fn trouble_text(trouble: &Trouble) -> String {
    match trouble {
        Trouble::NoRoom(megabytes) => return format!("{megabytes} MB more needed on the card"),
        Trouble::Card => "The card cannot be written",
        Trouble::Gone => "No longer there",
        Trouble::Protected => "Protected",
        Trouble::CannotPlay => "Can't be played",
        Trouble::Damaged => "The file is damaged",
    }
    .to_string()
}

fn refused_text(wanted: Wanted, refused: &Refused) -> String {
    match (refused, wanted) {
        (Refused::NoAnswer, _) => "No answer. Try again",
        (Refused::TooMany(minutes), _) => {
            return format!("Too many tries: wait {minutes} min");
        }
        (Refused::Wrong, Wanted::Phone) => "This number doesn't work",
        (Refused::Wrong, Wanted::Code) => "Wrong code",
        (Refused::Wrong, _) => "Wrong password",
    }
    .to_string()
}

fn wanted(step: &Step) -> Option<Wanted> {
    match step {
        Step::Scan(_) => None,
        Step::Phone => Some(Wanted::Phone),
        Step::Code => Some(Wanted::Code),
        Step::Password => Some(Wanted::Password),
    }
}

impl App {
    /// Gives the app sources to add music from. Without them Home has no
    /// Add Music.
    pub fn with_add_music(mut self, add_music: Box<dyn AddMusic>) -> App {
        self.add_music = Some(add_music);
        self.follow();
        let home = self.home();
        self.stack[0] = Page::List(home);
        self
    }

    pub fn add_music(&self) -> Option<&State> {
        self.add_music.as_ref().map(|a| a.state())
    }

    /// There is a network, or no telling.
    pub(super) fn online(&self) -> bool {
        self.wifi_seen
            .as_ref()
            .is_none_or(|w| w.connected().is_some())
    }

    fn wifi_first(&self) -> Option<Row> {
        (!self.online()).then(|| {
            let mut r = plain("Connect to Wi-Fi", Action::OpenLive(Live::Wifi));
            r.tone = Tone::Action;
            r.chevron = true;
            r
        })
    }

    /// The title and the rows of one of the pages.
    pub(super) fn add_page(&self, page: &mut AddPage) -> (String, Vec<Row>) {
        let Some(state) = self.add_music() else {
            return (String::new(), Vec::new());
        };
        match page {
            AddPage::Root => ("Add Music".to_string(), self.root_rows(state)),
            AddPage::Downloads => {
                let mut rows: Vec<Row> = self.wifi_first().into_iter().collect();
                rows.extend(state.queue.iter().map(|d| self.download_row(state, d)));
                if state.queue.is_empty() {
                    rows.push(muted("Nothing is being downloaded"));
                } else if state.queue.len() > 1 {
                    let mut r = leads_to("Remove All", AddPage::Clear);
                    r.chevron = false;
                    r.tone = Tone::Danger;
                    rows.push(r);
                }
                ("Downloads".to_string(), rows)
            }
            AddPage::Download(known) => {
                let there = state.download(&known.key);
                if let Some(there) = there {
                    known.clone_from(there);
                }
                let mut head = self.download_row(state, known);
                head.action = Action::None;
                if there.is_none() {
                    head.subtitle = "On the player".to_string();
                    head.tone = Tone::Good;
                    head.progress = None;
                }
                let mut about = plain(&by(&known.artist, known.bytes), Action::None);
                about.tone = Tone::Muted;
                let mut rows = vec![head, about];
                if there.is_some() {
                    if matches!(known.stage, Stage::Failed(_)) {
                        rows.push(action("Try Again", Ask::Fetch(known.key.clone())));
                    }
                    let mut r = plain("Remove", Action::Add(Ask::Remove(known.key.clone())));
                    r.tone = Tone::Danger;
                    rows.push(r);
                }
                ("Download".to_string(), rows)
            }
            AddPage::Source(id) => match state.source(id) {
                Some(source) => (source.name.clone(), self.source_rows(source)),
                None => (String::new(), Vec::new()),
            },
            AddPage::Place(at) => {
                let place = state.place(at);
                let title = place.map(|p| p.name.clone()).unwrap_or_default();
                (title, self.place_rows(state, at))
            }
            AddPage::PlaceSettings(at) => {
                let Some(place) = state.place(at) else {
                    return (String::new(), Vec::new());
                };
                let mut rows = vec![switch("Pin to Top", place.pinned, Ask::Pin(at.clone()))];
                if let Some(follows) = place.follows {
                    let follow = Ask::Follow(at.clone());
                    let mut r = switch("Get New Songs", follows, follow);
                    r.subtitle = "By themselves, on Wi-Fi".to_string();
                    rows.push(r);
                }
                (place.name.clone(), rows)
            }
            AddPage::Scan(id) => {
                let source = state.source(id);
                let name = source.map(|s| s.name.clone()).unwrap_or_default();
                let phone = Ask::SignIn(id.clone(), true);
                let mut rows = vec![plain("Use Phone Number", Action::Add(phone))];
                let account = source.map(|s| &s.account);
                if let Some(Account::SigningIn(sign_in)) = account
                    && sign_in.refused.is_some()
                {
                    let again = Ask::SignIn(id.clone(), false);
                    rows.insert(0, plain("Try Again", Action::Add(again)));
                }
                (name, rows)
            }
            AddPage::Ad(at) => {
                let ad = state.open_at(at).and_then(|open| open.ad.as_ref());
                let title = ad.map(|ad| ad.title.clone()).unwrap_or_default();
                (title, vec![plain("Done", Action::Cancel)])
            }
            AddPage::SignOut(id) => {
                let mut r = plain("Sign Out", Action::Add(Ask::SignOut(id.clone())));
                r.subtitle = "Your songs stay on the player".to_string();
                r.tone = Tone::Danger;
                let name = state.source(id).map(|s| s.name.clone());
                let rows = vec![r, plain("Cancel", Action::Cancel)];
                (name.unwrap_or_default(), rows)
            }
            AddPage::Clear => {
                let n = songs(state.queue.len());
                let mut r = plain(&format!("Remove {n}"), Action::Add(Ask::Clear));
                r.subtitle = "What was not downloaded yet".to_string();
                r.tone = Tone::Danger;
                let rows = vec![r, plain("Cancel", Action::Cancel)];
                ("Downloads".to_string(), rows)
            }
        }
    }

    fn root_rows(&self, state: &State) -> Vec<Row> {
        let mut rows: Vec<Row> = self.wifi_first().into_iter().collect();
        let count = |f: fn(&Stage) -> bool| state.queue.iter().filter(|d| f(&d.stage)).count();
        let failed = count(|stage| matches!(stage, Stage::Failed(_)));
        // The one on its way, or the next.
        let mut going = state.queue.iter();
        if let Some(first) = going.find(|d| !matches!(d.stage, Stage::Failed(_))) {
            rows.push(self.download_row(state, first));
        }
        let others = state.queue.len() - usize::from(failed < state.queue.len());
        if others > 0 {
            let mut r = leads_to("All Downloads", AddPage::Downloads);
            let waiting = others - failed;
            r.subtitle = match (waiting, failed) {
                (waiting, 0) => format!("{waiting} more waiting"),
                (0, failed) => format!("{failed} not downloaded"),
                (waiting, failed) => format!("{waiting} waiting, {failed} not downloaded"),
            };
            if failed > 0 {
                r.tone = Tone::Bad;
            }
            rows.push(r);
        }
        for source in &state.sources {
            let open = Action::Add(Ask::Source(source.id.clone()));
            let mut r = row(&source.name, "", true, None, None, open);
            (r.subtitle, r.tone) = match source.account {
                Account::SignedIn => ("Signed in".to_string(), Tone::Normal),
                Account::Ended => ("Signed out".to_string(), Tone::Bad),
                _ => ("Not signed in".to_string(), Tone::Normal),
            };
            rows.push(r);
        }
        rows
    }

    /// A song in the queue, and how it stands.
    fn download_row(&self, state: &State, d: &Download) -> Row {
        let mut r = plain(&d.title, Action::Add(Ask::Show(d.key.clone())));
        match &d.stage {
            Stage::Fetching(percent) => {
                r.subtitle = format!("Downloading… {percent}%");
                r.progress = Some(*percent);
            }
            Stage::Waiting => r.subtitle = self.waiting_text(state).to_string(),
            Stage::Failed(trouble) => {
                r.subtitle = trouble_text(trouble);
                r.tone = Tone::Bad;
            }
        }
        r
    }

    fn waiting_text(&self, state: &State) -> &'static str {
        match state.waits {
            _ if !self.online() => "Waiting for Wi-Fi",
            None => "Waiting",
            Some(Waits::NoAnswer) => "Waiting for the network",
            Some(Waits::Asked) => "Asked to wait a while",
            Some(Waits::Battery) => "Waiting: low battery",
            Some(Waits::SignIn) => "Waiting for you to sign in",
        }
    }

    fn source_rows(&self, source: &Source) -> Vec<Row> {
        let id = &source.id;
        let mut rows: Vec<Row> = self.wifi_first().into_iter().collect();
        if source.account != Account::SignedIn {
            if source.account == Account::Ended {
                let mut r = plain("Signed Out", Action::None);
                r.subtitle = "From another device".to_string();
                r.tone = Tone::Bad;
                rows.push(r);
            }
            if self.online() {
                let mut r = action("Sign In with a Code", Ask::SignIn(id.clone(), false));
                r.subtitle = "Scan it with your phone".to_string();
                rows.push(r);
                let mut r = action("Use Phone Number", Ask::SignIn(id.clone(), true));
                r.subtitle = format!("A code comes in {}", source.name);
                rows.push(r);
            }
            rows.push(muted(&source.notice));
            return rows;
        }
        // The pinned ones first, and otherwise as they came.
        let (pinned, rest): (Vec<&Place>, Vec<&Place>) =
            source.places.iter().partition(|p| p.pinned);
        for place in pinned.into_iter().chain(rest) {
            let at = At {
                source: id.clone(),
                place: place.id.clone(),
            };
            let open = Action::Add(Ask::Place(at));
            let mut r = row(&place.name, &place.latest, true, None, None, open);
            if place.follows == Some(true) {
                r.value = "Auto".to_string();
            } else if place.pinned {
                r.value = "Pinned".to_string();
            }
            rows.push(r);
        }
        match source.looking {
            Looking::Now => rows.push(muted("Looking for music…")),
            Looking::NoAnswer => rows.push(no_answer(Ask::Look(id.clone()))),
            _ if source.places.is_empty() => rows.push(muted("No chats with music")),
            _ => {}
        }
        let mut r = leads_to("Sign Out", AddPage::SignOut(id.clone()));
        r.chevron = false;
        r.tone = Tone::Danger;
        rows.push(r);
        rows
    }

    /// The marked songs of a place, while songs are being marked there.
    fn marked(&self, at: &At) -> Option<&Vec<String>> {
        let marks = self.marks.as_ref().filter(|(there, _)| there == at);
        marks.map(|(_, marked)| marked)
    }

    fn place_rows(&self, state: &State, at: &At) -> Vec<Row> {
        let mut rows: Vec<Row> = self.wifi_first().into_iter().collect();
        let Some(open) = state.open_at(at) else {
            return rows;
        };
        let marked = self.marked(at);
        if let Some(marked) = marked {
            let all = open.songs.iter().filter(|s| marked.contains(&s.id));
            let mut r = if marked.is_empty() {
                muted("Choose Songs")
            } else {
                let title = format!("Download {}", songs(marked.len()));
                let mut r = action(&title, Ask::FetchMarked);
                r.subtitle = megabytes(all.map(|s| s.bytes).sum());
                r
            };
            r.focus_with(Ask::FetchMarked);
            rows.push(r);
            rows.push(plain("Cancel", Action::Add(Ask::Unselect)));
        } else {
            if !open.songs.is_empty() {
                rows.push(action("Select Songs", Ask::Select(at.clone())));
            }
            rows.push(leads_to("Options", AddPage::PlaceSettings(at.clone())));
        }
        let song = |song| self.offered_row(state, open, song, marked);
        rows.extend(open.songs.iter().map(song));
        match open.looking {
            Looking::Now | Looking::More => rows.push(muted("Looking for songs…")),
            Looking::NoAnswer => rows.push(no_answer(Ask::Place(at.clone()))),
            Looking::Done if open.songs.is_empty() => rows.push(muted("No songs here")),
            Looking::Done => {}
        }
        rows
    }

    /// A song at its source.
    fn offered_row(
        &self,
        state: &State,
        open: &Open,
        song: &Song,
        marked: Option<&Vec<String>>,
    ) -> Row {
        let key = SongKey {
            source: open.at.source.clone(),
            song: song.id.clone(),
        };
        let mut r = if let Some(d) = state.download(&key) {
            let mut r = self.download_row(state, d);
            if marked.is_some() {
                r.action = Action::None;
            }
            r
        } else {
            let mut r = plain(&song.title, Action::None);
            r.subtitle = by(&song.artist, song.bytes);
            match (&song.fit, marked) {
                (Fit::CannotPlay, _) => {
                    r.subtitle = format!("Can't be played ({})", song.kind.to_uppercase());
                    r.tone = Tone::Muted;
                }
                (Fit::Protected, _) => {
                    r.subtitle = "Protected: can't be saved".to_string();
                    r.tone = Tone::Muted;
                }
                (fit, Some(marked)) => {
                    if *fit == Fit::OnPlayer {
                        r.subtitle = "On the player".to_string();
                        r.tone = Tone::Good;
                    }
                    r.mark = Some(marked.contains(&song.id));
                    r.action = Action::Add(Ask::Mark(song.id.clone()));
                }
                // Fetched again it would take up room twice. Who wants that
                // can mark it.
                (Fit::OnPlayer, None) => {
                    r.subtitle = "On the player".to_string();
                    r.tone = Tone::Good;
                }
                (Fit::Fine, None) => r.action = Action::Add(Ask::Fetch(key)),
            }
            r
        };
        r.tint = Some(NO_PICTURE);
        r.picture.clone_from(&song.picture);
        r
    }

    pub(super) fn ask_add(&mut self, asked: Ask) -> Effect {
        let Some(add) = &mut self.add_music else {
            return Effect::None;
        };
        let mut then = Effect::Changed;
        match asked {
            Ask::Source(id) => {
                if add.state().source(&id).map(|s| &s.account) == Some(&Account::SignedIn) {
                    add.look(&id);
                }
                self.follow();
                return self.open_live(Live::Add(AddPage::Source(id)));
            }
            Ask::SignIn(id, by_phone) => {
                add.sign_in(&id, by_phone);
                self.follow();
                if !matches!(self.page(), Page::List(_)) {
                    // From the code to the number, or a new code.
                    self.keep_to_account(true);
                    return Effect::Changed;
                }
                if !by_phone {
                    return self.open_live(Live::Add(AddPage::Scan(id)));
                }
                let name = self.add_music().and_then(|s| s.source(&id));
                let name = name.map(|s| s.name.clone()).unwrap_or_default();
                let keyboard = Keyboard::to_type(Wanted::Phone, &id, &name);
                self.stack.push(Page::Keyboard(keyboard));
                return Effect::Pushed;
            }
            Ask::SignOut(id) => {
                add.sign_out(&id);
                then = Effect::Popped;
            }
            Ask::Look(id) => add.look(&id),
            Ask::Place(at) => {
                add.open(&at);
                self.marks = None;
                self.follow();
                let page = Live::Add(AddPage::Place(at));
                if self.page().list().and_then(|l| l.live.as_ref()) == Some(&page) {
                    return Effect::Changed;
                }
                return self.open_live(page);
            }
            Ask::Pin(at) => {
                let pinned = add.state().place(&at).is_some_and(|p| p.pinned);
                add.pin(&at, !pinned);
            }
            Ask::Follow(at) => {
                let follows = add.state().place(&at).and_then(|p| p.follows);
                add.follow(&at, !follows.unwrap_or(false));
            }
            Ask::Show(key) => {
                let Some(there) = add.state().download(&key).cloned() else {
                    return Effect::None;
                };
                return self.open_live(Live::Add(AddPage::Download(there)));
            }
            Ask::Fetch(key) => add.fetch(&[key]),
            Ask::Select(at) => self.marks = Some((at, Vec::new())),
            Ask::Unselect => self.marks = None,
            Ask::Mark(song) => {
                if let Some((_, marked)) = &mut self.marks {
                    match marked.iter().position(|m| *m == song) {
                        Some(there) => drop(marked.remove(there)),
                        None => marked.push(song),
                    }
                }
            }
            Ask::FetchMarked => {
                let Some((at, marked)) = self.marks.take() else {
                    return Effect::None;
                };
                // In the order they are listed in, not in that of the marking.
                let open = add.state().open_at(&at);
                let listed = open.iter().flat_map(|open| &open.songs);
                let keys: Vec<SongKey> = listed
                    .filter(|s| marked.contains(&s.id))
                    .map(|s| SongKey {
                        source: at.source.clone(),
                        song: s.id.clone(),
                    })
                    .collect();
                add.fetch(&keys);
            }
            Ask::Remove(key) => {
                add.remove(&key);
                then = Effect::Popped;
            }
            Ask::Clear => {
                add.clear();
                then = Effect::Popped;
            }
        }
        self.follow();
        // The marks are the app's own, and no backend says they changed.
        self.live_version = self.live_version.wrapping_add(1);
        self.remake_live();
        if then == Effect::Popped {
            return self.back();
        }
        then
    }

    /// What was typed to sign in is done.
    pub(super) fn answer_sign_in(&mut self, source: &str, text: &str) -> Effect {
        if let Some(add) = &mut self.add_music {
            add.answer(source, text);
        }
        self.follow();
        self.keep_to_account(true);
        Effect::Changed
    }

    /// Sees to it that the pages are those of an account that is as it is:
    /// signed in, the code or the keyboard goes; signed out from elsewhere,
    /// the chats do; and from the number it goes on to the code. `fresh` says
    /// that something has just changed.
    pub(super) fn keep_to_account(&mut self, fresh: bool) {
        let Some(state) = self.add_music.as_ref().map(|a| a.state()) else {
            return;
        };
        let account = |id: &str| state.source(id).map(|s| &s.account);
        let gone = |page: &Page| match within(page) {
            Some(Within::SignIn(id)) => !matches!(account(id), Some(Account::SigningIn(_))),
            Some(Within::Inside(id)) => !matches!(account(id), Some(Account::SignedIn)),
            None => false,
        };
        if let Some(at) = self.stack.iter().position(gone) {
            // Not from under the panel or a song: then it is done later.
            if self.stack[at..].iter().all(|page| within(page).is_some()) {
                self.stack.truncate(at);
                self.moved = Effect::Popped;
            }
            return;
        }
        let signs_in = |page: &Page| matches!(within(page), Some(Within::SignIn(_)));
        if !self.stack.iter().any(signs_in) {
            // It was left.
            let left = |s: &&Source| matches!(s.account, Account::SigningIn(_));
            let left = state.sources.iter().find(left).map(|s| s.id.clone());
            if let (Some(id), Some(add)) = (left, &mut self.add_music) {
                add.stop_sign_in(&id);
                self.follow();
            }
            return;
        }

        let Some(Within::SignIn(id)) = within(self.page()) else {
            return;
        };
        let Some(source) = state.source(id) else {
            return;
        };
        let Account::SigningIn(sign_in) = &source.account else {
            return;
        };
        let (id, name, sign_in) = (id.to_string(), source.name.clone(), sign_in.clone());
        self.show_step(&id, &name, &sign_in, fresh);
    }

    fn show_step(&mut self, id: &str, name: &str, sign_in: &SignIn, fresh: bool) {
        let Some(wanted) = wanted(&sign_in.step) else {
            if matches!(self.page(), Page::Keyboard(_)) {
                self.stack.pop();
                let page = self.live_page(Live::Add(AddPage::Scan(id.to_string())));
                self.stack.push(Page::Code(page));
                self.moved = Effect::Changed;
            }
            return;
        };
        let note = sign_in.refused.as_ref();
        let note = note.map(|refused| refused_text(wanted, refused));
        let mut typed = match self.page() {
            Page::Keyboard(typed) if typed.wanted == wanted => typed.clone(),
            _ => Keyboard::to_type(wanted, id, name),
        };
        if fresh && let Some(note) = note {
            if sign_in.refused == Some(Refused::Wrong) && wanted == Wanted::Code {
                // Nobody mends a code.
                typed = Keyboard::to_type(wanted, id, name);
            }
            typed.note = note;
        }
        typed.busy = sign_in.busy;
        let typed = Page::Keyboard(typed);
        if *self.page() != typed {
            *self.stack.last_mut().expect("the keyboard is on it") = typed;
            self.moved = Effect::Changed;
        }
    }

    /// While songs are marked: what is done with them and the row that does
    /// it, to be kept in sight however far down the list is.
    pub fn bar(&self) -> Option<(&str, usize)> {
        let Page::List(list) = self.page() else {
            return None;
        };
        let does = |r: &Row| r.action == Action::Add(Ask::FetchMarked) && r.tone == Tone::Action;
        let at = list.rows.iter().position(does)?;
        Some((&list.rows[at].title, at))
    }

    /// The chat on screen, if its source wants an ad shown with it: a mark in
    /// the status bar, and nothing in the list.
    fn ad_at(&self) -> Option<&At> {
        let Page::List(list) = self.page() else {
            return None;
        };
        let Live::Add(AddPage::Place(at)) = list.live.as_ref()? else {
            return None;
        };
        self.add_music()?.open_at(at)?.ad.as_ref().map(|_| at)
    }

    pub fn has_ad(&self) -> bool {
        self.ad_at().is_some()
    }

    /// The mark was touched: all of the ad. Only now is it seen, and whoever
    /// paid for it told so.
    pub fn open_ad(&mut self) -> Effect {
        let Some(at) = self.ad_at().cloned() else {
            return Effect::None;
        };
        if let Some(add) = &mut self.add_music {
            add.ad_opened(&at);
        }
        self.open_live(Live::Add(AddPage::Ad(at)))
    }

    /// The code that is on screen, if one is.
    pub fn code(&self) -> Option<Code> {
        let Page::Code(list) = self.page() else {
            return None;
        };
        let state = self.add_music()?;
        match list.live.as_ref()? {
            Live::Add(AddPage::Scan(id)) => {
                let source = state.source(id)?;
                let Account::SigningIn(sign_in) = &source.account else {
                    return None;
                };
                let link = match &sign_in.step {
                    Step::Scan(link) => link.clone(),
                    _ => None,
                };
                let refused = sign_in.refused.is_some();
                let caption = match refused {
                    true => "No answer".to_string(),
                    false => format!("In {} on your phone: {}", source.name, source.scan_in),
                };
                Some(Code {
                    link,
                    caption,
                    wordy: false,
                })
            }
            Live::Add(AddPage::Ad(at)) => {
                let ad = state.open_at(at)?.ad.as_ref()?;
                Some(Code {
                    link: Some(Secret(ad.link.clone())),
                    caption: format!("{}: {}", ad.label, ad.text),
                    wordy: true,
                })
            }
            _ => None,
        }
    }

    /// `row` can be seen, and is the last that can. Near the end of a list of
    /// songs more of them are asked for.
    pub fn saw(&mut self, row: usize) {
        let Some(list) = self.page().list() else {
            return;
        };
        let Some(Live::Add(AddPage::Place(at))) = &list.live else {
            return;
        };
        let near = row + AHEAD >= list.rows.len();
        let more = self.add_music().and_then(|s| s.open_at(at));
        if near
            && more.is_some_and(|open| open.looking == Looking::More)
            && let Some(add) = &mut self.add_music
        {
            add.more();
        }
    }

    /// On one of these pages nobody has to be told that songs came.
    pub(super) fn on_add_music(&self) -> bool {
        let live = self.page().list().and_then(|list| list.live.as_ref());
        matches!(live, Some(Live::Add(_)))
    }

    /// Songs came, all that there were to come.
    pub(super) fn songs_came(&self) -> Option<(u32, &str)> {
        let state = self.add_music()?;
        let on = |d: &Download| !matches!(d.stage, Stage::Failed(_));
        let done = state.untold > 0 && !state.queue.iter().any(on);
        done.then_some((state.untold, state.last.as_str()))
    }
}

fn no_answer(again: Ask) -> Row {
    let mut r = action("Try Again", again);
    r.subtitle = "No answer".to_string();
    r
}

impl Row {
    /// Greyed for now, and the same row to the focus as when it is not.
    fn focus_with(&mut self, asked: Ask) {
        self.action = Action::Add(asked);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::add_music::{FAKE_ANSWER_MS, FAKE_SCAN_MS, FAKE_SONG_MS};
    use crate::{FakeAddMusic, FakePlayer, FakeWifi, Wifi, catalog};

    /// A source that can be changed from outside while the app has it.
    struct Shared(Rc<RefCell<FakeAddMusic>>, State);

    impl Shared {
        fn with(&mut self, f: impl FnOnce(&mut FakeAddMusic)) {
            f(&mut self.0.borrow_mut());
            self.1 = self.0.borrow().state().clone();
        }
    }

    impl AddMusic for Shared {
        fn state(&self) -> &State {
            &self.1
        }
        fn sign_in(&mut self, source: &str, by_phone: bool) {
            self.with(|f| f.sign_in(source, by_phone));
        }
        fn answer(&mut self, source: &str, text: &str) {
            self.with(|f| f.answer(source, text));
        }
        fn stop_sign_in(&mut self, source: &str) {
            self.with(|f| f.stop_sign_in(source));
        }
        fn sign_out(&mut self, source: &str) {
            self.with(|f| f.sign_out(source));
        }
        fn look(&mut self, source: &str) {
            self.with(|f| f.look(source));
        }
        fn open(&mut self, at: &At) {
            self.with(|f| f.open(at));
        }
        fn more(&mut self) {
            self.with(|f| f.more());
        }
        fn pin(&mut self, at: &At, pinned: bool) {
            self.with(|f| f.pin(at, pinned));
        }
        fn follow(&mut self, at: &At, follows: bool) {
            self.with(|f| f.follow(at, follows));
        }
        fn fetch(&mut self, songs: &[SongKey]) {
            self.with(|f| f.fetch(songs));
        }
        fn remove(&mut self, song: &SongKey) {
            self.with(|f| f.remove(song));
        }
        fn clear(&mut self) {
            self.with(|f| f.clear());
        }
        fn ad_opened(&mut self, at: &At) {
            self.with(|f| f.ad_opened(at));
        }
        fn allow(&mut self, online: bool, battery_low: bool) {
            self.with(|f| f.allow(online, battery_low));
        }
        fn told(&mut self) {
            self.with(|f| f.told());
        }
        fn tick(&mut self, elapsed_ms: u32) {
            self.with(|f| f.tick(elapsed_ms));
        }
    }

    /// An app on Wi-Fi, and the source it has.
    fn app(source: FakeAddMusic) -> (App, Rc<RefCell<FakeAddMusic>>) {
        let mut wifi = FakeWifi::new();
        wifi.set_power(true);
        (0..40).for_each(|_| wifi.tick(100));
        wifi.join("Corner Cafe", None);
        wifi.tick(5_000);
        let state = source.state().clone();
        let source = Rc::new(RefCell::new(source));
        let app = App::new(catalog::demo(), Box::new(FakePlayer::new()))
            .with_wifi(Box::new(wifi))
            .with_add_music(Box::new(Shared(source.clone(), state)));
        (app, source)
    }

    fn pass(app: &mut App, ms: u32) {
        for _ in 0..ms.div_ceil(50) {
            app.tick(50);
        }
    }

    fn titles(app: &App) -> Vec<&str> {
        let rows = &app.page().list().expect("a list").rows;
        rows.iter().map(|r| r.title.as_str()).collect()
    }

    fn the<'a>(app: &'a App, title: &str) -> &'a Row {
        let mut rows = app.page().list().expect("a list").rows.iter();
        rows.find(|r| r.title == title)
            .unwrap_or_else(|| panic!("no {title}: {:?}", titles(app)))
    }

    fn choose(app: &mut App, title: &str) -> Effect {
        let at = titles(app).iter().position(|t| *t == title);
        app.activate(at.unwrap_or_else(|| panic!("no {title}: {:?}", titles(app))))
    }

    /// In the chat with this name, with its songs there.
    fn in_chat(name: &str) -> (App, Rc<RefCell<FakeAddMusic>>) {
        let (mut app, source) = app(FakeAddMusic::new().signed_in());
        choose(&mut app, "Add Music");
        choose(&mut app, "Telegram");
        choose(&mut app, name);
        pass(&mut app, FAKE_ANSWER_MS);
        (app, source)
    }

    fn account(source: &Rc<RefCell<FakeAddMusic>>) -> Account {
        source.borrow().state().sources[0].account.clone()
    }

    #[test]
    fn a_sign_in_that_is_left_is_ended_and_one_that_is_scanned_shows_the_chats() {
        let (mut app, source) = app(FakeAddMusic::new());
        choose(&mut app, "Add Music");
        choose(&mut app, "Telegram");
        assert_eq!(choose(&mut app, "Sign In with a Code"), Effect::Pushed);
        pass(&mut app, FAKE_ANSWER_MS);
        let code = app.code().unwrap();
        assert!(code.link.is_some() && code.caption.contains("Link Desktop Device"));
        // The link is a key to the account.
        assert!(!format!("{:?} {:?}", app.code(), app.add_music()).contains("tg://"));
        app.back();
        pass(&mut app, 50);
        assert_eq!(account(&source), Account::SignedOut);
        assert_eq!(app.moved(), Effect::None);

        choose(&mut app, "Sign In with a Code");
        pass(&mut app, FAKE_ANSWER_MS + FAKE_SCAN_MS + 100);
        assert_eq!(app.moved(), Effect::Popped);
        assert_eq!(app.moved(), Effect::None, "it is said once");
        pass(&mut app, FAKE_ANSWER_MS);
        assert_eq!(titles(&app)[0], "My Music Bot");
        assert_eq!(*titles(&app).last().unwrap(), "Sign Out");

        choose(&mut app, "Sign Out");
        choose(&mut app, "Sign Out");
        assert_eq!(account(&source), Account::SignedOut);
        assert!(titles(&app).contains(&"Use Phone Number"));
    }

    #[test]
    fn signed_out_from_elsewhere_no_page_goes_from_under_a_song() {
        let (mut app, source) = in_chat("My Music Bot");
        let chat = app.depth();
        app.stack.push(Page::NowPlaying);
        source
            .borrow_mut()
            .change(|state| state.sources[0].account = Account::Ended);
        pass(&mut app, 100);
        assert_eq!((app.depth(), app.moved()), (chat + 1, Effect::None));
        app.back();
        pass(&mut app, 50);
        assert_eq!((app.depth(), app.moved()), (chat - 1, Effect::Popped));
        assert_eq!(the(&app, "Signed Out").tone, Tone::Bad);
    }

    #[test]
    fn a_tap_fetches_a_song_once_and_only_one_that_can_be_had() {
        let (mut app, _) = in_chat("My Music Bot");
        choose(&mut app, "Voice of the Attic");
        choose(&mut app, "Second Kettle");
        let queue = |app: &App| app.add_music().unwrap().queue.len();
        assert_eq!(queue(&app), 0);
        assert_eq!(the(&app, "Second Kettle").subtitle, "On the player");
        choose(&mut app, "Night Bus");
        assert_eq!(the(&app, "Night Bus").subtitle, "Waiting");
        // Now it leads to how it is getting on.
        assert_eq!(choose(&mut app, "Night Bus"), Effect::Pushed);
        assert_eq!(queue(&app), 1);
        pass(&mut app, FAKE_SONG_MS / 2);
        assert!(the(&app, "Night Bus").progress.is_some());
        pass(&mut app, FAKE_SONG_MS);
        assert_eq!(the(&app, "Night Bus").subtitle, "On the player");
        assert!(!titles(&app).contains(&"Remove"));
        assert_eq!(app.message(), None, "it was there to be seen");
    }

    #[test]
    fn marked_songs_go_into_the_queue_as_they_are_listed() {
        let (mut app, _) = in_chat("My Music Bot");
        choose(&mut app, "Select Songs");
        assert_eq!(app.bar(), None);
        for title in ["Copper", "Second Kettle", "Clipper", "Second Kettle"] {
            choose(&mut app, title);
        }
        assert_eq!(the(&app, "Copper").mark, Some(true));
        assert_eq!(the(&app, "Second Kettle").mark, Some(false));
        assert_eq!(the(&app, "Voice of the Attic").mark, None);
        assert_eq!(app.bar(), Some(("Download 2 Songs", 0)));
        choose(&mut app, "Download 2 Songs");
        assert_eq!(app.bar(), None);
        let queue = &app.add_music().unwrap().queue;
        let queue: Vec<&str> = queue.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(queue, ["Clipper", "Copper"]);

        // Left and opened again, nothing is being marked.
        choose(&mut app, "Select Songs");
        app.back();
        choose(&mut app, "My Music Bot");
        pass(&mut app, FAKE_ANSWER_MS);
        assert_eq!(titles(&app)[0], "Select Songs");
    }

    #[test]
    fn more_songs_are_asked_for_near_the_end_and_none_after_the_last() {
        let (mut app, _) = in_chat("My Music Bot");
        let rows = |app: &App| app.page().list().unwrap().rows.len();
        let first = rows(&app);
        app.saw(3);
        pass(&mut app, FAKE_ANSWER_MS);
        assert_eq!(rows(&app), first);
        for _ in 0..5 {
            app.saw(rows(&app) - 1);
            pass(&mut app, FAKE_ANSWER_MS);
        }
        // Two more pages, and no row that says it is still looking.
        assert_eq!(rows(&app), first + 24 - 1);
    }

    #[test]
    fn without_wifi_the_pages_say_so_and_lead_to_it() {
        let (mut app, _) = in_chat("My Music Bot");
        choose(&mut app, "Night Bus");
        choose(&mut app, "Clipper");
        app.wifi.as_mut().unwrap().set_power(false);
        pass(&mut app, 50);
        assert_eq!(the(&app, "Clipper").subtitle, "Waiting for Wi-Fi");
        assert_eq!(titles(&app)[0], "Connect to Wi-Fi");
        choose(&mut app, "Connect to Wi-Fi");
        assert_eq!(app.page().list().unwrap().title, "Wi-Fi");
    }

    #[test]
    fn songs_that_came_are_said_over_a_list_and_never_over_a_song() {
        let (mut app, _) = in_chat("My Music Bot");
        choose(&mut app, "Night Bus");
        while app.back() == Effect::Popped {}
        app.stack.push(Page::NowPlaying);
        pass(&mut app, FAKE_SONG_MS + 100);
        assert_eq!(app.message(), None);
        app.back();
        assert_eq!(app.message().unwrap().text, "Night Bus");
        app.message_shown();
        assert_eq!(app.message(), None);
        app.open_message();
        assert_eq!(app.page().list().unwrap().title, "Songs");
    }

    #[test]
    fn a_chat_that_is_held_shows_its_options_and_a_pinned_one_is_first() {
        let (mut app, _) = in_chat("My Music Bot");
        app.back();
        assert_eq!(app.hold(3), Effect::Pushed);
        let name = app.page().list().unwrap().title.clone();
        choose(&mut app, "Pin to Top");
        choose(&mut app, "Get New Songs");
        assert_eq!(the(&app, "Get New Songs").switch, Some(Switch::On));
        app.back();
        assert_eq!(titles(&app)[..2], ["My Music Bot", &*name]);
    }

    #[test]
    fn the_screen_stays_on_while_a_code_is_there_to_be_scanned() {
        let (app, _) = in_chat("Vinyl Rips & Oddities");
        let mut app = app.with_screen_off_after(Some(15), Box::new(|_| ()));
        app.open_ad();
        assert!(app.code().unwrap().caption.starts_with("Sponsored: "));
        app.touched();
        app.tick(20_000);
        assert!(!app.screen_is_due_off());
        app.back();
        assert!(app.screen_is_due_off());
    }

    /// A battery without a cable, at so many percent.
    struct At15(u8);

    impl crate::battery::Gauge for At15 {
        fn read(&mut self) -> Option<crate::battery::Charge> {
            Some(crate::battery::Charge {
                percent: self.0,
                plugged: false,
            })
        }
    }

    #[test]
    fn with_a_low_battery_songs_wait() {
        for (percent, says) in [(14, "Waiting: low battery"), (15, "Waiting")] {
            let (app, _) = in_chat("My Music Bot");
            let mut app = app.with_battery(Box::new(At15(percent)));
            app.tick(50);
            choose(&mut app, "Night Bus");
            assert_eq!(the(&app, "Night Bus").subtitle, says);
        }
    }

    #[test]
    fn the_player_does_not_turn_itself_off_while_a_song_comes() {
        let (app, source) = in_chat("My Music Bot");
        let mut app = app.with_battery(Box::new(At15(80)));
        choose(&mut app, "Night Bus");
        source.borrow_mut().change(|_| ());
        for _ in 0..40 {
            // Always on its way.
            source.borrow_mut().change(|state| {
                state.queue[0].stage = Stage::Fetching(50);
            });
            app.tick(1);
            app.rest_ms += 60_000;
        }
        assert!(app.ending().is_none());
    }

    #[test]
    fn whoever_paid_for_an_ad_hears_that_it_was_opened() {
        let (mut app, source) = in_chat("Vinyl Rips & Oddities");
        assert_eq!(source.borrow().ads_opened, 0);
        // A mark, and no row.
        assert!(app.has_ad() && !titles(&app).contains(&"Harbour Records"));
        assert_eq!(app.open_ad(), Effect::Pushed);
        assert!(!app.has_ad());
        assert_eq!(app.open_ad(), Effect::None);
        assert_eq!(source.borrow().ads_opened, 1);
        assert!(app.code().unwrap().wordy);
        assert!(!in_chat("My Music Bot").0.has_ad());
    }
}
