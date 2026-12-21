//! Signing in, the chats, the songs and the downloads, against a scripted
//! Telegram and with real files (docs/add-music-plan.md §10).

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use dacos_library::art;
use dacos_ui_model::AddMusic;
use dacos_ui_model::add_music::{
    Account, At, Fit, Key, Looking, Refused, SignIn, Stage, State, Step, Waits,
};

use super::line::Error;
use super::script::{CODE, Script, There};
use crate::tests::{Card, JPEG, wav};
use crate::{Api, Music, PIECE, Setup};

const HASH: &str = "the hash of the program";

struct Player {
    music: Music,
    card: Card,
    telegram: Script,
    came: Receiver<PathBuf>,
    /// Beside the card, as it is on the player.
    session: PathBuf,
}

fn start(card: &Card, telegram: &Script) -> (Music, Receiver<PathBuf>, PathBuf) {
    let session = PathBuf::from(format!("{}-inside/telegram", card.0.display()));
    let (send, came) = channel();
    let setup = Setup {
        queue: card.config(),
        session: session.clone(),
        api: Api {
            id: 1,
            hash: HASH.to_string(),
        },
    };
    let telegram = Arc::new(telegram.clone());
    let mut music = Music::start_on(telegram, setup, move |path| drop(send.send(path)));
    music.allow(true, false);
    (music, came, session)
}

impl Player {
    fn new(telegram: Script) -> Player {
        let card = Card::new();
        let (music, came, session) = start(&card, &telegram);
        Player {
            music,
            card,
            telegram,
            came,
            session,
        }
    }

    /// Lets time pass until it is so.
    fn until(&mut self, what: &str, so: impl Fn(&State) -> bool) {
        let started = Instant::now();
        while !so(self.music.state()) {
            let state = self.music.state();
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "{what}: {state:#?}"
            );
            std::thread::sleep(Duration::from_millis(3));
            self.music.tick(3);
        }
    }

    fn sign_in(&mut self) {
        self.telegram.world().scanned = true;
        self.music.sign_in("telegram", false);
        self.until("signed in", |s| account(s) == &Account::SignedIn);
        self.until("all chats", |s| s.sources[0].looking == Looking::Done);
    }

    fn open(&mut self, place: &str) {
        self.music.open(&at(place));
        self.until("songs", |s| {
            s.open.as_ref().unwrap().looking != Looking::Now
        });
    }

    /// Fetches the song of this name in the open chat.
    fn fetch(&mut self, title: &str) -> Key {
        let open = self.music.state().open.clone().unwrap();
        let song = open.songs.iter().find(|s| s.title == title).unwrap();
        let key = Key {
            source: "telegram".to_string(),
            song: song.id.clone(),
        };
        self.music.fetch(std::slice::from_ref(&key));
        key
    }

    /// Another look at the chats that are followed, as after three minutes.
    /// Gives how often their songs were asked for.
    fn look_for_new(&mut self) -> usize {
        let before = self.telegram.count("messages.search");
        self.music.allow(false, false);
        self.music.allow(true, false);
        // Long enough for the marks to be kept, too.
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(4));
            self.music.tick(400);
        }
        self.telegram.count("messages.search") - before
    }

    fn titles_on_card(&self) -> Vec<String> {
        let added = std::fs::read_to_string(self.card.0.join(".dacos/added.tsv"));
        let mut titles: Vec<String> = added
            .unwrap_or_default()
            .lines()
            .skip(2)
            .filter_map(|line| Some(line.split('\t').next()?.rsplit('/').next()?.to_string()))
            .collect();
        titles.sort();
        titles
    }

    fn songs(&self) -> Vec<(&str, Fit)> {
        let open = self.music.state().open.as_ref().unwrap();
        let songs = open.songs.iter();
        songs.map(|s| (s.title.as_str(), s.fit.clone())).collect()
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.session.parent().unwrap());
    }
}

fn at(place: &str) -> At {
    At {
        source: "telegram".to_string(),
        place: place.to_string(),
    }
}

fn account(state: &State) -> &Account {
    &state.sources[0].account
}

fn signing(state: &State) -> Option<&SignIn> {
    match account(state) {
        Account::SigningIn(sign_in) => Some(sign_in),
        _ => None,
    }
}

fn shown_link(state: &State) -> Option<String> {
    match &signing(state)?.step {
        Step::Scan(link) => link.as_ref().map(|link| link.0.clone()),
        _ => None,
    }
}

fn song(chat: &str, message: i32, title: &str) -> There {
    There {
        chat: chat.to_string(),
        message,
        file: i64::from(message) + 5_000,
        title: title.to_string(),
        artist: "Nobody".to_string(),
        seconds: 100,
        name: format!("{title}.wav"),
        mime: "audio/x-wav".to_string(),
        bytes: wav(3 * PIECE, message as u32),
        centre: 5,
        said_centre: 5,
        protected: false,
        tiny: None,
        picture: None,
        own_cover: None,
    }
}

/// A bot with songs, a channel, a friend, a group without any, and one song
/// in the saved messages.
fn telegram() -> Script {
    let script = Script::new();
    let mut world = script.world();
    let chats = [
        ("u100", "My Bot"),
        ("c200", "Vinyl"),
        ("p300", "Noa"),
        ("g400", "Quiet"),
    ];
    world.chats = chats
        .map(|(id, name)| (id.to_string(), name.to_string()))
        .to_vec();
    world.songs = vec![
        song("u100", 11, "Ruins"),
        song("u100", 12, "Clipper"),
        song("c200", 20, "Side A"),
        song("p300", 15, "For You"),
        song("me", 5, "Kept"),
    ];
    drop(world);
    script
}

#[test]
fn a_code_is_scanned_and_the_chats_with_music_come() {
    let mut player = Player::new(telegram());
    player.music.sign_in("telegram", false);
    assert!(matches!(
        signing(player.music.state()).unwrap().step,
        Step::Scan(None)
    ));
    player.until("a code", |s| shown_link(s).is_some());
    let link = shown_link(player.music.state()).unwrap();
    let token = link.strip_prefix("tg://login?token=").unwrap();
    assert_eq!(token.len(), 48, "36 bytes, with nothing after them");
    assert!(!format!("{:?}", player.music.state()).contains(token));

    player.telegram.world().scanned = true;
    player.until("signed in", |s| account(s) == &Account::SignedIn);
    player.until("all chats", |s| s.sources[0].looking == Looking::Done);
    let places = &player.music.state().sources[0].places;
    let places: Vec<(&str, &str)> = places
        .iter()
        .map(|p| (p.name.as_str(), p.latest.as_str()))
        .collect();
    // The newest first, and none for the group that has no music.
    let wanted = [
        ("Vinyl", "Side A · Nobody"),
        ("Noa", "For You · Nobody"),
        ("My Bot", "Clipper · Nobody"),
        ("Saved Messages", "Kept · Nobody"),
    ];
    assert_eq!(places, wanted);

    // The key is the account: for the system's eyes only, and not on the
    // card.
    let mode = |path: &std::path::Path| std::fs::metadata(path).unwrap().permissions().mode();
    assert_eq!(mode(&player.session) & 0o777, 0o600);
    assert_eq!(mode(player.session.parent().unwrap()) & 0o777, 0o700);
    assert!(!player.session.starts_with(&player.card.0));

    // Started again, it is signed in, and a chat is still pinned.
    player.music.pin(&at("u300"), true);
    let (music, came, _) = start(&player.card, &player.telegram);
    (player.music, player.came) = (music, came);
    assert_eq!(account(player.music.state()), &Account::SignedIn);
    player.music.look("telegram");
    player.until("all chats", |s| s.sources[0].looking == Looking::Done);
    let places = &player.music.state().sources[0].places;
    let pinned: Vec<&str> = places
        .iter()
        .filter(|p| p.pinned)
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!((places.len(), pinned), (4, vec!["Noa"]));
}

#[test]
fn a_code_that_is_left_signs_nobody_in() {
    let mut player = Player::new(telegram());
    // Left before there is one, it does not come back.
    player.music.sign_in("telegram", false);
    player.music.stop_sign_in("telegram");
    std::thread::sleep(Duration::from_millis(100));
    player.music.tick(100);
    assert_eq!(account(player.music.state()), &Account::SignedOut);

    player.music.sign_in("telegram", false);
    player.until("a code", |s| shown_link(s).is_some());
    player.music.stop_sign_in("telegram");
    player.telegram.world().scanned = true;
    std::thread::sleep(Duration::from_millis(100));
    player.music.tick(100);
    assert_eq!(account(player.music.state()), &Account::SignedOut);
    // Scanned in the very moment it was left, it signs out again.
    let started = Instant::now();
    while {
        let world = player.telegram.world();
        world.keys.iter().any(|(centre, _)| *centre == world.home)
    } {
        assert!(started.elapsed() < Duration::from_secs(10), "signed in");
        std::thread::sleep(Duration::from_millis(5));
    }
    let kept = std::fs::read_to_string(&player.session).unwrap_or_default();
    assert!(!kept.contains("\nkey "), "{kept}");
}

#[test]
fn a_number_a_wrong_code_and_a_wrong_password() {
    let telegram = telegram();
    telegram.world().password = Some(1);
    let mut player = Player::new(telegram);
    let is = |step: Step, refused: Option<Refused>| {
        move |s: &State| {
            signing(s).is_some_and(|i| !i.busy && i.step == step && i.refused == refused)
        }
    };
    player.music.sign_in("telegram", true);
    player.music.answer("telegram", "+1 555");
    assert!(signing(player.music.state()).unwrap().busy);
    player.until("no such number", is(Step::Phone, Some(Refused::Wrong)));
    player.music.answer("telegram", "+972 50-0000");
    player.until("a code", is(Step::Code, None));
    player.music.answer("telegram", "11111");
    player.until("a wrong code", is(Step::Code, Some(Refused::Wrong)));
    let flood = Error::Said("FLOOD_WAIT_301".to_string());
    player
        .telegram
        .world()
        .faults
        .push_back(("auth.signIn", flood));
    player.music.answer("telegram", CODE);
    player.until("too many", is(Step::Code, Some(Refused::TooMany(6))));
    player.music.answer("telegram", CODE);
    player.until("a password", is(Step::Password, None));
    player.music.answer("telegram", "sesame");
    player.until("a wrong password", is(Step::Password, Some(Refused::Wrong)));
    player.music.answer("telegram", "open sesame");
    player.until("signed in", |s| account(s) == &Account::SignedIn);
}

#[test]
fn a_chat_shows_what_can_be_had_and_more_as_it_is_asked_for() {
    let telegram = telegram();
    {
        let mut world = telegram.world();
        world.ad = Some("New and used vinyl");
        let mut protected = song("u100", 50, "Secret");
        protected.protected = true;
        let mut ogg = song("u100", 49, "Voice");
        (ogg.name, ogg.mime) = ("voice.ogg".to_string(), "audio/ogg".to_string());
        let mut bare = song("u100", 48, "");
        bare.name = "07 - Lost.flac".to_string();
        // As small as Telegram's are, without the start they all share.
        let tiny = std::fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/telegram/tiny.bin"
        ));
        bare.tiny = Some(tiny.unwrap());
        world.songs.extend([protected, ogg, bare]);
        let many = (100..140).map(|n| song("c200", n, &format!("Track {n}")));
        world.songs.extend(many);
    }
    let mut player = Player::new(telegram);
    player.sign_in();
    player.open("u100");
    let wanted = [
        ("Secret", Fit::Protected),
        ("Voice", Fit::CannotPlay),
        ("07 - Lost", Fit::Fine),
        ("Clipper", Fit::Fine),
        ("Ruins", Fit::Fine),
    ];
    assert_eq!(player.songs(), wanted);
    let open = player.music.state().open.clone().unwrap();
    assert_eq!(open.looking, Looking::Done);
    let pictures: Vec<bool> = open.songs.iter().map(|s| s.picture.is_some()).collect();
    assert_eq!(pictures, [false, false, true, false, false]);
    // Whoever paid for the bot's ad is told once it is opened, not before.
    let ad = open.ad.unwrap();
    assert_eq!(ad.label, "Ad");
    assert_eq!(player.telegram.count("messages.viewSponsoredMessage"), 0);
    player.music.ad_opened(&at("u100"));
    player.open("u100");
    assert_eq!(player.telegram.count("messages.viewSponsoredMessage"), 1);
    assert_eq!(player.telegram.count("messages.clickSponsoredMessage"), 1);
    assert_eq!(player.telegram.count("messages.getSponsoredMessages"), 1);

    player.open("c200");
    let open = player.music.state().open.clone().unwrap();
    assert_eq!((open.songs.len(), open.looking), (30, Looking::More));
    let ad = open.ad.unwrap();
    assert_eq!(ad.label, "Sponsored");
    player.music.more();
    player.until("more", |s| {
        s.open.as_ref().unwrap().looking == Looking::Done
    });
    let songs = player.songs();
    assert_eq!(songs.len(), 41);
    assert_eq!((songs[0].0, songs[40].0), ("Track 139", "Side A"));
    // Nobody is asked for ads in a chat with a person.
    player.open("u300");
    assert!(player.music.state().open.as_ref().unwrap().ad.is_none());
    assert_eq!(player.telegram.count("messages.getSponsoredMessages"), 2);
}

#[test]
fn a_song_comes_whole_with_telegrams_cover_whatever_happens_on_the_way() {
    let telegram = telegram();
    telegram.world().songs[0].own_cover = Some(JPEG.to_vec());
    telegram.world().songs[1].picture = Some(JPEG.to_vec());
    let ruins = telegram.world().songs[0].bytes.clone();
    let mut player = Player::new(telegram);
    player.sign_in();
    player.open("u100");
    {
        // The connection breaks.
        let mut world = player.telegram.world();
        world
            .faults
            .push_back(("upload.getFile", Error::net("broken")));
    }
    player.fetch("Ruins");
    player.until("it is here", |s| s.untold == 1);
    let path = player.came.recv().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), ruins);
    assert_eq!(
        std::fs::read(path.with_file_name("cover.jpg")).unwrap(),
        JPEG
    );
    assert_eq!(player.music.state().last, "Ruins");
    assert_eq!(player.songs()[1], ("Ruins", Fit::OnPlayer));
    assert!(player.music.state().queue.is_empty());

    // The picture in the message, where Telegram has no cover of its own.
    // The file is elsewhere, and its reference runs out.
    {
        let mut world = player.telegram.world();
        world.songs[1].said_centre = 1;
        let expired = Error::Said("FILE_REFERENCE_EXPIRED".to_string());
        world.faults.push_back(("upload.getFile", expired));
    }
    player.fetch("Clipper");
    player.until("it is here", |s| s.untold == 2);
    let path = player.came.recv().unwrap();
    assert!(art::has_picture(&path, path.parent().unwrap()));
    player.music.told();
    assert_eq!(player.music.state().untold, 0);

    // Known again in a new list, once they are in the library.
    player.card.library();
    player.open("u100");
    assert!(player.songs().iter().all(|(_, fit)| *fit == Fit::OnPlayer));
}

/// The decryption is our own (`vendor/grammers-crypto/DACOS.md`), and the
/// encryption the library's.
#[test]
fn what_the_library_encrypts_is_decrypted() {
    use grammers_crypto::aes::{ige_decrypt, ige_encrypt};
    let mut seed = 1u32;
    let mut noise = |_| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    for blocks in (0..200).chain([PIECE / 16]) {
        let key: [u8; 32] = std::array::from_fn(&mut noise);
        let iv: [u8; 32] = std::array::from_fn(&mut noise);
        let plain: Vec<u8> = (0..16 * blocks).map(&mut noise).collect();
        let mut bytes = plain.clone();
        ige_encrypt(&mut bytes, &key, &iv);
        assert!(blocks == 0 || bytes != plain);
        ige_decrypt(&mut bytes, &key, &iv);
        assert!(bytes == plain, "{blocks} blocks");
    }
}

#[test]
fn what_cannot_be_had_any_more_says_why() {
    let mut player = Player::new(telegram());
    player.sign_in();
    player.open("u100");
    player.telegram.world().songs[0].protected = true;
    player.telegram.world().songs.remove(1);
    player.fetch("Ruins");
    player.fetch("Clipper");
    let failed = |d: &dacos_ui_model::add_music::Download| matches!(d.stage, Stage::Failed(_));
    player.until("both failed", |s| {
        s.queue.len() == 2 && s.queue.iter().all(failed)
    });
    use dacos_ui_model::add_music::Trouble;
    let stages: Vec<Stage> = player
        .music
        .state()
        .queue
        .iter()
        .map(|d| d.stage.clone())
        .collect();
    let wanted = [Trouble::Protected, Trouble::Gone].map(Stage::Failed);
    assert_eq!(stages, wanted);
    player.music.clear();
    assert!(player.music.state().queue.is_empty());
}

#[test]
fn signed_out_on_the_phone_the_songs_wait_for_the_next_time() {
    let mut player = Player::new(telegram());
    player.sign_in();
    player.open("u100");
    player.telegram.world().keys.clear();
    player.fetch("Ruins");
    player.until("it is over", |s| account(s) == &Account::Ended);
    player.until("it waits", |s| s.waits == Some(Waits::SignIn));
    assert!(player.music.state().open.is_none());
    let kept = std::fs::read_to_string(&player.session).unwrap();
    assert!(
        !kept.contains("key ") && kept.starts_with("home 0\n"),
        "{kept}"
    );

    player.sign_in();
    player.until("it goes on by itself", |s| s.untold == 1);
    assert!(player.music.state().waits.is_none());
}

#[test]
fn signing_out_ends_it_at_telegram_too_if_need_be_later() {
    let mut player = Player::new(telegram());
    player.sign_in();
    player.open("u100");
    player.fetch("Ruins");
    player.until("it is here", |s| s.untold == 1);
    // At its own data centre, the files' and the covers'.
    assert_eq!(player.telegram.world().keys.len(), 3);

    player.telegram.world().off = true;
    player.music.allow(false, false);
    player.music.sign_out("telegram");
    assert_eq!(account(player.music.state()), &Account::SignedOut);
    assert!(player.music.state().open.is_none());
    std::thread::sleep(Duration::from_millis(100));
    let kept = std::fs::read_to_string(&player.session).unwrap();
    assert_eq!(kept.matches("leaving ").count(), 3, "it is not forgotten");
    assert!(!kept.contains("chat "));

    player.telegram.world().off = false;
    player.music.allow(true, false);
    let telegram = player.telegram.clone();
    player.until("nobody is signed in", |_| telegram.world().keys.is_empty());
    let file = player.session.clone();
    player.until("nothing is kept", |_| {
        std::fs::read_to_string(&file).unwrap() == "home 0\n"
    });
}

#[test]
fn without_a_network_or_with_a_low_battery_nothing_is_fetched() {
    let mut player = Player::new(telegram());
    player.sign_in();
    player.open("u100");
    player.music.allow(true, true);
    player.fetch("Ruins");
    player.until("it waits", |s| s.waits == Some(Waits::Battery));
    player.music.allow(true, false);
    player.until("it is here", |s| s.untold == 1);
    player.telegram.world().off = true;
    player.music.open(&at("c200"));
    player.until("no answer", |s| {
        s.open.as_ref().unwrap().looking == Looking::NoAnswer
    });
    player.telegram.world().off = false;
    player.open("c200");
    assert_eq!(player.songs().len(), 1);
}

#[test]
fn an_answer_to_a_page_that_was_left_is_dropped() {
    let mut player = Player::new(telegram());
    player.sign_in();
    for _ in 0..20 {
        player.music.open(&at("u100"));
        player.music.open(&at("c200"));
        player.until("songs", |s| {
            s.open.as_ref().unwrap().looking != Looking::Now
        });
        assert_eq!(player.songs(), [("Side A", Fit::Fine)]);
    }
}

#[test]
fn a_link_has_no_filling_at_its_end() {
    let links = [&b"abc"[..], b"abcd", b"abcde", &[0xff, 0xef, 0xbe]].map(super::desk::link);
    let wanted = ["YWJj", "YWJjZA", "YWJjZGU", "_---"];
    assert_eq!(links, wanted.map(|text| format!("tg://login?token={text}")));
}

/// Nobody is signed in: a code is asked for and left. Run by hand:
/// `os/with-telegram.sh cargo test -p dacos-fetch real -- --ignored`
#[test]
#[ignore = "talks to the real Telegram"]
fn the_real_telegram_gives_a_code() {
    let api = Api::built_in().expect("run it by os/with-telegram.sh");
    let card = Card::new();
    let session = card.0.with_extension("inside").join("telegram");
    let setup = Setup {
        queue: card.config(),
        session: session.clone(),
        api,
    };
    let mut music = Music::start(setup, |_| ());
    music.allow(true, false);
    music.sign_in("telegram", false);
    let started = Instant::now();
    while shown_link(music.state()).is_none() {
        let refused = signing(music.state()).and_then(|s| s.refused.clone());
        assert_eq!(refused, None);
        assert!(started.elapsed() < Duration::from_secs(40), "no code");
        std::thread::sleep(Duration::from_millis(50));
        music.tick(50);
    }
    println!("a code after {:.1} s", started.elapsed().as_secs_f64());
    music.stop_sign_in("telegram");
    assert!(!session.exists(), "nothing is kept of it");
}

#[test]
fn new_songs_of_a_followed_chat_come_by_themselves() {
    let mut player = Player::new(telegram());
    player.sign_in();
    let place = |s: &State, id: &str| s.place(&at(id)).unwrap().follows;
    assert_eq!(place(player.music.state(), "u100"), Some(false));
    assert_eq!(player.look_for_new(), 0, "nobody is followed");

    // What is there already is not new.
    player.music.follow(&at("u100"), true);
    assert_eq!(place(player.music.state(), "u100"), Some(true));
    assert!(player.look_for_new() > 0);
    assert!(player.music.state().queue.is_empty());
    assert_eq!(player.music.state().untold, 0);

    // One comes there, one elsewhere, and two that are of no use.
    {
        let mut world = player.telegram.world();
        let mut protected = song("u100", 32, "Secret");
        protected.protected = true;
        let mut ogg = song("u100", 33, "Voice");
        (ogg.name, ogg.mime) = ("voice.ogg".to_string(), "audio/ogg".to_string());
        world.songs.extend([
            song("u100", 31, "Asked For"),
            song("c200", 34, "Not Wanted"),
            protected,
            ogg,
        ]);
    }
    player.look_for_new();
    player.until("it came by itself", |s| s.untold == 1);
    assert_eq!(player.music.state().last, "Asked For");
    assert!(player.music.state().queue.is_empty());
    player.look_for_new();
    assert_eq!(player.music.state().untold, 1, "and only once");

    // After a new start it goes on from there.
    let (music, came, _) = start(&player.card, &player.telegram);
    (player.music, player.came) = (music, came);
    player
        .telegram
        .world()
        .songs
        .push(song("u100", 41, "Later"));
    player.look_for_new();
    player.until("the next one", |s| s.untold == 1);
    assert_eq!(player.music.state().last, "Later");

    // Switched off, no more.
    player.music.look("telegram");
    player.until("all chats", |s| s.sources[0].looking == Looking::Done);
    player.music.follow(&at("u100"), false);
    player
        .telegram
        .world()
        .songs
        .push(song("u100", 51, "Too Late"));
    assert_eq!(player.look_for_new(), 0);
    assert_eq!(
        player.titles_on_card().len(),
        2,
        "{:?}",
        player.titles_on_card()
    );
}

#[test]
fn many_new_songs_all_come_and_one_taken_out_stays_out() {
    let mut player = Player::new(telegram());
    player.sign_in();
    // Followed from its own page, all that is seen there counts as known.
    player.open("u100");
    player
        .telegram
        .world()
        .songs
        .push(song("u100", 60, "Just Now"));
    player.music.follow(&at("u100"), true);
    // More than one page of them, and nothing is fetched for the moment.
    let many = (100..170).map(|n| song("u100", n, &format!("New {n}")));
    player.telegram.world().songs.extend(many);
    let wait = Error::Said("FLOOD_WAIT_500".to_string());
    let faults = std::iter::repeat_n(("upload.getFile", wait), 3);
    player.telegram.world().faults.extend(faults);
    player.look_for_new();
    let queue = |s: &State| s.queue.iter().map(|d| d.title.clone()).collect::<Vec<_>>();
    let mut wanted = vec!["Just Now".to_string()];
    wanted.extend((100..170).map(|n| format!("New {n}")));
    assert_eq!(queue(player.music.state()), wanted, "the oldest first");

    let first = player.music.state().queue[0].key.clone();
    player.music.remove(&first);
    player.look_for_new();
    assert_eq!(queue(player.music.state()), wanted[1..]);
    player.music.clear();
    player.look_for_new();
    assert!(player.music.state().queue.is_empty());
}

#[test]
fn nothing_comes_by_itself_when_it_may_not() {
    let mut player = Player::new(telegram());
    player.sign_in();
    player.music.follow(&at("u100"), true);
    player.look_for_new();
    player.telegram.world().songs.push(song("u100", 31, "New"));

    // On a low battery nobody even asks.
    player.music.allow(true, true);
    let before = player.telegram.count("messages.search");
    std::thread::sleep(Duration::from_millis(100));
    player.music.tick(100);
    assert_eq!(player.telegram.count("messages.search"), before);
    assert!(player.music.state().queue.is_empty());

    // Ended on the phone, and somebody signs in who may be another: what is
    // there by then is not new.
    player.telegram.world().keys.clear();
    player.music.allow(true, false);
    player.until("ended", |s| account(s) == &Account::Ended);
    player.sign_in();
    player.look_for_new();
    assert_eq!(player.music.state().untold, 0);
    assert!(player.music.state().queue.is_empty());
    player
        .telegram
        .world()
        .songs
        .push(song("u100", 32, "Newer"));
    player.look_for_new();
    player.until("it goes on", |s| s.untold == 1);
    assert_eq!(player.music.state().last, "Newer");

    // Signed out here, it is forgotten.
    player.music.sign_out("telegram");
    player.sign_in();
    let place = player.music.state().place(&at("u100")).unwrap();
    assert_eq!(place.follows, Some(false));
}
