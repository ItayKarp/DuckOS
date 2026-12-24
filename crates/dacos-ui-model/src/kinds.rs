//! The kinds of music a mix can be of, as the listener reads them.

/// By number, from 1. **The numbers are in the listening log** (what the
/// listener said a song is), so a kind keeps its place, and a new one comes
/// last.
pub const KINDS: [&str; 16] = [
    "Metal",
    "Rock",
    "Indie",
    "Pop",
    "Electronic",
    "Downtempo",
    "Hip-Hop",
    "Jazz",
    "Brazilian",
    "Soul",
    "Blues",
    "Folk",
    "Classical",
    "World",
    "Reggae",
    "Israeli",
];

/// What DACOS makes of a song by itself.
pub const AUTOMATIC: &str = "Automatic";

/// The name of what was said, `None` being that DACOS is to go by itself.
pub fn said(kind: Option<u8>) -> &'static str {
    let name = kind.and_then(|kind| KINDS.get(usize::from(kind).checked_sub(1)?));
    name.copied().unwrap_or(AUTOMATIC)
}

/// The numbers in the order of the names, to be looked through.
pub fn by_name() -> Vec<u8> {
    let mut all: Vec<u8> = (1..=KINDS.len() as u8).collect();
    all.sort_by_key(|&kind| KINDS[usize::from(kind) - 1]);
    all
}

/// Whether `artist`, the name on a song, begins with `owner`, the name on its
/// album: "costa verde, mira lund" is a song of "costa verde", and "airbag"
/// none of "air". Both in the same case.
pub fn is_led_by(artist: &str, owner: &str) -> bool {
    let rest = artist.strip_prefix(owner).filter(|_| !owner.is_empty());
    rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
}
