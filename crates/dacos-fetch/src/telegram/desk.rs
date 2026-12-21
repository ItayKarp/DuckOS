//! What the pages ask of Telegram, done on a thread of its own: signing in
//! and out, the chats that hold music, and the songs in them. What comes of
//! it is written on a [`Board`], where the interface looks.
//!
//! The listener goes from page to page faster than Telegram answers. What
//! was asked for carries a number, and an answer to an older one is dropped.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use dacos_library::added::Added;
use dacos_library::{LibIndex, art};
use dacos_ui_model::add_music::{
    Account, Ad, Fit, Looking, Open, Picture, Place, Refused, Secret, SignIn, Song as Offer,
    Source, Step,
};
use dacos_ui_model::covers::Cover;
use grammers_tl_types as tl;
use tl::enums::{InputPeer, MessagesFilter};
use tl::{Identifiable, RemoteCall};

use super::client::{Client, ask};
use super::line::{AuthKey, Error, Line};
use super::read::{self, Chats, Found, Kind, SAVED};
use crate::source::{Song, on_the_player};
use crate::{PLAYED, telegram::NAME};

/// Side of a list row's cover, in pixels.
const SIDE: usize = 36;
/// How many songs of a chat are asked for at a time, and how many of all
/// chats together.
const PAGE: i32 = 30;
const ALL_PAGE: i32 = 100;
/// The newest chats that were not in the search over all of them are looked
/// at one by one, so many at most.
const MOST_LOOKED_AT: usize = 40;
const BETWEEN_LOOKS: Duration = Duration::from_millis(80);
/// The list of chats is not made again if it is no older than this.
const FRESH: Duration = Duration::from_secs(60);
/// Telegram's rule for its ads.
const AD_KEPT: Duration = Duration::from_secs(5 * 60);
/// With nothing asked for so long, the connections are let go.
const REST_AFTER: Duration = Duration::from_secs(40);
/// The chats whose new songs are wanted are looked at this often.
const NEWS_EVERY: Duration = Duration::from_secs(3 * 60);
/// So many new songs of a chat at a time. If more came while the player was
/// off, these are the newest.
const MOST_NEW: usize = 200;
/// Nobody scans a code any more after this.
const SCAN_FOR: Duration = Duration::from_secs(10 * 60);
/// Where to begin, before it is known where the account is.
const FIRST: i32 = 2;

/// What the interface sees.
pub struct Board {
    /// Goes up with every change.
    pub version: u32,
    /// Which signing in this is, and which opening of a chat.
    pub turn: u32,
    pub opened: u32,
    pub source: Source,
    pub open: Option<Open>,
    /// The songs in `open`, as the queue wants them.
    pub offered: Vec<Song>,
    /// New songs of the chats that are followed, for the queue.
    pub arrived: Vec<Arrived>,
}

/// What came into a chat since the last time.
pub struct Arrived {
    pub chat: String,
    /// The newest message there that holds a song.
    pub newest: i32,
    /// The oldest first, and only those that can be had and played.
    pub songs: Vec<Song>,
}

pub type SharedBoard = Arc<Mutex<Board>>;

pub fn look_at(board: &SharedBoard) -> MutexGuard<'_, Board> {
    board.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Board {
    pub fn new(signed_in: bool) -> Board {
        Board {
            version: 0,
            turn: 0,
            opened: 0,
            source: Source {
                id: NAME.to_string(),
                name: "Telegram".to_string(),
                account: if signed_in {
                    Account::SignedIn
                } else {
                    Account::SignedOut
                },
                scan_in: "Settings, Devices, Link Desktop Device".to_string(),
                notice: "Not made by Telegram".to_string(),
                places: Vec::new(),
                looking: Looking::Done,
            },
            open: None,
            offered: Vec::new(),
            arrived: Vec::new(),
        }
    }

    pub fn changed(&mut self) {
        self.version = self.version.wrapping_add(1);
    }

    /// Nobody is signed in any more.
    pub fn close(&mut self, account: Account) {
        self.turn = self.turn.wrapping_add(1);
        self.opened = self.opened.wrapping_add(1);
        self.source.account = account;
        self.source.places.clear();
        self.source.looking = Looking::Done;
        self.open = None;
        self.offered.clear();
        self.arrived.clear();
        self.changed();
    }
}

/// What the interface asks for. Numbers are those of the board then.
pub enum Ask {
    Scan(u32),
    Phone(u32),
    /// The number, the code or the password.
    Answer(u32, String),
    /// Signing in was left.
    Stop,
    /// The session is closed already; Telegram has to be told.
    SignOut,
    Look,
    Open(u32, String),
    More(u32),
    /// The ad of the open chat was read.
    AdOpened(String),
    /// Whether there is a network, and whether songs may come by themselves
    /// besides.
    Allow(bool, bool),
    /// A chat is followed now: what is new is looked for at once.
    News,
}

/// How far signing in has got.
struct Signing {
    turn: u32,
    centre: i32,
    line: Option<Box<dyn Line>>,
    key: Option<AuthKey>,
    step: Step,
    /// While a code is shown: when it ends, and when nobody is waited for any
    /// longer.
    scan: Option<(Instant, Instant)>,
    phone: String,
    hash: String,
    /// The code went to the account's e-mail address.
    mail: bool,
}

impl Signing {
    fn new(turn: u32, step: Step) -> Signing {
        Signing {
            turn,
            centre: FIRST,
            line: None,
            key: None,
            step,
            scan: None,
            phone: String::new(),
            hash: String::new(),
            mail: false,
        }
    }

    fn go_to(&mut self, centre: i32) {
        self.centre = centre;
        self.line = None;
        self.key = None;
    }

    /// Asks on its own connection, which may have died while somebody was
    /// typing.
    fn ask<R: RemoteCall>(&mut self, client: &mut Client, request: &R) -> Result<R::Return, Error> {
        loop {
            let old = self.line.is_some();
            if !old {
                let line = client.open(self.centre, self.key)?;
                self.key = Some(line.key());
                self.line = Some(line);
            }
            let line = self.line.as_mut().expect("it was just opened");
            let answer = ask(line.as_mut(), request);
            if matches!(answer, Err(Error::Net(_) | Error::NoKey)) {
                self.line = None;
                if old {
                    continue;
                }
            }
            return answer;
        }
    }
}

/// A step of looking for the chats that hold music.
enum Look {
    /// The newest songs of all chats of a kind, from a place in them on, and
    /// how many pages after this one.
    All(Among, i32, InputPeer, i32, u32),
    /// Which chats there are besides those.
    Dialogs,
    Chat(String),
}

/// Asked for apart, one chat with a thousand songs does not hide all others.
#[derive(Clone, Copy, PartialEq)]
enum Among {
    People,
    Groups,
    Channels,
}

/// An ad and the name it goes by, or that there is none.
type KeptAd = Option<(Ad, Vec<u8>)>;

pub struct Desk {
    pub client: Client,
    pub board: SharedBoard,
    pub asks: Receiver<Ask>,
    /// The music folder and the library's index, to know what is there.
    pub music: PathBuf,
    pub index: PathBuf,
    signing: Option<Signing>,
    chats: Chats,
    /// The chats with music, and when the newest song came.
    places: BTreeMap<String, (i32, Place)>,
    todo: VecDeque<Look>,
    looked: Option<Instant>,
    ads: BTreeMap<String, (Instant, KeptAd)>,
    /// The oldest message of the open chat so far, and how many were seen.
    oldest: i32,
    seen: usize,
    /// When the connections are let go, if there are any.
    rest_at: Option<Instant>,
    /// Songs may come by themselves, and when they are looked for next.
    may_follow: bool,
    news_at: Instant,
    /// The chats that are still to be looked at this time.
    news: VecDeque<String>,
    /// The last look had no answer. That is logged once.
    news_failed: bool,
}

fn unix_now() -> i64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |d| d.as_secs() as i64)
}

/// The link that signs in whoever's phone scans it
/// (https://core.telegram.org/api/qr-login).
pub fn link(token: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut link = String::from("tg://login?token=");
    for three in token.chunks(3) {
        let at = |n: usize| u32::from(three.get(n).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for n in 0..=three.len() {
            link.push(LETTERS[(bits >> (18 - 6 * n) & 63) as usize] as char);
        }
    }
    link
}

fn latest(found: &Found) -> String {
    match found.song.artist.as_str() {
        "" => found.song.title.clone(),
        artist => format!("{} · {artist}", found.song.title),
    }
}

/// Whether a song can be had, and whether it is there already.
fn fit(found: &Found, index: &LibIndex, added: &Added) -> Fit {
    if found.protected {
        Fit::Protected
    } else if !PLAYED.contains(&found.song.kind.as_str()) {
        Fit::CannotPlay
    } else if on_the_player(&found.song, index, added) {
        Fit::OnPlayer
    } else {
        Fit::Fine
    }
}

/// A search for music; Telegram gives the newest first.
fn search(peer: InputPeer, before: i32, limit: i32) -> tl::functions::messages::Search {
    tl::functions::messages::Search {
        peer,
        q: String::new(),
        from_id: None,
        saved_peer_id: None,
        saved_reaction: None,
        top_msg_id: None,
        filter: MessagesFilter::InputMessagesFilterMusic,
        min_date: 0,
        max_date: 0,
        offset_id: before,
        add_offset: 0,
        limit,
        max_id: 0,
        min_id: 0,
        hash: 0,
    }
}

impl Desk {
    pub fn new(
        client: Client,
        board: SharedBoard,
        asks: Receiver<Ask>,
        music: PathBuf,
        index: PathBuf,
    ) -> Desk {
        Desk {
            client,
            board,
            asks,
            music,
            index,
            signing: None,
            chats: Chats::default(),
            places: BTreeMap::new(),
            todo: VecDeque::new(),
            looked: None,
            ads: BTreeMap::new(),
            oldest: 0,
            seen: 0,
            rest_at: None,
            may_follow: false,
            news_at: Instant::now(),
            news: VecDeque::new(),
            news_failed: false,
        }
    }

    /// Until the interface goes.
    pub fn work(mut self) {
        loop {
            let scanning = self.signing.as_ref().is_some_and(|s| s.scan.is_some());
            let busy = scanning || !self.todo.is_empty() || !self.news.is_empty();
            let asked = if busy {
                match self.asks.try_recv() {
                    Ok(asked) => Some(asked),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                let next = [self.rest_at, self.next_news()].into_iter().flatten().min();
                let asked = match next {
                    Some(at) => self
                        .asks
                        .recv_timeout(at.saturating_duration_since(Instant::now())),
                    None => self.asks.recv().map_err(|_| RecvTimeoutError::Disconnected),
                };
                match asked {
                    Ok(asked) => Some(asked),
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {
                        self.time_has_come();
                        continue;
                    }
                }
            };
            match asked {
                Some(asked) => self.answer(asked),
                None if scanning => self.wait_for_scan(),
                None if !self.todo.is_empty() => self.look_on(),
                None => self.news_of_one(),
            }
            self.rest_at = Some(Instant::now() + REST_AFTER);
        }
    }

    /// When new songs are looked for next, if they are to be.
    fn next_news(&self) -> Option<Instant> {
        let session = &self.client.session;
        let wanted = self.may_follow && session.home().is_some() && !session.followed().is_empty();
        wanted.then_some(self.news_at)
    }

    /// Nothing was asked until one of the two was due.
    fn time_has_come(&mut self) {
        let now = Instant::now();
        if self.rest_at.is_some_and(|at| at <= now) {
            self.rest_at = None;
            self.client.rest();
            if let Some(signing) = &mut self.signing {
                signing.line = None;
            }
        }
        if self.next_news().is_some_and(|at| at <= now) {
            self.news_at = now + NEWS_EVERY;
            self.news = self.client.session.followed().into();
        }
    }

    fn answer(&mut self, asked: Ask) {
        match asked {
            Ask::Scan(turn) => {
                self.signing = Some(Signing::new(turn, Step::Scan(None)));
                let end = Instant::now() + SCAN_FOR;
                self.new_code(end);
            }
            Ask::Phone(turn) => self.signing = Some(Signing::new(turn, Step::Phone)),
            Ask::Answer(turn, text) => {
                if self.signing.as_ref().is_some_and(|s| s.turn == turn) {
                    self.typed(&text);
                }
            }
            Ask::Stop => self.signing = None,
            Ask::SignOut => {
                self.forget();
                self.see_off();
            }
            Ask::Look => {
                // Whoever looks wants to see what is new, too.
                self.news_at = Instant::now();
                self.look();
            }
            Ask::Open(opened, place) => {
                (self.oldest, self.seen) = (0, 0);
                self.songs(opened, &place);
            }
            Ask::More(opened) => {
                let open = look_at(&self.board)
                    .open
                    .as_ref()
                    .map(|o| o.at.place.clone());
                if let Some(place) = open {
                    self.songs(opened, &place);
                }
            }
            Ask::AdOpened(place) => self.ad_opened(&place),
            Ask::Allow(online, may_follow) => {
                self.may_follow = may_follow;
                self.news_at = Instant::now();
                if !may_follow {
                    self.news.clear();
                }
                if online {
                    self.see_off();
                }
            }
            Ask::News => self.news_at = Instant::now(),
        }
    }

    /// Nothing is known of the account's chats any more.
    fn forget(&mut self) {
        self.client.rest();
        self.signing = None;
        self.chats = Chats::default();
        self.places.clear();
        self.todo.clear();
        self.looked = None;
        self.ads.clear();
        self.news.clear();
    }

    fn see_off(&mut self) {
        if self.client.session.leaving().is_none() {
            return;
        }
        match self.client.see_off() {
            Ok(()) => println!("  telegram: signed out"),
            // It is tried again when there is a network, or at the next
            // start.
            Err(why) => println!("  telegram: signed out here, and not there yet: {why:?}"),
        }
    }

    /// What an error means that is not about what was asked.
    fn trouble(&mut self, why: &Error) {
        match why {
            Error::SignedOut => {
                // The interface is told by the session.
                self.forget();
            }
            Error::Net(why) | Error::Said(why) => println!("  telegram: {why}"),
            Error::NoKey => {}
        }
    }

    // Signing in.

    /// Shows how far it is, unless it was left meanwhile.
    fn show(&self, refused: Option<Refused>) {
        let Some(signing) = &self.signing else {
            return;
        };
        let mut board = look_at(&self.board);
        if board.turn == signing.turn {
            board.source.account = Account::SigningIn(SignIn {
                step: signing.step.clone(),
                busy: false,
                refused,
            });
            board.changed();
        }
    }

    /// A code that is good for half a minute.
    fn new_code(&mut self, end: Instant) {
        let request = tl::functions::auth::ExportLoginToken {
            api_id: self.client.api.id,
            api_hash: self.client.api.hash.clone(),
            except_ids: Vec::new(),
        };
        let Some(signing) = &mut self.signing else {
            return;
        };
        let mut answer = signing.ask(&mut self.client, &request);
        loop {
            use tl::enums::auth::LoginToken;
            match answer {
                Ok(LoginToken::Token(token)) => {
                    let left = i64::from(token.expires) - unix_now();
                    // The player's clock may be wrong.
                    let left = Duration::from_secs(left.clamp(10, 30) as u64);
                    signing.scan = Some((Instant::now() + left, end));
                    signing.step = Step::Scan(Some(Secret(link(&token.token))));
                    self.show(None);
                    return;
                }
                Ok(LoginToken::MigrateTo(there)) => {
                    signing.go_to(there.dc_id);
                    let request = tl::functions::auth::ImportLoginToken { token: there.token };
                    answer = signing.ask(&mut self.client, &request);
                }
                Ok(LoginToken::Success(_)) => return self.enter(),
                Err(why) if why.is("SESSION_PASSWORD_NEEDED") => {
                    signing.scan = None;
                    signing.step = Step::Password;
                    self.show(None);
                    return;
                }
                Err(why) => {
                    signing.scan = None;
                    signing.step = Step::Scan(None);
                    self.trouble(&why);
                    self.show(Some(refusal(&why, Refused::NoAnswer)));
                    return;
                }
            }
        }
    }

    /// A moment of waiting for the phone.
    fn wait_for_scan(&mut self) {
        let Some(signing) = &mut self.signing else {
            return;
        };
        let Some((until, end)) = signing.scan else {
            return;
        };
        let left = look_at(&self.board).turn != signing.turn;
        if left {
            self.signing = None;
            return;
        }
        let now = Instant::now();
        if now > end {
            signing.scan = None;
            signing.step = Step::Scan(None);
            self.show(Some(Refused::NoAnswer));
            return;
        }
        let heard = match &mut signing.line {
            Some(line) => line.listen().map(|()| line.news()),
            None => Err(Error::NoKey),
        };
        // Telegram says updateLoginToken once it was scanned.
        let word = tl::types::UpdateLoginToken::CONSTRUCTOR_ID.to_le_bytes();
        let scanned = |news: &Vec<Vec<u8>>| {
            let mut words = news.iter().flat_map(|n| n.as_chunks::<4>().0);
            words.any(|w| *w == word)
        };
        match heard {
            Ok(news) if !scanned(&news) && now < until => {}
            Ok(_) => self.new_code(end),
            Err(_) => {
                signing.line = None;
                self.new_code(end);
            }
        }
    }

    fn typed(&mut self, text: &str) {
        let Some(signing) = &mut self.signing else {
            return;
        };
        match signing.step {
            Step::Phone => {
                let digits: String = text.chars().filter(char::is_ascii_digit).collect();
                signing.phone = format!("+{digits}");
                self.send_code();
            }
            Step::Code => self.check_code(text),
            Step::Password => self.check_password(text),
            Step::Scan(_) => {}
        }
    }

    fn refuse(&mut self, why: &Error) {
        self.trouble(why);
        self.show(Some(refusal(why, Refused::Wrong)));
    }

    fn send_code(&mut self) {
        let Some(signing) = &mut self.signing else {
            return;
        };
        let request = tl::functions::auth::SendCode {
            phone_number: signing.phone.clone(),
            api_id: self.client.api.id,
            api_hash: self.client.api.hash.clone(),
            settings: tl::types::CodeSettings {
                allow_flashcall: false,
                current_number: false,
                allow_app_hash: false,
                allow_missed_call: false,
                allow_firebase: false,
                unknown_number: false,
                logout_tokens: None,
                token: None,
                app_sandbox: None,
            }
            .into(),
        };
        let mut answer = signing.ask(&mut self.client, &request);
        if let Some(centre) = answer.as_ref().err().and_then(Error::elsewhere) {
            // The account is at another data centre.
            signing.go_to(centre);
            answer = signing.ask(&mut self.client, &request);
        }
        use tl::enums::auth::{SentCode, SentCodeType};
        match answer {
            Ok(SentCode::Code(sent)) => {
                signing.hash = sent.phone_code_hash;
                signing.mail = matches!(sent.r#type, SentCodeType::EmailCode(_));
                signing.step = Step::Code;
                self.show(None);
            }
            Ok(SentCode::Success(_)) => self.enter(),
            Ok(SentCode::PaymentRequired(_)) => self.show(Some(Refused::Wrong)),
            Err(why) => self.refuse(&why),
        }
    }

    fn check_code(&mut self, text: &str) {
        let Some(signing) = &mut self.signing else {
            return;
        };
        let code = text.trim().to_string();
        let mail = signing.mail.then(|| {
            let code = tl::types::EmailVerificationCode { code: code.clone() };
            code.into()
        });
        let request = tl::functions::auth::SignIn {
            phone_number: signing.phone.clone(),
            phone_code_hash: signing.hash.clone(),
            phone_code: mail.is_none().then_some(code),
            email_verification: mail,
        };
        use tl::enums::auth::Authorization;
        match signing.ask(&mut self.client, &request) {
            Ok(Authorization::Authorization(_)) => self.enter(),
            Ok(Authorization::SignUpRequired(_)) => {
                // There is no account with this number, and none is made.
                signing.step = Step::Phone;
                self.show(Some(Refused::Wrong));
            }
            Err(why) if why.is("SESSION_PASSWORD_NEEDED") => {
                signing.step = Step::Password;
                self.show(None);
            }
            Err(why) if why.is("PHONE_CODE_EXPIRED") => {
                signing.step = Step::Phone;
                self.show(None);
            }
            Err(why) => self.refuse(&why),
        }
    }

    /// The two-step password. It is not sent: what is sent only proves that
    /// it is known (https://core.telegram.org/api/srp).
    fn check_password(&mut self, text: &str) {
        let Some(signing) = &mut self.signing else {
            return;
        };
        let client = &mut self.client;
        let get = tl::functions::account::GetPassword {};
        let answer = signing.ask(client, &get).and_then(|password| {
            let tl::enums::account::Password::Password(password) = password;
            let proof = prove(password, text)?;
            signing.ask(
                client,
                &tl::functions::auth::CheckPassword { password: proof },
            )
        });
        match answer {
            Ok(_) => self.enter(),
            Err(why) => self.refuse(&why),
        }
    }

    /// The account is signed in to.
    fn enter(&mut self) {
        let Some(signing) = self.signing.take() else {
            return;
        };
        let (Some(line), Some(key)) = (signing.line, signing.key) else {
            return;
        };
        self.forget();
        self.client.session.sign_in(signing.centre, key);
        let left = {
            let mut board = look_at(&self.board);
            let left = board.turn != signing.turn;
            if !left {
                board.source.account = Account::SignedIn;
                board.source.looking = Looking::Now;
                board.changed();
            }
            left
        };
        if left {
            // The page was left in the same moment.
            self.client.session.leave();
            self.see_off();
            return;
        }
        println!("  telegram: signed in");
        self.client.take_over(signing.centre, line);
        self.look();
    }

    // The chats.

    fn look(&mut self) {
        let fresh = self.looked.is_some_and(|at| at.elapsed() < FRESH);
        if self.todo.is_empty() && !fresh {
            let all = |among, pages| Look::All(among, 0, InputPeer::Empty, 0, pages);
            self.todo = VecDeque::from([
                all(Among::People, 1),
                all(Among::Groups, 0),
                all(Among::Channels, 0),
                Look::Dialogs,
            ]);
        }
        self.show_places(None);
    }

    fn show_places(&self, no_answer: Option<Looking>) {
        let mut places: Vec<&(i32, Place)> = self.places.values().collect();
        places.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
        let session = &self.client.session;
        let places = places.into_iter().map(|(_, place)| Place {
            pinned: session.is_pinned(&place.id),
            follows: Some(session.follows(&place.id).is_some()),
            ..place.clone()
        });
        let places = places.collect();
        let looking = no_answer.unwrap_or(if self.todo.is_empty() {
            Looking::Done
        } else {
            Looking::Now
        });
        let mut board = look_at(&self.board);
        if board.source.account == Account::SignedIn {
            board.source.places = places;
            board.source.looking = looking;
            board.changed();
        }
    }

    fn found_in(&mut self, found: &Found) {
        let Some(chat) = self.chats.known.get(&found.chat) else {
            return;
        };
        let place = Place {
            id: chat.id.clone(),
            name: chat.name.clone(),
            latest: latest(found),
            pinned: false,
            follows: Some(false),
        };
        let there = self.places.get(&chat.id);
        if there.is_none_or(|(date, _)| *date <= found.date) {
            self.places.insert(chat.id.clone(), (found.date, place));
        }
    }

    /// Does the next step of looking for chats.
    fn look_on(&mut self) {
        let Some(step) = self.todo.pop_front() else {
            return;
        };
        let done = self.client.home().and_then(|home| match step {
            Look::All(among, rate, peer, before, pages) => {
                self.look_at_all(home, among, rate, peer, before, pages)
            }
            Look::Dialogs => self.look_at_dialogs(home),
            Look::Chat(chat) => self.look_at_one(home, &chat),
        });
        let mut no_answer = None;
        if let Err(why) = done {
            self.todo.clear();
            self.trouble(&why);
            if why == Error::SignedOut {
                return;
            }
            // Those that were found are of use all the same.
            no_answer = matches!(why, Error::Net(_) | Error::NoKey).then_some(Looking::NoAnswer);
        } else if self.todo.is_empty() {
            self.looked = Some(Instant::now());
        }
        self.show_places(no_answer);
    }

    fn look_at_all(
        &mut self,
        home: i32,
        among: Among,
        rate: i32,
        peer: InputPeer,
        before: i32,
        pages: u32,
    ) -> Result<(), Error> {
        let request = tl::functions::messages::SearchGlobal {
            broadcasts_only: among == Among::Channels,
            groups_only: among == Among::Groups,
            users_only: among == Among::People,
            folder_id: None,
            community: None,
            q: String::new(),
            filter: MessagesFilter::InputMessagesFilterMusic,
            min_date: 0,
            max_date: 0,
            offset_rate: rate,
            offset_peer: peer,
            offset_id: before,
            limit: ALL_PAGE,
        };
        let answer = self.client.call(home, &request)?;
        let page = read::page(&self.client.session, answer, &mut self.chats);
        let found = page
            .messages
            .iter()
            .filter_map(|m| read::song(m, &self.chats));
        let found: Vec<Found> = found.collect();
        for song in &found {
            self.found_in(song);
        }
        if let Some(last) = found.last().filter(|_| pages > 0 && page.rate != 0)
            && let Some(peer) = read::peer(&self.client.session, &last.chat)
        {
            let next = Look::All(among, page.rate, peer, last.message, pages - 1);
            self.todo.push_front(next);
        }
        Ok(())
    }

    fn look_at_dialogs(&mut self, home: i32) -> Result<(), Error> {
        let request = tl::functions::messages::GetDialogs {
            exclude_pinned: false,
            folder_id: None,
            offset_date: 0,
            offset_id: 0,
            offset_peer: InputPeer::Empty,
            limit: ALL_PAGE,
            hash: 0,
        };
        use tl::enums::messages::Dialogs;
        let (dialogs, users, chats) = match self.client.call(home, &request)? {
            Dialogs::Dialogs(d) => (d.dialogs, d.users, d.chats),
            Dialogs::Slice(d) => (d.dialogs, d.users, d.chats),
            Dialogs::NotModified(_) => return Ok(()),
        };
        self.chats.learn(&self.client.session, users, chats);
        let mut others = vec![SAVED.to_string()];
        for dialog in &dialogs {
            if let tl::enums::Dialog::Dialog(dialog) = dialog {
                others.push(self.chats.id_of(&dialog.peer));
            }
        }
        others.dedup();
        others.retain(|id| !self.places.contains_key(id));
        // Where songs are most likely first.
        let kind = |id: &String| self.chats.known.get(id).map(|chat| chat.kind);
        others.sort_by_key(|id| match kind(id) {
            Some(Kind::Saved) => 0,
            Some(Kind::Bot) => 1,
            _ => 2,
        });
        others.truncate(MOST_LOOKED_AT);
        self.todo.extend(others.into_iter().map(Look::Chat));
        Ok(())
    }

    fn look_at_one(&mut self, home: i32, chat: &str) -> Result<(), Error> {
        let Some(peer) = read::peer(&self.client.session, chat) else {
            return Ok(());
        };
        std::thread::sleep(BETWEEN_LOOKS);
        let answer = match self.client.call(home, &search(peer, 0, 1)) {
            // One that may not be looked into.
            Err(why @ Error::Said(_)) if why.wait_s().is_none() => return Ok(()),
            answer => answer?,
        };
        let page = read::page(&self.client.session, answer, &mut self.chats);
        let first = page.messages.first();
        if let Some(found) = first.and_then(|m| read::song(m, &self.chats)) {
            self.found_in(&found);
        }
        Ok(())
    }

    // What is new in those that are followed.

    fn news_of_one(&mut self) {
        let Some(chat) = self.news.pop_front() else {
            return;
        };
        let done = self.new_songs(&chat);
        let failed = done.is_err();
        if let Err(why) = done {
            // The others would fare no better.
            self.news.clear();
            if let Some(seconds) = why.wait_s() {
                let wait = Duration::from_secs(seconds.into());
                self.news_at = Instant::now() + wait.max(NEWS_EVERY);
            }
            if !self.news_failed || why == Error::SignedOut {
                self.trouble(&why);
            }
        }
        self.news_failed = failed;
    }

    /// Puts on the board what came into a chat since the last time.
    fn new_songs(&mut self, chat: &str) -> Result<(), Error> {
        let session = self.client.session.clone();
        let (Some(seen), Some(peer)) = (session.follows(chat), read::peer(&session, chat)) else {
            return Ok(());
        };
        let home = self.client.home()?;
        let (mut newest, mut before) = (seen, 0);
        let mut all: Vec<Found> = Vec::new();
        loop {
            let limit = if seen == 0 { 1 } else { PAGE };
            let request = tl::functions::messages::Search {
                min_id: seen,
                ..search(peer.clone(), before, limit)
            };
            let answer = match self.client.call(home, &request) {
                // One that may not be looked into any more.
                Err(why @ Error::Said(_)) if why.wait_s().is_none() => return Ok(()),
                answer => answer?,
            };
            let page = read::page(&session, answer, &mut self.chats);
            let ids = page.messages.iter().map(tl::enums::Message::id);
            let new: Vec<i32> = ids.filter(|&id| id > seen).collect();
            newest = new.iter().copied().fold(newest, i32::max);
            if seen == 0 {
                // What was there before is not new. Nothing at all counts as
                // seen up to the first message.
                session.saw(chat, newest.max(1));
                return Ok(());
            }
            let found = page
                .messages
                .iter()
                .filter_map(|m| read::song(m, &self.chats));
            all.extend(found.filter(|found| found.message > seen));
            before = new.last().copied().unwrap_or(0);
            if new.len() < PAGE as usize || all.len() >= MOST_NEW {
                break;
            }
        }
        if newest == seen {
            return Ok(());
        }
        if self.looked.is_some()
            && let Some(first) = all.first()
        {
            self.found_in(first);
            self.show_places(None);
        }
        let index = LibIndex::read(&self.index).unwrap_or_default();
        let added = Added::of(&self.music);
        let fine = |found: &Found| fit(found, &index, &added) == Fit::Fine;
        let songs: Vec<Song> = all
            .into_iter()
            .rev()
            .filter(fine)
            .map(|found| found.song)
            .collect();
        println!("  telegram: new songs in a chat: {}", songs.len());
        let mut board = look_at(&self.board);
        // Not after a sign-out in the meantime.
        if session.follows(chat).is_some() {
            board.arrived.push(Arrived {
                chat: chat.to_string(),
                newest,
                songs,
            });
            board.changed();
        }
        Ok(())
    }

    // The songs in one.

    fn songs(&mut self, opened: u32, place: &str) {
        if look_at(&self.board).opened != opened {
            return;
        }
        let done = self.next_songs(place);
        let first = self.seen == 0 || done.is_err();
        if let Err(why) = &done {
            self.trouble(why);
        }
        let mut board = look_at(&self.board);
        if board.opened != opened {
            return;
        }
        let Board { open, offered, .. } = &mut *board;
        let Some(open) = open.as_mut() else {
            return;
        };
        match done {
            Ok(page) => {
                if let Some(ad) = page.ad {
                    open.ad = Some(ad);
                }
                for (offer, song) in page.songs {
                    // One that came in meanwhile moves the others on.
                    if !offered.iter().any(|there| there.key == song.key) {
                        open.songs.push(offer);
                        offered.push(song);
                    }
                }
                open.looking = page.looking;
            }
            Err(Error::Said(_)) if first => open.looking = Looking::Done,
            Err(_) => open.looking = Looking::NoAnswer,
        }
        board.changed();
    }

    fn next_songs(&mut self, place: &str) -> Result<Songs, Error> {
        let home = self.client.home()?;
        let Some(peer) = read::peer(&self.client.session, place) else {
            return Err(Error::Said("a chat that is not known".to_string()));
        };
        let request = search(peer.clone(), self.oldest, PAGE);
        let answer = self.client.call(home, &request)?;
        let page = read::page(&self.client.session, answer, &mut self.chats);
        let ad = if self.seen == 0 {
            self.ad(home, place, peer)
        } else {
            None
        };
        self.seen += page.messages.len();
        let last = page.messages.last().map(tl::enums::Message::id);
        self.oldest = last.unwrap_or(self.oldest);
        let more = last.is_some() && self.seen < page.count;

        let index = LibIndex::read(&self.index).unwrap_or_default();
        let added = Added::of(&self.music);
        let found = page
            .messages
            .iter()
            .filter_map(|m| read::song(m, &self.chats));
        let songs = found.map(|found| {
            let fit = fit(&found, &index, &added);
            let picture = read::tiny(&found.document);
            let picture = picture.and_then(|jpeg| art::small(&jpeg, SIDE).ok());
            let offer = Offer {
                id: found.song.key.song.clone(),
                title: found.song.title.clone(),
                artist: found.song.artist.clone(),
                bytes: found.song.size,
                kind: found.song.kind.clone(),
                fit,
                picture: picture.map(|pixels| Picture(Arc::new(Cover { pixels }))),
            };
            (offer, found.song)
        });
        Ok(Songs {
            songs: songs.collect(),
            looking: if more { Looking::More } else { Looking::Done },
            ad,
        })
    }

    /// The ad that Telegram wants shown with a channel or a chat with a bot
    /// (https://core.telegram.org/api/sponsored-messages).
    fn ad(&mut self, home: i32, place: &str, peer: InputPeer) -> Option<Ad> {
        let kind = self.chats.known.get(place)?.kind;
        if !matches!(kind, Kind::Bot | Kind::Channel) {
            return None;
        }
        let kept = self.ads.get(place);
        if let Some((_, ad)) = kept.filter(|(at, _)| at.elapsed() < AD_KEPT) {
            return ad.as_ref().map(|(ad, _)| ad.clone());
        }
        let request = tl::functions::messages::GetSponsoredMessages { peer, msg_id: None };
        use tl::enums::messages::SponsoredMessages;
        let answer = match self.client.call(home, &request) {
            Ok(SponsoredMessages::Messages(all)) => all.messages.into_iter().next(),
            Ok(SponsoredMessages::Empty) => None,
            Err(why) => {
                self.trouble(&why);
                return None;
            }
        };
        let ad = answer.map(|ad| {
            let tl::enums::SponsoredMessage::Message(ad) = ad;
            let label = match kind {
                _ if ad.recommended => "Recommended",
                Kind::Bot => "Ad",
                _ => "Sponsored",
            };
            let shown = Ad {
                label: label.to_string(),
                title: ad.title,
                text: ad.message,
                link: ad.url,
            };
            (shown, ad.random_id)
        });
        let shown = ad.as_ref().map(|(ad, _)| ad.clone());
        self.ads.insert(place.to_string(), (Instant::now(), ad));
        shown
    }

    /// The whole of an ad was on the screen, and its link with it.
    fn ad_opened(&mut self, place: &str) {
        let Some((_, Some((_, id)))) = self.ads.get(place) else {
            return;
        };
        let id = id.clone();
        let view = tl::functions::messages::ViewSponsoredMessage {
            random_id: id.clone(),
        };
        let click = tl::functions::messages::ClickSponsoredMessage {
            media: false,
            fullscreen: false,
            random_id: id,
        };
        let told = self.client.home().and_then(|home| {
            self.client.call(home, &view)?;
            self.client.call(home, &click)
        });
        if let Err(why) = told {
            self.trouble(&why);
        }
    }
}

struct Songs {
    songs: Vec<(Offer, Song)>,
    looking: Looking,
    ad: Option<Ad>,
}

fn refusal(why: &Error, otherwise: Refused) -> Refused {
    if let Some(seconds) = why.wait_s() {
        return Refused::TooMany(seconds.div_ceil(60).max(1));
    }
    match why {
        Error::Said(word) if word.contains("FLOOD") => Refused::TooMany(60),
        Error::Said(_) => otherwise,
        _ => Refused::NoAnswer,
    }
}

/// What proves that the password is known.
fn prove(
    asked: tl::types::account::Password,
    text: &str,
) -> Result<tl::enums::InputCheckPasswordSrp, Error> {
    use tl::enums::PasswordKdfAlgo::Sha256Sha256Pbkdf2Hmacsha512iter100000Sha256ModPow as Known;
    let Some(Known(how)) = asked.current_algo else {
        return Err(Error::net("a kind of password that is not known"));
    };
    // The numbers all apps use. With others the password could be given
    // away, so nothing is said to them.
    if how.p != include_bytes!("prime.bin") || how.g != 3 {
        return Err(Error::net("the password's numbers are not the known ones"));
    }
    let mut secret = vec![0u8; 256];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut secret))
        .map_err(Error::net)?;
    let (m1, a) = grammers_crypto::two_factor_auth::calculate_2fa(
        &how.salt1,
        &how.salt2,
        &how.p,
        &how.g,
        asked.srp_b.unwrap_or_default(),
        secret,
        text,
    );
    let proof = tl::types::InputCheckPasswordSrp {
        srp_id: asked.srp_id.unwrap_or(0),
        a: a.to_vec(),
        m1: m1.to_vec(),
    };
    Ok(proof.into())
}
