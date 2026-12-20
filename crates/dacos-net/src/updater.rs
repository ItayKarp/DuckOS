//! Software Update's other half: a thread that looks for a version, fetches
//! it and remembers across restarts what there was and what was said of it.
//!
//! In `.dacos`, beside the files that `start.sh` knows: `updates`, a few
//! settings in lines, and the text and the signature of the version that is
//! offered, which are checked again each time they are read.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use dacos_ui_model::updates::{self, News, Offer, Stage, State, Updates};

use crate::update::{self, Release, Signed, Source, Trouble, Version, Why};

const KEPT: &str = "updates";
const ABOUT: &str = "dacos-update.txt";
const SIGNATURE: &str = "dacos-update.sig";

pub struct Config {
    /// `.dacos` on the card.
    pub folder: PathBuf,
    /// What this DACOS says it is.
    pub version: String,
    /// See [`Source::new`].
    pub address: String,
    pub keys: Vec<[u8; 32]>,
    pub resolv_conf: PathBuf,
    /// Called first on the thread: to have it give way to the music.
    pub begin: fn(),
}

/// What is remembered from one start to the next.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Kept {
    by_itself: bool,
    looked: Option<u32>,
    /// The last version in use that the listener knows of.
    running: Option<String>,
    /// The versions that were spoken of: as new, and as taken back.
    offered: Option<String>,
    back: Option<String>,
}

impl Kept {
    fn read(text: &str) -> Kept {
        let find = |name: &str| {
            let mut lines = text.lines().filter_map(|line| line.split_once(' '));
            lines
                .find(|(n, _)| *n == name)
                .map(|(_, value)| value.to_string())
        };
        Kept {
            by_itself: find("look").is_none_or(|value| value != "off"),
            looked: find("looked").and_then(|value| value.parse().ok()),
            running: find("running"),
            offered: find("offered"),
            back: find("back"),
        }
    }

    fn to_text(&self) -> String {
        let look = if self.by_itself { "on" } else { "off" }.to_string();
        let looked = self.looked.map(|at| at.to_string());
        [
            ("look", Some(look)),
            ("looked", looked),
            ("running", self.running.clone()),
            ("offered", self.offered.clone()),
            ("back", self.back.clone()),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some(format!("{name} {}\n", value?)))
        .collect()
    }
}

struct Shared {
    state: State,
    kept: Kept,
    /// `kept` is not on the card yet.
    unkept: bool,
    /// Counts the changes to `state`.
    change: u64,
}

impl Shared {
    fn note(&mut self, change: impl FnOnce(&mut Kept)) {
        let before = self.kept.clone();
        change(&mut self.kept);
        self.unkept |= self.kept != before;
    }
}

enum Request {
    Look { asked: bool },
    Download,
    Keep,
}

/// Newer versions of DACOS, from its releases.
pub struct Updater {
    state: State,
    seen_change: u64,
    shared: Arc<Mutex<Shared>>,
    requests: Sender<Request>,
    stop: Arc<AtomicBool>,
    folder: PathBuf,
    running: Version,
}

impl Updater {
    /// Returns at once; what is known from before is read on the thread.
    pub fn start(config: Config) -> std::io::Result<Updater> {
        let Some(running) = Version::parse(&config.version) else {
            return Err(std::io::Error::other("this DACOS has no number"));
        };
        let kept = std::fs::read_to_string(config.folder.join(KEPT)).unwrap_or_default();
        let kept = Kept::read(&kept);
        let state = State {
            version: config.version.clone(),
            by_itself: kept.by_itself,
            looked: kept.looked,
            ..State::default()
        };
        let shared = Arc::new(Mutex::new(Shared {
            state: state.clone(),
            kept,
            unkept: false,
            change: 0,
        }));
        let (requests, inbox) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker {
            source: Source::new(&config.address, &config.keys, &config.resolv_conf),
            keys: config.keys,
            folder: config.folder.clone(),
            running,
            release: None,
            shared: shared.clone(),
            stop: stop.clone(),
        };
        let begin = config.begin;
        std::thread::Builder::new()
            .name("updates".into())
            .spawn(move || {
                begin();
                worker.run(&inbox);
            })?;
        Ok(Updater {
            state,
            seen_change: 0,
            shared,
            requests,
            stop,
            folder: config.folder,
            running,
        })
    }

    /// Changes something here and now, whatever the thread is busy with. It
    /// never holds the lock for longer than a change takes.
    fn change(&mut self, how: impl FnOnce(&mut Shared)) {
        let mut shared = self.shared.lock().unwrap();
        how(&mut shared);
        shared.change += 1;
        self.seen_change = shared.change;
        self.state = shared.state.clone();
    }

    fn ask(&self, request: Request) {
        let _ = self.requests.send(request);
    }

    /// A word for `start.sh` was left, or could not be.
    fn arranged(&mut self, done: std::io::Result<()>) -> bool {
        if let Err(why) = &done {
            println!("  update: it could not be arranged: {why}");
            self.change(|s| s.state.stage = Stage::Failed(updates::Trouble::Card));
        }
        done.is_ok()
    }
}

impl Updates for Updater {
    fn state(&self) -> &State {
        &self.state
    }

    fn look(&mut self, asked: bool) {
        if asked {
            self.change(|s| s.state.stage = Stage::Looking);
        }
        self.ask(Request::Look { asked });
    }

    fn download(&mut self) {
        self.stop.store(false, Ordering::Relaxed);
        self.change(|s| s.state.stage = Stage::Downloading(0));
        self.ask(Request::Download);
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    fn look_by_itself(&mut self, on: bool) {
        self.change(|s| {
            s.state.by_itself = on;
            s.note(|kept| kept.by_itself = on);
        });
        self.ask(Request::Keep);
    }

    fn told(&mut self) {
        let running = self.running.to_string();
        self.change(|s| {
            if let Some(news) = s.state.news.take() {
                s.note(|kept| {
                    kept.running = Some(running);
                    if let News::WentBack(version) = news {
                        kept.back = Some(version);
                    }
                });
            } else {
                s.state.untold = false;
                let offered = s.state.offer.as_ref().map(|offer| offer.version.clone());
                s.note(|kept| kept.offered = offered);
            }
        });
        self.ask(Request::Keep);
    }

    fn install(&mut self) -> bool {
        let offer = self.state.offer.as_ref();
        let version = offer.and_then(|offer| Version::parse(&offer.version));
        match version.filter(|_| self.state.stage == Stage::Ready) {
            Some(version) => {
                let done = update::ask_for(&self.folder, version);
                self.arranged(done)
            }
            None => false,
        }
    }

    fn go_back(&mut self) -> bool {
        let done = update::ask_to_go_back(&self.folder, self.running);
        self.arranged(done)
    }

    fn tick(&mut self, _elapsed_ms: u32) {
        // Never waits: if the thread is writing, the next frame will do.
        if let Ok(shared) = self.shared.try_lock()
            && shared.change != self.seen_change
        {
            self.seen_change = shared.change;
            self.state = shared.state.clone();
        }
    }
}

impl Drop for Updater {
    fn drop(&mut self) {
        // Not waited for: it may be waiting for an answer itself.
        self.stop.store(true, Ordering::Relaxed);
    }
}

struct Worker {
    source: Source,
    keys: Vec<[u8; 32]>,
    folder: PathBuf,
    running: Version,
    /// What is offered, or was not fit to be.
    release: Option<Release>,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
}

impl Worker {
    fn run(mut self, inbox: &Receiver<Request>) {
        self.begin();
        while let Ok(request) = inbox.recv() {
            match request {
                Request::Look { asked } => self.look(asked),
                Request::Download => self.download(),
                Request::Keep => {}
            }
            keep(&self.shared, &self.folder);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    fn set(&self, how: impl FnOnce(&mut Shared)) {
        let mut shared = self.lock();
        how(&mut shared);
        shared.change += 1;
    }

    /// What there is from before: the version before this one, what happened
    /// since, and a version that was already found.
    fn begin(&mut self) {
        let before = version_of(&self.folder.join("dacos-before"));
        let back = update::taken_back(&self.folder);
        let running = self.running;
        self.set(|s| {
            s.state.before = before.map(|version| version.to_string());
            let known = s.kept.running.as_deref().and_then(Version::parse);
            let failed = back
                .filter(|(version, why)| *why == Why::Failed && *version != running)
                .map(|(version, _)| version.to_string())
                .filter(|version| s.kept.back.as_ref() != Some(version));
            s.state.news = match (failed, known) {
                (Some(version), _) => Some(News::WentBack(version)),
                (None, Some(known)) if running > known => Some(News::Installed),
                _ => None,
            };
            if s.state.news.is_none() {
                s.note(|kept| kept.running = Some(running.to_string()));
            }
        });
        let there = |name| std::fs::read(self.folder.join(name));
        if let (Ok(text), Ok(signature)) = (there(ABOUT), there(SIGNATURE))
            && let Ok(release) = update::genuine(&text, &signature, &self.keys)
        {
            self.offer(release);
        }
        keep(&self.shared, &self.folder);
    }

    /// Offers a release, or the next time forgets the one there was.
    fn offer(&mut self, release: Release) {
        if release.version <= self.running {
            self.release = None;
            for name in [ABOUT, SIGNATURE, "dacos-new", "dacos-new.part"] {
                let _ = std::fs::remove_file(self.folder.join(name));
            }
            self.set(|s| {
                s.state.offer = None;
                s.state.unfit = None;
                s.state.untold = false;
                s.state.stage = Stage::Rest;
            });
            return;
        }
        let version = release.version.to_string();
        let back = update::taken_back(&self.folder);
        let back = back.filter(|(taken, _)| *taken == release.version);
        let unfit = matches!(back, Some((_, Why::Failed)));
        let ready = !unfit && update::is_there(&self.folder, &release);
        let offer = Offer {
            version: version.clone(),
            bytes: release.size,
            notes: release.notes.clone(),
            declined: back.is_some(),
        };
        self.release = Some(release);
        self.set(|s| {
            s.state.untold = back.is_none() && s.kept.offered.as_ref() != Some(&version);
            s.state.stage = if ready { Stage::Ready } else { Stage::Rest };
            s.state.unfit = unfit.then_some(version);
            s.state.offer = (!unfit).then_some(offer);
        });
    }

    fn look(&mut self, asked: bool) {
        let before = match self.lock().state.stage.clone() {
            Stage::Looking => Stage::Rest,
            other => other,
        };
        match self.source.newest() {
            Ok(Signed {
                text,
                signature,
                release,
            }) => {
                println!("  update: the newest is {}", release.version);
                if release.version > self.running {
                    // It has to be found out again after a restart; if that
                    // cannot be kept, so be it.
                    let _ = std::fs::write(self.folder.join(ABOUT), text);
                    let _ = std::fs::write(self.folder.join(SIGNATURE), signature);
                }
                self.offer(release);
                let now = SystemTime::now().duration_since(UNIX_EPOCH);
                let now = now.map_or(0, |d| d.as_secs() as u32);
                self.set(|s| {
                    s.state.looked = Some(now);
                    s.note(|kept| kept.looked = Some(now));
                });
            }
            Err(why) => {
                println!("  update: {why}");
                let stage = if asked {
                    Stage::Failed(shown(&why))
                } else {
                    before
                };
                self.set(|s| s.state.stage = stage);
            }
        }
    }

    fn download(&mut self) {
        let Some(release) = &self.release else {
            self.set(|s| s.state.stage = Stage::Rest);
            return;
        };
        let mut last = 0;
        let mut so_far = |have: u64| {
            let percent = (have * 100 / release.size) as u8;
            if percent != last {
                last = percent;
                self.set(|s| s.state.stage = Stage::Downloading(percent));
                // What was chosen meanwhile is not to wait for the end.
                keep(&self.shared, &self.folder);
            }
        };
        let fetched = self
            .source
            .fetch(release, &self.folder, &mut so_far, &self.stop);
        let stage = match &fetched {
            Ok(()) => Stage::Ready,
            Err(Trouble::Stopped) => Stage::Rest,
            Err(why) => Stage::Failed(shown(why)),
        };
        match fetched {
            Ok(()) => println!("  update: {} is there", release.version),
            Err(why) => println!("  update: {} did not come: {why}", release.version),
        }
        self.set(|s| s.state.stage = stage);
    }
}

/// Writes down what is to be remembered, if any of it is new.
fn keep(shared: &Mutex<Shared>, folder: &Path) {
    let kept = {
        let mut shared = shared.lock().unwrap();
        if !std::mem::take(&mut shared.unkept) {
            return;
        }
        shared.kept.to_text()
    };
    if let Err(why) = update::leave_word(folder, KEPT, &kept) {
        println!("  update: what was said is not kept: {why}");
    }
}

fn shown(why: &Trouble) -> updates::Trouble {
    match why {
        Trouble::NoAnswer(_) | Trouble::NotThere | Trouble::Stopped => updates::Trouble::NoAnswer,
        Trouble::NotGenuine | Trouble::Damaged => updates::Trouble::NotGenuine,
        Trouble::NoRoom(bytes) => updates::Trouble::NoRoom(bytes.div_ceil(1_000_000)),
        Trouble::Card(_) => updates::Trouble::Card,
    }
}

/// What a DACOS on the card says it is.
fn version_of(program: &Path) -> Option<Version> {
    if !program.exists() {
        return None;
    }
    let said = Command::new(program).arg("version").output().ok()?;
    let said = String::from_utf8(said.stdout).ok()?;
    Version::parse(said.strip_prefix("dacos ")?)
}
