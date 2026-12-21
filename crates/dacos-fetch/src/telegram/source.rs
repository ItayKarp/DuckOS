//! Telegram as the queue sees it: the bytes of a song, and its cover.

use std::collections::VecDeque;
use std::time::Duration;

use grammers_tl_types as tl;

use super::client::Client;
use super::line::Error;
use super::read::{self, Chats, Found};
use super::{NAME, trouble};
use crate::PIECE;
use crate::source::{Song, Source, Trouble};

/// So many pieces are on their way at a time: with one, a third of the time
/// is spent waiting, and four are no faster than two. Nor is a second
/// connection: Telegram closes one of them (measured on the player,
/// 2026-12-21).
const AHEAD: usize = 2;
/// Telegram slows downloads by asking for a few seconds' wait. Up to here it
/// is simply done.
const SHORT_WAIT_S: u32 = 10;
/// So often in one place, and it is not tried any further.
const MOST_HOLD_UPS: u32 = 3;
/// A cover is never larger than this.
const LARGEST_COVER: usize = 4 << 20;

pub struct Telegram {
    client: Client,
    /// The song that was asked for last, so that its cover does not have to
    /// be looked for.
    last: Option<Found>,
}

fn whole(from: tl::enums::upload::File) -> Result<Vec<u8>, Error> {
    match from {
        tl::enums::upload::File::File(file) => Ok(file.bytes),
        tl::enums::upload::File::CdnRedirect(_) => Err(Error::net("it is somewhere else")),
    }
}

impl Telegram {
    pub fn new(client: Client) -> Telegram {
        Telegram { client, last: None }
    }

    /// Looks a song up by its message. What Telegram says of a file is good
    /// for some hours only.
    fn find(&mut self, song: &Song) -> Result<Found, Trouble> {
        let (chat, message, file) = read::parts(&song.key.song).ok_or(Trouble::Gone)?;
        let id = vec![tl::types::InputMessageId { id: message }.into()];
        let home = self.client.home().map_err(|why| trouble(&why))?;
        let answer = if let Some(channel) = chat.strip_prefix('c') {
            let hash = self.client.session.hash(chat).ok_or(Trouble::Gone)?;
            let channel = tl::types::InputChannel {
                channel_id: channel.parse().map_err(|_| Trouble::Gone)?,
                access_hash: hash,
            };
            let request = tl::functions::channels::GetMessages {
                channel: channel.into(),
                id,
            };
            self.client.call(home, &request)
        } else {
            let request = tl::functions::messages::GetMessages { id };
            self.client.call(home, &request)
        };
        let answer = answer.map_err(|why| trouble(&why))?;
        let mut chats = Chats::default();
        let page = read::page(&self.client.session, answer, &mut chats);
        let mut songs = page.messages.iter().filter_map(|m| read::song(m, &chats));
        let found = songs.find(|f| f.document.id == file).ok_or(Trouble::Gone)?;
        if found.protected {
            return Err(Trouble::Protected);
        }
        if found.song.size != song.size {
            return Err(Trouble::Damaged);
        }
        self.last = Some(found.clone());
        Ok(found)
    }

    fn piece(found: &Found, picture: &str, offset: u64) -> tl::functions::upload::GetFile {
        let location = tl::types::InputDocumentFileLocation {
            id: found.document.id,
            access_hash: found.document.access_hash,
            file_reference: found.document.file_reference.clone(),
            thumb_size: picture.to_string(),
        };
        tl::functions::upload::GetFile {
            precise: false,
            cdn_supported: false,
            location: location.into(),
            offset: offset as i64,
            limit: PIECE as i32,
        }
    }

    /// Gives pieces from `*at` on, as long as all goes well, and moves it.
    fn go_on(
        &mut self,
        found: &Found,
        centre: i32,
        at: &mut u64,
        piece: &mut dyn FnMut(&[u8]) -> Result<(), Trouble>,
    ) -> Result<(), End> {
        const STEP: u64 = PIECE as u64;
        let size = found.song.size;
        let mut coming = VecDeque::new();
        // Telegram gives pieces from whole multiples of their length only.
        let mut next = *at / STEP * STEP;
        while *at < size {
            while next < size && coming.len() < AHEAD {
                let ticket = self.client.send(centre, &Self::piece(found, "", next))?;
                coming.push_back((next, ticket));
                next += STEP;
            }
            let (offset, ticket) = coming.pop_front().expect("one is on its way");
            let answer = self
                .client
                .wait::<tl::functions::upload::GetFile>(centre, ticket)?;
            let bytes = whole(answer)?;
            if bytes.len() as u64 != (size - offset).min(STEP) {
                return Err(End::Trouble(Trouble::Damaged));
            }
            piece(&bytes[(*at - offset) as usize..]).map_err(End::Trouble)?;
            *at = offset + bytes.len() as u64;
        }
        Ok(())
    }

    /// Telegram's own cover for a song, 600 pixels across.
    fn own_cover(&mut self, found: &Found) -> Result<Option<Vec<u8>>, Error> {
        let home = self.client.home()?;
        let centre = self.client.covers_at.unwrap_or(home);
        let document = tl::types::InputDocument {
            id: found.document.id,
            access_hash: found.document.access_hash,
            file_reference: found.document.file_reference.clone(),
        };
        let location = tl::types::InputWebFileAudioAlbumThumbLocation {
            small: false,
            document: Some(document.into()),
            title: None,
            performer: None,
        };
        let mut picture = Vec::new();
        loop {
            let request = tl::functions::upload::GetWebFile {
                location: location.clone().into(),
                offset: picture.len() as i32,
                limit: PIECE as i32,
            };
            let tl::enums::upload::WebFile::File(file) = self.client.call(centre, &request)?;
            picture.extend_from_slice(&file.bytes);
            if picture.len() >= file.size.max(0) as usize {
                return Ok((!picture.is_empty()).then_some(picture));
            }
            if file.bytes.is_empty() || picture.len() > LARGEST_COVER {
                return Ok(None);
            }
        }
    }
}

/// Why no more pieces came.
enum End {
    Error(Error),
    Trouble(Trouble),
}

impl From<Error> for End {
    fn from(why: Error) -> End {
        End::Error(why)
    }
}

impl Source for Telegram {
    fn name(&self) -> &str {
        NAME
    }

    fn fetch(
        &mut self,
        song: &Song,
        from: u64,
        piece: &mut dyn FnMut(&[u8]) -> Result<(), Trouble>,
    ) -> Result<(), Trouble> {
        let mut found = self.find(song)?;
        let mut centre = found.document.dc_id;
        let mut at = from;
        // How often it was held up without a step in between: a file may have
        // moved and its reference have run out as well.
        let (mut held_up, mut held_at) = (0, at);
        loop {
            let why = match self.go_on(&found, centre, &mut at, piece) {
                Ok(()) => return Ok(()),
                Err(End::Trouble(trouble)) => return Err(trouble),
                Err(End::Error(why)) => why,
            };
            if at > held_at {
                (held_up, held_at) = (0, at);
            }
            held_up += 1;
            if held_up > MOST_HOLD_UPS {
                return Err(trouble(&why));
            }
            if let Some(wait) = why.wait_s().filter(|&wait| wait <= SHORT_WAIT_S) {
                self.client.rest();
                std::thread::sleep(Duration::from_secs(wait.into()));
                continue;
            }
            if let Some(other) = why.elsewhere() {
                centre = other;
            } else if why.is("FILE_REFERENCE_") {
                found = self.find(song)?;
            } else if !matches!(why, Error::Net(_) | Error::NoKey) {
                return Err(trouble(&why));
            }
            // What else was on its way is of no use any more.
            self.client.rest();
        }
    }

    fn cover(&mut self, song: &Song, nth: usize) -> Result<Option<Vec<u8>>, Trouble> {
        let found = match self.last.take() {
            Some(found) if found.song.key == song.key => found,
            _ => self.find(song)?,
        };
        self.last = Some(found.clone());
        if nth == 0 {
            match self.own_cover(&found) {
                Ok(Some(picture)) => return Ok(Some(picture)),
                // That there is none is said in several ways.
                Ok(None) => {}
                Err(why @ Error::Said(_)) if why.wait_s().is_none() => {}
                Err(why) => return Err(trouble(&why)),
            }
        }
        if nth > 1 {
            return Ok(None);
        }
        let Some(name) = read::largest(&found.document) else {
            return Ok(None);
        };
        let request = Self::piece(&found, &name, 0);
        let mut answer = self.client.call(found.document.dc_id, &request);
        if let Some(centre) = answer.as_ref().err().and_then(Error::elsewhere) {
            answer = self.client.call(centre, &request);
        }
        match answer.and_then(whole) {
            Ok(picture) => Ok(Some(picture)),
            Err(why @ Error::Said(_)) if why.wait_s().is_none() => Ok(None),
            Err(why) => Err(trouble(&why)),
        }
    }

    fn rest(&mut self) {
        self.client.rest();
        self.last = None;
    }
}
