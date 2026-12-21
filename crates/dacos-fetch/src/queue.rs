//! The queue: what the listener chose, one song after another, on a thread
//! of its own. It is kept on the card and goes on at the next start.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::card;
use crate::job::{Config, Job};
use crate::list;
use crate::source::{Key, Song, Source, Trouble};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    Waiting,
    /// And how many of a hundred parts of it there are.
    Fetching(u8),
    /// It waits for the listener to try again or take it away.
    Failed(Trouble),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub song: Song,
    pub stage: Stage,
}

/// Why nothing is fetched at all for now. The player knows, not the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    /// Ends a song that is on its way; it goes on later.
    WifiOff,
    /// Below 15% and no cable. A song on its way is finished.
    Battery,
}

/// What the interface shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    pub items: Vec<Item>,
    pub hold: Option<Hold>,
    /// The sources that have to be waited for, and why.
    pub resting: Vec<(String, Trouble)>,
    /// How many songs came since DACOS started.
    pub fetched: u32,
}

/// A source that did not give a song.
struct Rest {
    source: String,
    why: Trouble,
    /// `None`: until it is signed in to again.
    until: Option<Instant>,
    /// How many times running.
    times: usize,
}

impl Rest {
    fn over(&self, now: Instant) -> bool {
        self.until.is_some_and(|until| until <= now)
    }
}

#[derive(Default)]
struct Inner {
    items: Vec<Item>,
    hold: Option<Hold>,
    rests: Vec<Rest>,
    fetched: u32,
    /// The queue on the card is not this one.
    changed: bool,
    ended: bool,
}

#[derive(Default)]
struct Shared {
    inner: Mutex<Inner>,
    /// Rung when there may be something to do.
    bell: Condvar,
    /// Goes up with every change.
    version: AtomicU32,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn changed(&self) {
        self.version.fetch_add(1, Ordering::Release);
    }
}

/// The queue. Dropped, it ends, and what was on its way is gone on with at
/// the next start.
pub struct Fetcher {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Fetcher {
    /// Goes on with what is kept on the card. `finished` is told of every
    /// song in its place, on the queue's thread, for the library to take in.
    pub fn start(
        config: Config,
        sources: Vec<Box<dyn Source>>,
        finished: impl FnMut(&Song, PathBuf) + Send + 'static,
    ) -> Fetcher {
        let kept = std::fs::read(config.queue()).unwrap_or_default();
        let shared = Arc::new(Shared {
            inner: Mutex::new(Inner {
                items: list::parse(&String::from_utf8_lossy(&kept)),
                ..Inner::default()
            }),
            ..Shared::default()
        });
        let for_thread = shared.clone();
        let thread = std::thread::spawn(move || {
            (config.begin)();
            Worker {
                shared: for_thread,
                job: Job::new(config),
                sources,
                finished,
            }
            .work();
        });
        Fetcher {
            shared,
            thread: Some(thread),
        }
    }

    fn change<T>(&self, change: impl FnOnce(&mut Inner) -> T) -> T {
        let done = change(&mut self.shared.lock());
        self.shared.changed();
        self.shared.bell.notify_all();
        done
    }

    /// Another number whenever [`state`](Self::state) is another. Only that a
    /// source has been waited for long enough does not show in it.
    pub fn version(&self) -> u32 {
        self.shared.version.load(Ordering::Acquire)
    }

    pub fn state(&self) -> State {
        let inner = self.shared.lock();
        let now = Instant::now();
        let rests = inner.rests.iter().filter(|rest| !rest.over(now));
        State {
            items: inner.items.clone(),
            hold: inner.hold,
            resting: rests
                .map(|rest| (rest.source.clone(), rest.why.clone()))
                .collect(),
            fetched: inner.fetched,
        }
    }

    /// Puts songs at the end. One that is there already is not there twice;
    /// if it had failed, it is tried again.
    pub fn add(&self, songs: Vec<Song>) {
        self.change(|inner| {
            for song in songs {
                match inner.items.iter_mut().find(|i| i.song.key == song.key) {
                    Some(item) if matches!(item.stage, Stage::Failed(_)) => {
                        let stage = Stage::Waiting;
                        *item = Item { song, stage };
                    }
                    Some(_) => {}
                    None => inner.items.push(Item {
                        song,
                        stage: Stage::Waiting,
                    }),
                }
            }
            inner.changed = true;
        });
    }

    /// Takes a song out, also one on its way.
    pub fn remove(&self, key: &Key) {
        self.change(|inner| {
            inner.items.retain(|item| item.song.key != *key);
            inner.changed = true;
        });
    }

    /// Tries a song again that had failed.
    pub fn retry(&self, key: &Key) {
        self.change(|inner| {
            let mut items = inner.items.iter_mut();
            let failed = |i: &&mut Item| matches!(i.stage, Stage::Failed(_)) && i.song.key == *key;
            if let Some(item) = items.find(failed) {
                item.stage = Stage::Waiting;
                inner.changed = true;
            }
        });
    }

    /// Goes on with a source at once: it was signed in to, or the listener
    /// asks. One that wants to be left alone for some time is.
    pub fn go_on(&self, source: &str) {
        self.change(|inner| {
            let asked = |rest: &Rest| rest.source != source || matches!(rest.why, Trouble::Wait(_));
            inner.rests.retain(asked);
        });
    }

    /// Tells the queue that it cannot fetch, or that it can again.
    pub fn hold(&self, hold: Option<Hold>) {
        self.change(|inner| {
            if inner.hold == Some(Hold::WifiOff) && hold != inner.hold {
                // There is another network now. What was tried before says
                // nothing.
                inner.rests.retain(|rest| rest.why != Trouble::NoAnswer);
            }
            inner.hold = hold;
        });
    }

    /// Ends it and waits until the card is left alone, which may take as long
    /// as a source takes to answer.
    pub fn end(mut self) {
        self.change(|inner| inner.ended = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Fetcher {
    fn drop(&mut self) {
        self.change(|inner| inner.ended = true);
    }
}

/// What the thread is to do next.
enum Next {
    Save,
    /// This source gives this song; it was tried so many times running.
    Fetch(usize, Song, usize),
    Wait(Option<Duration>),
    End,
}

struct Worker<F> {
    shared: Arc<Shared>,
    job: Job,
    sources: Vec<Box<dyn Source>>,
    finished: F,
}

impl<F: FnMut(&Song, PathBuf)> Worker<F> {
    fn next(&self, inner: &Inner) -> Next {
        if inner.changed {
            return Next::Save;
        }
        if inner.ended {
            return Next::End;
        }
        if inner.hold.is_some() {
            return Next::Wait(None);
        }
        let now = Instant::now();
        let mut soonest: Option<Duration> = None;
        for item in inner.items.iter().filter(|i| i.stage == Stage::Waiting) {
            let name = &item.song.key.source;
            // One for a source that this DACOS does not have stays there.
            let Some(source) = self.sources.iter().position(|s| s.name() == name) else {
                continue;
            };
            match inner.rests.iter().find(|rest| rest.source == *name) {
                Some(rest) if !rest.over(now) => {
                    let left = rest.until.map(|until| until - now);
                    soonest = [soonest, left].into_iter().flatten().min();
                }
                rest => {
                    let times = rest.map_or(0, |rest| rest.times);
                    return Next::Fetch(source, item.song.clone(), times);
                }
            }
        }
        Next::Wait(soonest)
    }

    fn work(&mut self) {
        // What a power cut left behind.
        self.save();
        loop {
            let next = {
                let shared = self.shared.clone();
                let mut inner = shared.lock();
                loop {
                    let bell = &shared.bell;
                    let next = self.next(&inner);
                    if matches!(next, Next::Wait(_)) {
                        self.sources.iter_mut().for_each(|source| source.rest());
                    }
                    inner = match next {
                        Next::Wait(None) => {
                            bell.wait(inner).unwrap_or_else(PoisonError::into_inner)
                        }
                        Next::Wait(Some(time)) => {
                            let woken = bell.wait_timeout(inner, time);
                            woken.unwrap_or_else(PoisonError::into_inner).0
                        }
                        next => break next,
                    };
                }
            };
            match next {
                Next::Save => self.save(),
                Next::Fetch(source, song, times) => self.fetch(source, &song, times),
                Next::Wait(_) => {}
                Next::End => return,
            }
        }
    }

    fn save(&mut self) {
        let items = {
            let mut inner = self.shared.lock();
            inner.changed = false;
            inner.items.clone()
        };
        keep(&self.job.config.queue(), &items);
        self.job.tidy(items.iter().map(|item| &item.song));
    }

    fn fetch(&mut self, source: usize, song: &Song, times: usize) {
        let started = Instant::now();
        let (shared, queue) = (self.shared.clone(), self.job.config.queue());
        let mut so_far = |have: u64| {
            let mut inner = shared.lock();
            if inner.ended || inner.hold == Some(Hold::WifiOff) {
                return Err(Trouble::NoAnswer);
            }
            let mut items = inner.items.iter_mut();
            let item = items.find(|item| item.song.key == song.key);
            let percent = (have * 100).checked_div(song.size).unwrap_or(0);
            let stage = Stage::Fetching(percent.min(100) as u8);
            let item = item.ok_or(Trouble::Removed)?;
            if item.stage != stage {
                item.stage = stage;
                shared.changed();
            }
            if std::mem::take(&mut inner.changed) {
                // Others came or went meanwhile.
                let items = inner.items.clone();
                drop(inner);
                keep(&queue, &items);
            }
            Ok(())
        };
        let from = &mut *self.sources[source];
        // Without a cover rather than never.
        let bare = times > 0;
        let done = self.job.run(from, song, bare, &mut so_far);
        let megabytes = song.size as f64 / 1e6;
        // Never which song: what the listener fetches is nobody's business.
        match &done {
            Ok(_) => println!(
                "  a song was fetched: {megabytes:.1} MB in {:.0} s",
                started.elapsed().as_secs_f64()
            ),
            Err(Trouble::Removed) => {}
            Err(why) => println!("  a song of {megabytes:.1} MB was not fetched: {why:?}"),
        }
        if let Ok(path) = &done {
            (self.finished)(song, path.clone());
        }

        let shared = self.shared.clone();
        let mut inner = shared.lock();
        inner.changed = true;
        shared.changed();
        let name = &song.key.source;
        let same = |item: &Item| item.song.key == song.key;
        let why = match done {
            Ok(_) => {
                inner.items.retain(|item| !same(item));
                inner.rests.retain(|rest| rest.source != *name);
                inner.fetched += 1;
                return;
            }
            Err(why) => why,
        };
        let stage = if why.passes() {
            Stage::Waiting
        } else {
            Stage::Failed(why.clone())
        };
        if let Some(item) = inner.items.iter_mut().find(|item| same(item)) {
            item.stage = stage;
        }
        if !why.passes() || inner.hold == Some(Hold::WifiOff) {
            return;
        }
        let again = self.job.config.again;
        let wait = match why {
            Trouble::Wait(seconds) => Some(Duration::from_secs(seconds.into())),
            Trouble::SignedOut => None,
            _ => Some(again[times.min(again.len() - 1)]),
        };
        inner.rests.retain(|rest| rest.source != *name);
        inner.rests.push(Rest {
            source: name.clone(),
            why,
            until: wait.map(|wait| Instant::now() + wait),
            times: times + 1,
        });
    }
}

/// Keeps the queue. If that fails, songs are in it at the next start that
/// were fetched already, or are missing from it.
fn keep(path: &Path, items: &[Item]) {
    // Its folder is not made: without the card it would be somewhere else.
    if let Err(why) = card::replace(path, list::to_text(items).as_bytes()) {
        println!("  the list of downloads is not kept: {why}");
    }
}
