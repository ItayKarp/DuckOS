//! The pages of Add Music, joined with what is behind them: Telegram's desk
//! and the queue. Each has its thread; this is on the interface's, and
//! nothing here waits.

use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use dacos_ui_model::AddMusic;
use dacos_ui_model::add_music::{
    Account, At, Download, Fit, Key, Looking, Open, SignIn, Stage, State, Step, Trouble, Waits,
};

use crate::queue::{self, Fetcher, Hold};
use crate::source::{Key as QueueKey, Trouble as Why};
use crate::telegram::client::{Api, Client};
use crate::telegram::desk::{Ask, Board, Desk, SharedBoard, look_at};
use crate::telegram::line::{Dial, Network};
use crate::telegram::session::Session;
use crate::telegram::source::Telegram;
use crate::telegram::{self};

pub struct Setup {
    pub queue: crate::Config,
    /// Where the sign-in is kept: in the player's own memory, never on the
    /// card.
    pub session: PathBuf,
    pub api: Api,
}

/// The songs that came and that nobody was told of: how many, and the last.
type Came = Arc<Mutex<(u32, String)>>;

/// The real thing behind [`AddMusic`].
pub struct Music {
    state: State,
    board: SharedBoard,
    board_seen: u32,
    asks: Sender<Ask>,
    fetcher: Fetcher,
    queue_seen: Option<u32>,
    /// Something is being waited for that ends by itself.
    resting: bool,
    since_ms: u32,
    came: Came,
    session: Arc<Session>,
    allowed: Option<(bool, bool)>,
    /// New songs that the queue has: up to which message of which chat, and
    /// for how long.
    marks: Vec<(String, i32, u32)>,
}

/// The queue has written down what it was given by then. Only after that is a
/// chat's mark moved: if the power goes in between, the songs are found again
/// and are not lost.
const MARK_AFTER_MS: u32 = 5_000;

fn queue_key(key: &Key) -> QueueKey {
    QueueKey {
        source: key.source.clone(),
        song: key.song.clone(),
    }
}

fn download(item: queue::Item) -> Download {
    let stage = match item.stage {
        queue::Stage::Waiting => Stage::Waiting,
        queue::Stage::Fetching(percent) => Stage::Fetching(percent),
        queue::Stage::Failed(why) => Stage::Failed(match why {
            Why::NoRoom(megabytes) => Trouble::NoRoom(megabytes),
            Why::Gone => Trouble::Gone,
            Why::Protected => Trouble::Protected,
            Why::CannotPlay => Trouble::CannotPlay,
            Why::Damaged => Trouble::Damaged,
            Why::Card | Why::NoAnswer | Why::Wait(_) | Why::SignedOut | Why::Removed => {
                Trouble::Card
            }
        }),
    };
    Download {
        key: Key {
            source: item.song.key.source,
            song: item.song.key.song,
        },
        title: item.song.title,
        artist: item.song.artist,
        bytes: item.song.size,
        stage,
    }
}

impl Music {
    /// Starts the threads, and goes on with what waited. `finished` is told
    /// of every song in its place.
    pub fn start(setup: Setup, finished: impl FnMut(PathBuf) + Send + 'static) -> Music {
        Music::start_on(Arc::new(Network), setup, finished)
    }

    pub(crate) fn start_on(
        dial: Arc<dyn Dial>,
        setup: Setup,
        mut finished: impl FnMut(PathBuf) + Send + 'static,
    ) -> Music {
        let session = Arc::new(Session::open(setup.session));
        let api = Arc::new(setup.api);
        let client = || Client::new(dial.clone(), api.clone(), session.clone());
        let signed_in = session.home().is_some();
        let board: SharedBoard = Arc::new(Mutex::new(Board::new(signed_in)));
        let (asks, asked) = channel();
        let (music, index) = (setup.queue.music.clone(), setup.queue.index.clone());
        let desk = Desk::new(client(), board.clone(), asked, music, index);
        let begin = setup.queue.begin;
        std::thread::spawn(move || {
            begin();
            desk.work();
        });

        let came = Came::default();
        let (for_queue, on_board) = (came.clone(), board.clone());
        let source = Box::new(Telegram::new(client()));
        let fetcher = Fetcher::start(setup.queue, vec![source], move |song, path| {
            finished(path);
            let mut came = for_queue.lock().unwrap_or_else(PoisonError::into_inner);
            came.0 += 1;
            came.1.clone_from(&song.title);
            drop(came);
            let mut board = look_at(&on_board);
            let mut songs = board.open.iter_mut().flat_map(|open| &mut open.songs);
            if let Some(there) = songs.find(|s| s.id == song.key.song) {
                there.fit = Fit::OnPlayer;
            }
            board.changed();
        });
        let mut music = Music {
            state: State::default(),
            // Not the board's, so that it is read at once.
            board_seen: u32::MAX,
            board,
            asks,
            fetcher,
            queue_seen: None,
            resting: false,
            since_ms: 0,
            came,
            session,
            allowed: None,
            marks: Vec::new(),
        };
        music.sync();
        music
    }

    fn ask(&self, asked: Ask) {
        // Without the thread nothing is answered, and nothing is lost either.
        let _ = self.asks.send(asked);
    }

    /// Changes the board at once, so that the page that opens shows it.
    fn change<T>(&mut self, change: impl FnOnce(&mut Board) -> T) -> T {
        let mut board = look_at(&self.board);
        let done = change(&mut board);
        board.changed();
        drop(board);
        self.sync();
        done
    }

    /// Takes over what the threads have come to.
    fn sync(&mut self) {
        let mut changed = false;
        if self.session.has_ended() {
            self.marks.clear();
            let mut board = look_at(&self.board);
            if board.source.account == Account::SignedIn {
                board.close(Account::Ended);
            }
        }
        let was_in = self.signed_in();
        let arrived;
        {
            let mut board = look_at(&self.board);
            arrived = std::mem::take(&mut board.arrived);
            if board.version != self.board_seen {
                self.board_seen = board.version;
                self.state.sources = vec![board.source.clone()];
                self.state.open.clone_from(&board.open);
                changed = true;
            }
        }
        if self.signed_in() && !was_in {
            self.fetcher.go_on(telegram::NAME);
        }
        for new in arrived {
            self.fetcher.add(new.songs);
            self.fetcher.go_on(telegram::NAME);
            self.marks.push((new.chat, new.newest, 0));
        }
        let version = self.fetcher.version();
        if self.queue_seen != Some(version) || (self.resting && self.since_ms >= 1000) {
            self.queue_seen = Some(version);
            self.since_ms = 0;
            let queue = self.fetcher.state();
            self.resting = !queue.resting.is_empty();
            let waiting = |item: &queue::Item| item.stage == queue::Stage::Waiting;
            self.state.waits = if !queue.items.iter().any(waiting) {
                None
            } else if queue.hold == Some(Hold::Battery) {
                Some(Waits::Battery)
            } else {
                queue.resting.first().map(|(_, why)| match why {
                    Why::Wait(_) => Waits::Asked,
                    Why::SignedOut => Waits::SignIn,
                    _ => Waits::NoAnswer,
                })
            };
            self.state.queue = queue.items.into_iter().map(download).collect();
            changed = true;
        }
        let came = self.came.lock().unwrap_or_else(PoisonError::into_inner);
        if self.state.untold != came.0 {
            self.state.untold = came.0;
            self.state.last.clone_from(&came.1);
            changed = true;
        }
        drop(came);
        if changed {
            self.state.version = self.state.version.wrapping_add(1);
        }
    }

    fn signed_in(&self) -> bool {
        let mut sources = self.state.sources.iter();
        sources.any(|s| s.account == Account::SignedIn)
    }
}

impl AddMusic for Music {
    fn state(&self) -> &State {
        &self.state
    }

    fn sign_in(&mut self, _: &str, by_phone: bool) {
        let turn = self.change(|board| {
            board.turn = board.turn.wrapping_add(1);
            board.source.account = Account::SigningIn(SignIn {
                step: if by_phone {
                    Step::Phone
                } else {
                    Step::Scan(None)
                },
                busy: false,
                refused: None,
            });
            board.turn
        });
        self.ask(if by_phone {
            Ask::Phone(turn)
        } else {
            Ask::Scan(turn)
        });
    }

    fn answer(&mut self, _: &str, text: &str) {
        let turn = self.change(|board| {
            if let Account::SigningIn(sign_in) = &mut board.source.account {
                sign_in.busy = true;
                sign_in.refused = None;
            }
            board.turn
        });
        self.ask(Ask::Answer(turn, text.to_string()));
    }

    fn stop_sign_in(&mut self, _: &str) {
        self.change(|board| {
            board.turn = board.turn.wrapping_add(1);
            board.source.account = Account::SignedOut;
        });
        self.ask(Ask::Stop);
    }

    fn sign_out(&mut self, _: &str) {
        self.marks.clear();
        self.session.leave();
        self.change(|board| board.close(Account::SignedOut));
        self.ask(Ask::SignOut);
    }

    fn look(&mut self, _: &str) {
        self.change(|board| board.source.looking = Looking::Now);
        self.ask(Ask::Look);
    }

    fn open(&mut self, at: &At) {
        let opened = self.change(|board| {
            board.opened = board.opened.wrapping_add(1);
            board.offered.clear();
            board.open = Some(Open {
                at: at.clone(),
                songs: Vec::new(),
                looking: Looking::Now,
                ad: None,
            });
            board.opened
        });
        self.ask(Ask::Open(opened, at.place.clone()));
    }

    fn more(&mut self) {
        let asked = self.change(|board| {
            let open = board.open.as_mut();
            let open = open.filter(|open| open.looking == Looking::More)?;
            open.looking = Looking::Now;
            Some(board.opened)
        });
        if let Some(opened) = asked {
            self.ask(Ask::More(opened));
        }
    }

    fn pin(&mut self, at: &At, pinned: bool) {
        self.session.pin(&at.place, pinned);
        self.change(|board| {
            let mut places = board.source.places.iter_mut();
            if let Some(place) = places.find(|p| p.id == at.place) {
                place.pinned = pinned;
            }
        });
    }

    fn follow(&mut self, at: &At, follows: bool) {
        let seen = self.change(|board| {
            let mut places = board.source.places.iter_mut();
            if let Some(place) = places.find(|p| p.id == at.place) {
                place.follows = Some(follows);
            }
            // What the listener sees of the chat is not new. Without that,
            // Telegram is asked what is there.
            let open = board.open.as_ref().is_some_and(|open| open.at == *at);
            let shown = board.offered.iter().filter(|_| open);
            let numbers = shown.filter_map(|s| telegram::read::parts(&s.key.song));
            numbers.map(|(_, message, _)| message).max().unwrap_or(0)
        });
        self.marks.retain(|(chat, ..)| *chat != at.place);
        self.session.follow(&at.place, follows.then_some(seen));
        self.ask(Ask::News);
    }

    fn ad_opened(&mut self, at: &At) {
        self.ask(Ask::AdOpened(at.place.clone()));
    }

    fn fetch(&mut self, songs: &[Key]) {
        let mut new = Vec::new();
        for key in songs.iter().map(queue_key) {
            if self.state.queue.iter().any(|d| queue_key(&d.key) == key) {
                self.fetcher.retry(&key);
                continue;
            }
            let board = look_at(&self.board);
            new.extend(board.offered.iter().find(|s| s.key == key).cloned());
        }
        self.fetcher.add(new);
        self.fetcher.go_on(telegram::NAME);
        self.sync();
    }

    fn remove(&mut self, song: &Key) {
        self.fetcher.remove(&queue_key(song));
        self.sync();
    }

    fn clear(&mut self) {
        for song in &self.state.queue {
            self.fetcher.remove(&queue_key(&song.key));
        }
        self.sync();
    }

    fn told(&mut self) {
        self.came.lock().unwrap_or_else(PoisonError::into_inner).0 = 0;
        self.sync();
    }

    fn allow(&mut self, online: bool, battery_low: bool) {
        if self.allowed.replace((online, battery_low)) == Some((online, battery_low)) {
            return;
        }
        self.fetcher.hold(match (online, battery_low) {
            (false, _) => Some(Hold::WifiOff),
            (true, true) => Some(Hold::Battery),
            (true, false) => None,
        });
        self.ask(Ask::Allow(online, online && !battery_low));
        self.sync();
    }

    fn tick(&mut self, elapsed_ms: u32) {
        self.since_ms = self.since_ms.saturating_add(elapsed_ms);
        for (chat, message, age) in &mut self.marks {
            *age += elapsed_ms;
            if *age >= MARK_AFTER_MS {
                self.session.saw(chat, *message);
            }
        }
        self.marks.retain(|(.., age)| *age < MARK_AFTER_MS);
        self.sync();
    }
}
