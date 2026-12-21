//! What a source is to the queue, and what it says of a song.

use dacos_library::LibIndex;
use dacos_library::added::Added;
use dacos_library::normalize::strict;

/// Which song: the source, and the song's name there, which means something
/// to that source only and is good for as long as the song is there.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub source: String,
    pub song: String,
}

/// A song as its source describes it, before any of it is fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub key: Key,
    /// Empty where the source does not know.
    pub title: String,
    pub artist: String,
    /// 0 if unknown.
    pub seconds: u32,
    pub size: u64,
    /// What kind of file, as the ending of its name: "flac".
    pub kind: String,
}

/// Why a song is not here yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    // It goes on by itself after these.
    NoAnswer,
    /// The source asks to be left alone for so many seconds.
    Wait(u32),
    SignedOut,

    // After these it waits for the listener.
    /// So many megabytes are missing on the card.
    NoRoom(u64),
    Card,
    /// It is not at the source any more.
    Gone,
    /// The source asks for it not to be kept.
    Protected,
    /// DACOS does not play this kind.
    CannotPlay,
    /// It is shorter or longer than was said, or of another kind, or its
    /// tags cannot be read.
    Damaged,

    /// The listener took it from the queue. Never shown.
    Removed,
}

impl Trouble {
    /// It is for the source or the network to get over, and no fault of the
    /// song: everything else from there waits too.
    pub fn passes(&self) -> bool {
        use Trouble::*;
        matches!(self, NoAnswer | Wait(_) | SignedOut)
    }

    /// The word for it in the kept queue.
    pub(crate) fn word(&self) -> String {
        use Trouble::*;
        match self {
            NoRoom(megabytes) => return format!("no-room {megabytes}"),
            Card => "card",
            Gone => "gone",
            Protected => "protected",
            CannotPlay => "cannot-play",
            Damaged => "damaged",
            // Not kept: at the next start it is simply tried again.
            NoAnswer | Wait(_) | SignedOut | Removed => "",
        }
        .to_string()
    }

    pub(crate) fn from_word(word: &str) -> Option<Trouble> {
        use Trouble::*;
        if let Some(megabytes) = word.strip_prefix("no-room ") {
            return megabytes.parse().ok().map(NoRoom);
        }
        let all = [Card, Gone, Protected, CannotPlay, Damaged];
        all.into_iter().find(|t| t.word() == word)
    }
}

/// A place songs come from. It is used by the queue's thread alone, and may
/// take its time; without an answer for half a minute or so it says
/// [`Trouble::NoAnswer`].
pub trait Source: Send {
    /// Its name in the queue and in `added.tsv`: "telegram".
    fn name(&self) -> &str;

    /// Gives the bytes of a song from `from` on to `piece`, in order, at most
    /// [`PIECE`](crate::PIECE) at a time. Whatever `piece` says is wrong ends
    /// it, and is given back.
    fn fetch(
        &mut self,
        song: &Song,
        from: u64,
        piece: &mut dyn FnMut(&[u8]) -> Result<(), Trouble>,
    ) -> Result<(), Trouble>;

    /// The song's pictures at the source, the best first: `nth` counts from
    /// 0, and `None` says that there are no more.
    fn cover(&mut self, song: &Song, nth: usize) -> Result<Option<Vec<u8>>, Trouble>;

    /// Nothing is wanted of it for now: connections can go.
    fn rest(&mut self) {}
}

/// The song is there already, as far as can be told before it is fetched: it
/// came from the same place, or has the same title and artist and a length
/// within two seconds.
pub fn on_the_player(song: &Song, index: &LibIndex, added: &Added) -> bool {
    let there = |path: &str| index.tracks.iter().any(|t| !t.missing && t.path == path);
    let fetched = added.fetched(&song.key.source, &song.key.song);
    if fetched.is_some_and(|e| there(&e.path)) {
        return true;
    }
    let (title, artist) = (strict(&song.title), strict(&song.artist));
    !title.is_empty()
        && !artist.is_empty()
        && song.seconds > 0
        && index.tracks.iter().any(|t| {
            !t.missing
                && u32::from(t.duration_s).abs_diff(song.seconds) <= 2
                && strict(&t.title) == title
                && strict(&t.artist) == artist
        })
}
