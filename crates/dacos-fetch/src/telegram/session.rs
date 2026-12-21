//! What is kept of an account: its keys. **Whoever has this file has the
//! account**, so it is in the player's own memory, for the system's eyes
//! only, and never on a card.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::net::SocketAddr;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::line::AuthKey;

/// Where Telegram is, by the number of the data centre. Each says on
/// connecting where the others are now; these are for the first time.
const CENTRES: [(i32, &str); 5] = [
    (1, "149.154.175.53:443"),
    (2, "149.154.167.51:443"),
    (3, "149.154.175.100:443"),
    (4, "149.154.167.91:443"),
    (5, "91.108.56.130:443"),
];

#[derive(Default, Clone, PartialEq)]
struct Kept {
    /// The data centre the account is at, or 0 while nobody is signed in.
    home: i32,
    keys: BTreeMap<i32, AuthKey>,
    /// Of accounts that were signed out here and that Telegram has not been
    /// told of yet.
    leaving: Vec<(i32, AuthKey)>,
    /// What Telegram wants to hear besides the number of a chat.
    hashes: BTreeMap<String, i64>,
    pinned: Vec<String>,
    /// The chats whose new songs come by themselves, each with the number of
    /// the newest message with a song that was seen to. 0: whatever is there
    /// at the next look is not new.
    follows: BTreeMap<String, i32>,
}

impl Kept {
    fn to_text(&self) -> String {
        let hex = |key: &AuthKey| key.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut text = format!("home {}\n", self.home);
        for (centre, key) in &self.keys {
            text += &format!("key {centre} {}\n", hex(key));
        }
        for (centre, key) in &self.leaving {
            text += &format!("leaving {centre} {}\n", hex(key));
        }
        for (chat, hash) in &self.hashes {
            text += &format!("chat {chat} {hash}\n");
        }
        for chat in &self.pinned {
            text += &format!("pinned {chat}\n");
        }
        for (chat, seen) in &self.follows {
            text += &format!("follows {chat} {seen}\n");
        }
        text
    }

    fn parse(text: &str) -> Kept {
        let key = |hex: &str| -> Option<AuthKey> {
            let bytes = hex.as_bytes().as_chunks::<2>().0.iter().map(|pair| {
                let pair = std::str::from_utf8(pair).ok()?;
                u8::from_str_radix(pair, 16).ok()
            });
            bytes.collect::<Option<Vec<u8>>>()?.try_into().ok()
        };
        let mut kept = Kept::default();
        for line in text.lines() {
            let words: Vec<&str> = line.split(' ').collect();
            match words[..] {
                ["home", centre] => kept.home = centre.parse().unwrap_or(0),
                ["key", centre, hex] => {
                    if let (Ok(centre), Some(key)) = (centre.parse(), key(hex)) {
                        kept.keys.insert(centre, key);
                    }
                }
                ["leaving", centre, hex] => {
                    if let (Ok(centre), Some(key)) = (centre.parse(), key(hex)) {
                        kept.leaving.push((centre, key));
                    }
                }
                ["chat", chat, hash] => {
                    if let Ok(hash) = hash.parse() {
                        kept.hashes.insert(chat.to_string(), hash);
                    }
                }
                ["pinned", chat] => kept.pinned.push(chat.to_string()),
                ["follows", chat, seen] => {
                    let seen = seen.parse().unwrap_or(0);
                    kept.follows.insert(chat.to_string(), seen);
                }
                _ => {}
            }
        }
        if !kept.keys.contains_key(&kept.home) {
            kept.home = 0;
            kept.keys.clear();
        }
        kept
    }
}

/// Shared by the thread that downloads and the one behind the pages.
pub struct Session {
    file: PathBuf,
    kept: Mutex<Kept>,
    addresses: Mutex<BTreeMap<i32, SocketAddr>>,
    /// Telegram ended it, and nobody has been told yet.
    ended: AtomicBool,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Session {
    pub fn open(file: PathBuf) -> Session {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let addresses = CENTRES.map(|(centre, to)| (centre, to.parse().expect("an address")));
        Session {
            file,
            kept: Mutex::new(Kept::parse(&text)),
            addresses: Mutex::new(BTreeMap::from(addresses)),
            ended: AtomicBool::new(false),
        }
    }

    /// Whole or not at all, and never readable for others, not even for the
    /// moment it is written in.
    fn write(&self, text: &str) -> io::Result<()> {
        if let Some(folder) = self.file.parent() {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(folder)?;
        }
        let unfinished = self.file.with_extension("new");
        let _ = std::fs::remove_file(&unfinished);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&unfinished)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&unfinished, &self.file)
    }

    fn change(&self, change: impl FnOnce(&mut Kept)) {
        let mut kept = lock(&self.kept);
        let before = kept.clone();
        change(&mut kept);
        if *kept == before {
            return;
        }
        if let Err(why) = self.write(&kept.to_text()) {
            // It is good until the player is turned off.
            println!("  the sign-in is not kept: {why}");
        }
    }

    /// The account's own data centre, if somebody is signed in.
    pub fn home(&self) -> Option<i32> {
        Some(lock(&self.kept).home).filter(|&home| home != 0)
    }

    pub fn key(&self, centre: i32) -> Option<AuthKey> {
        lock(&self.kept).keys.get(&centre).copied()
    }

    pub fn learn_key(&self, centre: i32, key: AuthKey) {
        self.change(|kept| {
            // Signed out meanwhile, it is of no account.
            if kept.home != 0 {
                kept.keys.insert(centre, key);
            }
        });
    }

    /// The key is not known to Telegram any more.
    pub fn forget_key(&self, centre: i32) {
        self.change(|kept| {
            kept.keys.remove(&centre);
        });
    }

    pub fn sign_in(&self, home: i32, key: AuthKey) {
        self.ended.store(false, Ordering::Relaxed);
        self.change(|kept| {
            kept.home = home;
            kept.keys = BTreeMap::from([(home, key)]);
        });
    }

    /// Signed out here. Telegram is told as soon as it can be.
    pub fn leave(&self) {
        self.change(|kept| {
            let home = std::mem::take(&mut kept.home);
            let mut keys: Vec<(i32, AuthKey)> =
                std::mem::take(&mut kept.keys).into_iter().collect();
            // The account's own first.
            keys.sort_by_key(|(centre, _)| *centre != home);
            kept.leaving.extend(keys);
            kept.hashes.clear();
            kept.pinned.clear();
            kept.follows.clear();
        });
    }

    /// Also a key that was never taken for the account's.
    pub fn leave_with(&self, centre: i32, key: AuthKey) {
        self.change(|kept| kept.leaving.push((centre, key)));
    }

    pub fn leaving(&self) -> Option<(i32, AuthKey)> {
        lock(&self.kept).leaving.first().copied()
    }

    pub fn left(&self, gone: (i32, AuthKey)) {
        self.change(|kept| kept.leaving.retain(|key| *key != gone));
    }

    /// Telegram says that the account is not signed in to here any more. The
    /// chats stay known, for the songs that wait.
    pub fn end(&self) {
        self.change(|kept| {
            kept.home = 0;
            kept.keys.clear();
            // Whoever signs in next may be somebody else, whose messages
            // have other numbers.
            kept.follows.values_mut().for_each(|seen| *seen = 0);
        });
        self.ended.store(true, Ordering::Relaxed);
    }

    /// Whether that has happened since this was asked last.
    pub fn has_ended(&self) -> bool {
        self.ended.swap(false, Ordering::Relaxed)
    }

    pub fn address(&self, centre: i32) -> Option<SocketAddr> {
        lock(&self.addresses).get(&centre).copied()
    }

    pub fn learn_address(&self, centre: i32, to: SocketAddr) {
        lock(&self.addresses).insert(centre, to);
    }

    pub fn hash(&self, chat: &str) -> Option<i64> {
        lock(&self.kept).hashes.get(chat).copied()
    }

    pub fn learn_hashes(&self, chats: impl Iterator<Item = (String, i64)>) {
        self.change(|kept| {
            if kept.home != 0 {
                kept.hashes.extend(chats);
            }
        });
    }

    /// The chats whose new songs come by themselves.
    pub fn followed(&self) -> Vec<String> {
        lock(&self.kept).follows.keys().cloned().collect()
    }

    /// Up to which message the songs of a chat were seen to, if its new ones
    /// are wanted.
    pub fn follows(&self, chat: &str) -> Option<i32> {
        lock(&self.kept).follows.get(chat).copied()
    }

    /// Has the songs after message `seen` come by themselves, or no more.
    pub fn follow(&self, chat: &str, seen: Option<i32>) {
        self.change(|kept| match seen {
            Some(seen) => drop(kept.follows.insert(chat.to_string(), seen)),
            None => drop(kept.follows.remove(chat)),
        });
    }

    /// The songs up to this message are seen to.
    pub fn saw(&self, chat: &str, message: i32) {
        self.change(|kept| {
            if let Some(seen) = kept.follows.get_mut(chat) {
                *seen = message.max(*seen);
            }
        });
    }

    pub fn is_pinned(&self, chat: &str) -> bool {
        lock(&self.kept).pinned.iter().any(|there| there == chat)
    }

    pub fn pin(&self, chat: &str, pinned: bool) {
        self.change(|kept| {
            kept.pinned.retain(|there| there != chat);
            if pinned {
                kept.pinned.push(chat.to_string());
            }
        });
    }
}
