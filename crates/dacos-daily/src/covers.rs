//! Album covers from the card, for the interface.
//!
//! A thread of its own finds, scales and keeps them ([`dacos_library::art`]),
//! so a slow card or a large picture never holds a frame up. What was asked
//! for last is made first: when a list is flicked past, the rows on screen
//! now matter and the ones gone by can wait.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

use dacos_library::art::{self, Source};
use dacos_library::{LibIndex, LibTrack};
use dacos_ui_model::Catalog;
use dacos_ui_model::catalog::AlbumId;
use dacos_ui_model::covers::{Cover, Covers, Sides, Size};

/// Where each album's picture is looked for, and what its kept copy is
/// called.
pub struct Sources {
    of: HashMap<AlbumId, (Source, String)>,
}

impl Sources {
    /// For every album in `catalog`. `music` is the folder the paths in the
    /// index start from.
    pub fn new(catalog: &Catalog, index: &LibIndex, music: &Path) -> Sources {
        let folder = |t: &LibTrack| t.path.rsplit_once('/').map_or("", |(f, _)| f).to_string();
        // A folder with tracks of several albums (everything in one heap)
        // has no picture that is any one album's.
        let mut albums_in: HashMap<String, HashSet<(String, String)>> = HashMap::new();
        for t in index.tracks.iter().filter(|t| !t.missing) {
            albums_in
                .entry(folder(t))
                .or_default()
                .insert(t.album_key());
        }
        let of = catalog
            .albums()
            .iter()
            .filter_map(|album| {
                let track = catalog.tracks_on(album.id).next()?;
                let track = index.track(track.id).filter(|t| !t.path.is_empty())?;
                let folder = folder(track);
                let own_folder = !folder.is_empty() && albums_in[&folder].len() == 1;
                let source = Source {
                    track: music.join(&track.path),
                    own_folder,
                };
                let key = if own_folder { &folder } else { &track.path };
                Some((album.id, (source, art::kept_name(key))))
            })
            .collect();
        Sources { of }
    }

    /// Deletes the kept covers in `folder` that belong to no album here any
    /// more. Nothing else in the folder is touched.
    pub fn tidy(&self, folder: &Path) -> usize {
        let used: HashSet<&str> = self.of.values().map(|(_, name)| name.as_str()).collect();
        let Ok(entries) = std::fs::read_dir(folder) else {
            return 0;
        };
        entries
            .flatten()
            .filter(|entry| {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                name.ends_with(".cover") && !used.contains(&*name)
            })
            .filter(|entry| std::fs::remove_file(entry.path()).is_ok())
            .count()
    }
}

/// The sources the thread works from, to be replaced when the library has
/// changed.
#[derive(Clone)]
pub struct SharedSources(Arc<Mutex<Sources>>);

impl SharedSources {
    pub fn replace(&self, sources: Sources) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = sources;
    }

    fn of(&self, album: AlbumId) -> Option<(Source, String)> {
        let sources = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        sources.of.get(&album).cloned()
    }
}

type Wish = (AlbumId, Size);

#[derive(Default)]
struct Wishes {
    /// The last one is made next.
    list: Vec<Wish>,
    closed: bool,
}

/// The covers of the music on a card.
pub struct CardCovers {
    sources: SharedSources,
    wishes: Arc<(Mutex<Wishes>, Condvar)>,
    ready: Receiver<(AlbumId, Size, Option<Cover>)>,
}

impl CardCovers {
    /// Starts the thread. Scaled covers are kept in the folder `keep`, if
    /// given. `begin` is run first on the new thread: the player uses it to
    /// put covers behind the music.
    pub fn start(
        sources: Sources,
        sides: Sides,
        keep: Option<PathBuf>,
        begin: impl FnOnce() + Send + 'static,
    ) -> CardCovers {
        let wishes = Arc::new((Mutex::new(Wishes::default()), Condvar::new()));
        let (send, ready) = channel();
        let shared = wishes.clone();
        let there = SharedSources(Arc::new(Mutex::new(sources)));
        let sources = there.clone();
        std::thread::spawn(move || {
            begin();
            if let Some(folder) = &keep {
                let sources = there.0.lock().unwrap_or_else(PoisonError::into_inner);
                sources.tidy(folder);
            }
            while let Some((album, size)) = next(&shared) {
                let cover = there.of(album).and_then(|(source, name)| {
                    let kept = keep.as_ref().map(|folder| folder.join(name));
                    let sides = art::Sides {
                        thumb: sides.thumb,
                        full: sides.full,
                    };
                    match art::cover(&source, sides, kept.as_deref()) {
                        Ok(scaled) => scaled.map(|s| Cover {
                            pixels: match size {
                                Size::Thumb => s.thumb,
                                Size::Full => s.full,
                            },
                        }),
                        Err(why) => {
                            println!("cover    {why}");
                            None
                        }
                    }
                });
                if send.send((album, size, cover)).is_err() {
                    break;
                }
            }
        });
        CardCovers {
            sources,
            wishes,
            ready,
        }
    }

    /// For whoever finds out that the library has changed.
    pub fn sources(&self) -> SharedSources {
        self.sources.clone()
    }
}

/// Waits for something to make. `None` when the interface is gone.
fn next((wishes, rung): &(Mutex<Wishes>, Condvar)) -> Option<Wish> {
    let mut wishes = wishes.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if wishes.closed {
            return None;
        }
        if let Some(wish) = wishes.list.pop() {
            return Some(wish);
        }
        wishes = rung.wait(wishes).unwrap_or_else(PoisonError::into_inner);
    }
}

impl Covers for CardCovers {
    fn ask(&mut self, album: AlbumId, size: Size) {
        let (wishes, rung) = &*self.wishes;
        let mut wishes = wishes.lock().unwrap_or_else(PoisonError::into_inner);
        // Asked for again: it moves to the front.
        wishes.list.retain(|w| *w != (album, size));
        wishes.list.push((album, size));
        rung.notify_one();
    }

    fn take(&mut self) -> Option<(AlbumId, Size, Option<Cover>)> {
        self.ready.try_recv().ok()
    }
}

impl Drop for CardCovers {
    fn drop(&mut self) {
        let (wishes, rung) = &*self.wishes;
        let mut wishes = wishes.lock().unwrap_or_else(PoisonError::into_inner);
        wishes.closed = true;
        rung.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn track(id: u32, album: &str, path: &str) -> LibTrack {
        LibTrack {
            id,
            artist: "Air".into(),
            album: album.into(),
            title: format!("Song {id}"),
            path: path.into(),
            ..LibTrack::default()
        }
    }

    fn sources(tracks: Vec<LibTrack>) -> (Catalog, Sources) {
        let index = LibIndex::new(tracks);
        let catalog = crate::catalog(&index, None, 0, 0);
        let sources = Sources::new(&catalog, &index, Path::new("/card"));
        (catalog, sources)
    }

    fn id(catalog: &Catalog, title: &str) -> AlbumId {
        catalog
            .albums()
            .iter()
            .find(|a| a.title == title)
            .unwrap()
            .id
    }

    #[test]
    fn an_album_is_looked_for_in_its_own_folder() {
        let (catalog, sources) = sources(vec![
            track(1, "Moon Safari", "Artists/Air/Moon Safari/01 - A.flac"),
            track(2, "Moon Safari", "Artists/Air/Moon Safari/02 - B.flac"),
            track(3, "Heap One", "Heap/one.flac"),
            track(4, "Heap Two", "Heap/two.flac"),
            track(5, "Loose", "loose.flac"),
        ]);
        let at = |title| &sources.of[&id(&catalog, title)];
        let (source, name) = at("Moon Safari");
        assert!(source.own_folder);
        assert!(source.track.starts_with("/card/Artists/Air/Moon Safari"));
        // Named after the folder: a song renamed in it changes nothing.
        assert_eq!(*name, art::kept_name("Artists/Air/Moon Safari"));
        for shared in ["Heap One", "Heap Two", "Loose"] {
            assert!(!at(shared).0.own_folder, "{shared}");
        }
        assert_ne!(at("Heap One").1, at("Heap Two").1);
    }

    #[test]
    fn only_covers_of_albums_that_are_gone_are_deleted() {
        let folder = std::env::temp_dir().join(format!("dacos-tidy-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (_, sources) = sources(vec![track(1, "Moon Safari", "Air/Moon Safari/1.flac")]);
        let used = art::kept_name("Air/Moon Safari");
        let gone = art::kept_name("Air/Talkie Walkie");
        for name in [used.as_str(), gone.as_str(), "notes.txt"] {
            std::fs::write(folder.join(name), b"x").unwrap();
        }
        assert_eq!(sources.tidy(&folder), 1);
        assert!(folder.join(used).exists() && folder.join("notes.txt").exists());
        assert!(!folder.join(gone).exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn every_question_gets_an_answer() {
        let (catalog, sources) = sources(vec![track(1, "Nowhere", "Air/Nowhere/1.flac")]);
        let album = id(&catalog, "Nowhere");
        let sides = Sides { thumb: 4, full: 8 };
        let mut covers = CardCovers::start(sources, sides, None, || ());
        covers.ask(album, Size::Thumb);
        covers.ask(album + 100, Size::Full);
        let mut answers = Vec::new();
        for _ in 0..500 {
            answers.extend(covers.take());
            if answers.len() == 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(answers.len(), 2);
        assert!(answers.iter().all(|(_, _, cover)| cover.is_none()));
    }

    #[test]
    fn a_cover_is_looked_for_where_the_library_now_says() {
        let folder = std::env::temp_dir().join(format!("dacos-shared-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("New")).unwrap();
        let picture = include_bytes!("../../dacos-library/tests/data/baseline.jpg");
        std::fs::write(folder.join("New/cover.jpg"), picture).unwrap();
        let index = |path| LibIndex::new(vec![track(1, "Moon Safari", path)]);
        let (before, after) = (index("Old/1.flac"), index("New/1.flac"));
        let catalog = crate::catalog(&before, None, 0, 0);
        let sides = Sides { thumb: 4, full: 8 };
        let sources = Sources::new(&catalog, &before, &folder);
        let mut covers = CardCovers::start(sources, sides, None, || ());
        let shared = covers.sources();
        let mut answer = || {
            covers.ask(id(&catalog, "Moon Safari"), Size::Thumb);
            for _ in 0..500 {
                if let Some((_, _, cover)) = covers.take() {
                    return cover;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("no answer");
        };
        assert!(answer().is_none());
        shared.replace(Sources::new(&catalog, &after, &folder));
        assert!(answer().is_some());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
