//! In which order a queue is played: as it stands, shuffled, over and over,
//! or one track over and over.
//!
//! The queue itself is not rearranged by shuffling. An [`Order`] holds the
//! places in it in the order they are to be played, so that turning shuffle
//! off goes back to the list as it was, from the track that is playing. Songs
//! put in by hand come first, as Up Next, and are left out of all that.

use std::sync::Arc;

use crate::catalog::TrackId;

/// What comes after a track. One at a time: they are steps of one button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlayMode {
    /// Down the list, and stop at its end.
    #[default]
    InOrder,
    /// In random order. When every track has had its turn they are mixed
    /// again, so it does not end.
    Shuffle,
    /// Down the list, and from the top again.
    Loop,
    /// The same track again. Next still goes on to the one after it.
    LoopOne,
}

impl PlayMode {
    /// What the button turns it into.
    pub fn after(self) -> PlayMode {
        match self {
            PlayMode::InOrder => PlayMode::Shuffle,
            PlayMode::Shuffle => PlayMode::Loop,
            PlayMode::Loop => PlayMode::LoopOne,
            PlayMode::LoopOne => PlayMode::InOrder,
        }
    }

    /// Its name on screen, and in the file it is remembered in.
    pub fn name(self) -> &'static str {
        match self {
            PlayMode::InOrder => "In Order",
            PlayMode::Shuffle => "Shuffle",
            PlayMode::Loop => "Loop",
            PlayMode::LoopOne => "Loop One",
        }
    }

    pub fn named(name: &str) -> Option<PlayMode> {
        [
            PlayMode::InOrder,
            PlayMode::Shuffle,
            PlayMode::Loop,
            PlayMode::LoopOne,
        ]
        .into_iter()
        .find(|mode| mode.name() == name.trim())
    }
}

/// A change to a queue. Its places are places in the order of playing, which
/// is what the listener sees.
///
/// Right after the song that is on come the songs put in by hand, Up Next,
/// and then the rest of what was started. Songs are only ever put into Up
/// Next; one can be moved into it or out of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    /// Puts tracks (with their length in ms) into Up Next, the first of them
    /// here: after the song that is on, and no further than the end of Up
    /// Next.
    Add {
        at: usize,
        tracks: Vec<(TrackId, u32)>,
    },
    /// Puts tracks after everything else, as if they had been started with it.
    Extend(Vec<(TrackId, u32)>),
    /// Takes one out. Not the one that is on.
    Remove(usize),
    /// Takes the track out at one place and puts it in where it is then at
    /// the other: in Up Next if `up`, otherwise before the song that is on
    /// or after Up Next. Not the one that is on.
    Move { from: usize, to: usize, up: bool },
    /// Takes everything out of Up Next.
    Clear,
}

/// What an [`Edit`] makes of a queue and its order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rearranged {
    /// For every place in the new queue, the place that track had in the old
    /// one. `None` is one that was added; those are in the order given.
    pub before: Vec<Option<usize>>,
    /// Places in the new queue, in playing order.
    pub order: Vec<usize>,
    /// Which of `order` is on, how many after it are Up Next, and whether
    /// the one on came from Up Next, as the edit was made.
    pub at: usize,
    pub next: usize,
    pub extra: bool,
}

/// Where playing goes on in a queue that was changed: places in the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoesOn {
    /// With the track that was on.
    Same(usize),
    /// That one was taken out: with the one that came after it.
    Next(usize),
    /// Nothing came after it: this one was before it.
    Before(usize),
}

impl GoesOn {
    pub fn place(self) -> usize {
        match self {
            GoesOn::Same(place) | GoesOn::Next(place) | GoesOn::Before(place) => place,
        }
    }
}

impl Rearranged {
    /// The new queue's tracks: those of `old`, and the ones `edit` adds.
    pub fn queue(&self, old: &[(TrackId, u32)], edit: &Edit) -> Vec<(TrackId, u32)> {
        let mut added = match edit {
            Edit::Add { tracks, .. } | Edit::Extend(tracks) => tracks.iter().copied(),
            _ => [].iter().copied(),
        };
        self.before
            .iter()
            .filter_map(|before| before.map_or_else(|| added.next(), |at| old.get(at).copied()))
            .collect()
    }

    /// Where the track at `place` in the old queue is now.
    pub fn now(&self, place: usize) -> Option<usize> {
        self.before.iter().position(|&before| before == Some(place))
    }

    /// Where playing goes on, if the track at `at` of `order` was on.
    /// `None` if nothing is left.
    pub fn goes_on(&self, order: &[usize], at: usize) -> Option<GoesOn> {
        let (before, rest) = order.split_at_checked(at)?;
        let (on, after) = rest.split_first()?;
        let there = |place: &usize| self.now(*place);
        if let Some(place) = there(on) {
            return Some(GoesOn::Same(place));
        }
        let next = after.iter().find_map(there).map(GoesOn::Next);
        next.or_else(|| before.iter().rev().find_map(there).map(GoesOn::Before))
    }
}

/// The order of playing taken apart: what was heard, what is on, Up Next,
/// and the rest of what was started.
#[derive(Debug, Clone)]
struct Parts {
    history: Vec<usize>,
    on: usize,
    /// The one on came from Up Next: it is heard once, and is not kept in
    /// what was heard when it is left for the next.
    extra: bool,
    up: Vec<usize>,
    rest: Vec<usize>,
}

impl Parts {
    fn len(&self) -> usize {
        self.history.len() + 1 + self.up.len() + self.rest.len()
    }

    /// Takes out the one at `at` of the order. Not the one that is on.
    fn take(&mut self, at: usize) -> Option<usize> {
        let h = self.history.len();
        let u = self.up.len();
        match at {
            _ if at >= self.len() => None,
            _ if at < h => Some(self.history.remove(at)),
            _ if at == h => None,
            _ if at <= h + u => Some(self.up.remove(at - h - 1)),
            _ => Some(self.rest.remove(at - h - 1 - u)),
        }
    }

    /// Puts `place` in at `at` of the order: into Up Next, or not.
    fn put(&mut self, at: usize, place: usize, up: bool) -> Option<()> {
        let h = self.history.len();
        if at <= h {
            return (!up).then(|| self.history.insert(at, place));
        }
        let k = at - h - 1;
        let u = self.up.len();
        if up {
            return (k <= u).then(|| self.up.insert(k, place));
        }
        let r = k.checked_sub(u)?;
        (r <= self.rest.len()).then(|| self.rest.insert(r, place))
    }

    fn order(&self) -> Vec<usize> {
        let mut order = self.history.clone();
        order.push(self.on);
        order.extend(&self.up);
        order.extend(&self.rest);
        order
    }
}

/// A queue's tracks in the order they are played, and which is on.
///
/// Right after the one that is on come those put in by hand (Up Next):
/// they are not shuffled, they are not gone round again, and each is heard
/// once. One of them that is left for the next is no longer in the order;
/// Previous puts it back at the head of Up Next.
#[derive(Debug, Clone)]
pub struct Order {
    mode: PlayMode,
    /// Places in the queue, in playing order. Not every place of the queue
    /// need be in it: those of Up Next that were heard are not.
    places: Arc<[usize]>,
    /// Which of `places` is on.
    at: usize,
    /// How many of `places` after it are Up Next.
    next: usize,
    /// The one that is on came from Up Next.
    extra: bool,
    random: u64,
}

impl Order {
    /// For an empty queue. The same `seed` shuffles the same way.
    pub fn new(seed: u64) -> Order {
        Order {
            mode: PlayMode::default(),
            places: Arc::default(),
            at: 0,
            next: 0,
            extra: false,
            // Never 0, which this generator would not leave.
            random: seed | 1,
        }
    }

    /// An order as somebody else said it is, to work out edits with.
    pub fn seen(
        mode: PlayMode,
        places: Arc<[usize]>,
        at: usize,
        next: usize,
        extra: bool,
    ) -> Order {
        let next = next.min(places.len().saturating_sub(at + 1));
        Order {
            mode,
            places,
            at,
            next,
            extra,
            random: 1,
        }
    }

    /// For a new queue of `len` tracks, the one at `start` first. The last
    /// `up` of them are Up Next, kept from the queue before.
    pub fn begin(&mut self, len: usize, start: usize, up: usize) {
        let started = len.saturating_sub(up);
        self.places = Arc::default();
        (self.at, self.next, self.extra) = (0, 0, false);
        if len == 0 {
            return;
        }
        let mut up: Vec<usize> = (started..len).collect();
        let parts = if started == 0 {
            Parts {
                history: Vec::new(),
                on: up.remove(0),
                extra: true,
                up,
                rest: Vec::new(),
            }
        } else {
            let start = start.min(started - 1);
            Parts {
                history: (0..start).collect(),
                on: start,
                extra: false,
                up,
                rest: (start + 1..started).collect(),
            }
        };
        self.set(parts);
        if self.mode == PlayMode::Shuffle {
            self.mix_the_others();
        }
    }

    /// For a queue of `len` tracks that was being played before: the one at
    /// `on` is on, `places` is the order it was played in, and `next` and
    /// `extra` say what of it is Up Next. If that is not an order of some of
    /// them with `on` in it, it begins as a new one.
    pub fn resume(&mut self, len: usize, on: usize, places: &[usize], next: usize, extra: bool) {
        let mut all = places.to_vec();
        all.sort_unstable();
        all.dedup();
        let whole = all.len() == places.len() && all.last().is_some_and(|&last| last < len);
        let at = places.iter().position(|&place| place == on);
        match at {
            Some(at) if whole && at + next < places.len() => {
                self.places = places.into();
                (self.at, self.next, self.extra) = (at, next, extra);
            }
            _ => self.begin(len, on, 0),
        }
    }

    pub fn mode(&self) -> PlayMode {
        self.mode
    }

    /// Changes what comes next. The track that is on stays on, and so does
    /// Up Next.
    pub fn set_mode(&mut self, mode: PlayMode) {
        let was = std::mem::replace(&mut self.mode, mode);
        if was == mode {
            return;
        }
        if mode == PlayMode::Shuffle {
            self.mix_the_others();
        } else if was == PlayMode::Shuffle {
            self.unmix();
        }
    }

    /// The place in the queue of the track that is on.
    pub fn index(&self) -> usize {
        self.places.get(self.at).copied().unwrap_or(0)
    }

    /// How far down the playing order it is.
    pub fn at(&self) -> usize {
        self.at
    }

    pub fn places(&self) -> &Arc<[usize]> {
        &self.places
    }

    /// How many after the one that is on were put in by hand.
    pub fn up_next(&self) -> usize {
        self.next
    }

    /// The one that is on was put in by hand.
    pub fn from_up_next(&self) -> bool {
        self.extra
    }

    /// The track has ended by itself: goes on to what follows it, which may
    /// be the same one. False if that was the last.
    pub fn go_on(&mut self) -> bool {
        match self.mode {
            PlayMode::LoopOne => !self.places.is_empty(),
            _ => self.skip(),
        }
    }

    /// Goes to the next track, as the Next key does: Up Next first. False
    /// if there is none.
    pub fn skip(&mut self) -> bool {
        let Some(mut parts) = self.parts() else {
            return false;
        };
        if !parts.up.is_empty() || !parts.rest.is_empty() {
            if !parts.extra {
                parts.history.push(parts.on);
            }
            parts.extra = !parts.up.is_empty();
            parts.on = if parts.extra {
                parts.up.remove(0)
            } else {
                parts.rest.remove(0)
            };
            self.set(parts);
            return true;
        }
        if self.mode == PlayMode::InOrder {
            return false;
        }
        // Another round, of what was started alone.
        let heard = parts.on;
        let mut all = parts.history;
        if !parts.extra {
            all.push(parts.on);
        }
        if all.is_empty() {
            return false;
        }
        if self.mode == PlayMode::Shuffle {
            // Not beginning with the one just heard.
            all.sort_unstable();
            self.mix(&mut all);
            if all[0] == heard {
                let last = all.len() - 1;
                all.swap(0, last);
            }
        }
        let on = all.remove(0);
        self.set(Parts {
            history: Vec::new(),
            on,
            extra: false,
            up: Vec::new(),
            rest: all,
        });
        true
    }

    /// Goes to the track before. One of Up Next that is left goes back to
    /// the head of it. False if there is none.
    pub fn back(&mut self) -> bool {
        let Some(mut parts) = self.parts() else {
            return false;
        };
        let Some(before) = parts.history.pop() else {
            let round = matches!(self.mode, PlayMode::Loop | PlayMode::LoopOne);
            let Some(last) = parts.rest.pop().filter(|_| round && !parts.extra) else {
                return false;
            };
            parts.history = std::iter::once(parts.on).chain(parts.rest).collect();
            parts.rest = Vec::new();
            parts.on = last;
            self.set(parts);
            return true;
        };
        if parts.extra {
            parts.up.insert(0, parts.on);
        } else {
            parts.rest.insert(0, parts.on);
        }
        parts.on = before;
        parts.extra = false;
        self.set(parts);
        true
    }

    /// Goes to the track at `place` in the queue, wherever it is in the
    /// order, which stays as it is; one of Up Next is taken out of it and
    /// played, and the rest of Up Next stays next. False if there is none.
    pub fn go_to(&mut self, place: usize) -> bool {
        let Some(mut parts) = self.parts() else {
            return false;
        };
        if place == parts.on {
            return true;
        }
        let left = (!parts.extra).then_some(parts.on);
        if let Some(k) = parts.up.iter().position(|&p| p == place) {
            parts.history.extend(left);
            parts.up.remove(k);
            parts.extra = true;
        } else if let Some(k) = parts.history.iter().position(|&p| p == place) {
            let mut after = parts.history.split_off(k + 1);
            parts.history.pop();
            after.extend(left);
            after.append(&mut parts.rest);
            parts.rest = after;
            parts.extra = false;
        } else if let Some(k) = parts.rest.iter().position(|&p| p == place) {
            parts.history.extend(left);
            parts.history.extend(parts.rest.drain(..k));
            parts.rest.remove(0);
            parts.extra = false;
        } else {
            return false;
        }
        parts.on = place;
        self.set(parts);
        true
    }

    /// What `edit` makes of a queue of `len` tracks played in this order.
    /// `None` if it names a place that is not there, or would take out or
    /// move the one that is on.
    ///
    /// Shuffled, a track that is moved is moved in the order alone, and the
    /// queue behind it stays the list it was; one that is added goes behind
    /// the same track in both. In order, the queue becomes the order. Places
    /// of the queue that are no longer in the order are left out.
    pub fn edited(&self, len: usize, edit: &Edit) -> Option<Rearranged> {
        let mut parts = self.parts()?;
        if parts.order().iter().any(|&place| place >= len) {
            return None;
        }
        // The added ones are numbered on from the old ones.
        match *edit {
            Edit::Add { at, ref tracks } => {
                let k = at.checked_sub(parts.history.len() + 1)?;
                if k > parts.up.len() {
                    return None;
                }
                parts.up.splice(k..k, len..len + tracks.len());
            }
            Edit::Extend(ref tracks) => parts.rest.extend(len..len + tracks.len()),
            Edit::Remove(at) => {
                parts.take(at)?;
            }
            Edit::Move { from, to, up } => {
                let moved = parts.take(from)?;
                parts.put(to, moved, up)?;
            }
            Edit::Clear => parts.up.clear(),
        }
        let order = parts.order();
        let queue = if self.mode == PlayMode::Shuffle {
            let mut kept = vec![false; len];
            for &place in order.iter().filter(|&&place| place < len) {
                kept[place] = true;
            }
            let mut queue: Vec<usize> = (0..len).filter(|&place| kept[place]).collect();
            for (at, &place) in order.iter().enumerate() {
                if place >= len {
                    let behind = at
                        .checked_sub(1)
                        .and_then(|before| queue.iter().position(|&q| q == order[before]));
                    queue.insert(behind.map_or(0, |b| b + 1), place);
                }
            }
            queue
        } else {
            order.clone()
        };
        let mut new_place = vec![0; len + queue.len()];
        for (at, &q) in queue.iter().enumerate() {
            new_place[q] = at;
        }
        Some(Rearranged {
            before: queue.iter().map(|&q| (q < len).then_some(q)).collect(),
            order: order.iter().map(|&q| new_place[q]).collect(),
            at: parts.history.len(),
            next: parts.up.len(),
            extra: parts.extra,
        })
    }

    /// The queue has been changed. The track that is on stays on, unless it
    /// was taken out.
    pub fn rearrange(&mut self, new: &Rearranged) -> Option<GoesOn> {
        let on = new.goes_on(&self.places, self.at);
        let at = new.at.min(new.order.len().saturating_sub(1));
        self.places = new.order.clone().into();
        (self.at, self.next, self.extra) = (at, 0, new.extra);
        self.next = new.next.min(self.places.len().saturating_sub(at + 1));
        // It was made from another track than the one on here, which has
        // moved on meanwhile.
        if let Some(place) = on.map(GoesOn::place)
            && place != self.index()
        {
            self.go_to(place);
        }
        on
    }

    /// There is a track after the one that is on, before any new round.
    pub fn has_next(&self) -> bool {
        self.at + 1 < self.places.len()
    }

    fn parts(&self) -> Option<Parts> {
        let &on = self.places.get(self.at)?;
        let up_end = (self.at + 1 + self.next).min(self.places.len());
        Some(Parts {
            history: self.places[..self.at].to_vec(),
            on,
            extra: self.extra,
            up: self.places[self.at + 1..up_end].to_vec(),
            rest: self.places[up_end..].to_vec(),
        })
    }

    /// Puts it together again. An order that is the same stays the same
    /// one, so that it can be told it did not change.
    fn set(&mut self, parts: Parts) {
        let order = parts.order();
        if *self.places != *order {
            self.places = order.into();
        }
        (self.at, self.next, self.extra) = (parts.history.len(), parts.up.len(), parts.extra);
    }

    /// The track that is on first, then Up Next, the rest after them in
    /// random order.
    fn mix_the_others(&mut self) {
        let Some(mut parts) = self.parts() else {
            return;
        };
        let mut others = std::mem::take(&mut parts.history);
        others.append(&mut parts.rest);
        others.sort_unstable();
        self.mix(&mut others);
        parts.rest = others;
        self.set(parts);
    }

    /// What was started back in the order of its list, from where it was.
    fn unmix(&mut self) {
        let Some(mut parts) = self.parts() else {
            return;
        };
        let heard = parts.history.last().copied();
        let mut started = std::mem::take(&mut parts.history);
        started.append(&mut parts.rest);
        if !parts.extra {
            started.push(parts.on);
        }
        started.sort_unstable();
        let (split, skip) = if parts.extra {
            let at = heard.and_then(|heard| started.iter().position(|&p| p == heard));
            (at.map_or(0, |at| at + 1), 0)
        } else {
            (started.iter().position(|&p| p == parts.on).unwrap_or(0), 1)
        };
        parts.rest = started.split_off(split).split_off(skip);
        parts.history = started;
        self.set(parts);
    }

    /// Fisher and Yates' shuffle.
    fn mix(&mut self, places: &mut [usize]) {
        for last in (1..places.len()).rev() {
            // xorshift64*: plenty for the order of some songs.
            self.random ^= self.random >> 12;
            self.random ^= self.random << 25;
            self.random ^= self.random >> 27;
            let drawn = self.random.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 32;
            places.swap(last, (drawn % (last as u64 + 1)) as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(mode: PlayMode, len: usize, start: usize) -> Order {
        let mut order = Order::new(7);
        order.set_mode(mode);
        order.begin(len, start, 0);
        order
    }

    #[test]
    fn the_button_goes_round_the_four() {
        let mut mode = PlayMode::InOrder;
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(mode.name());
            assert_eq!(PlayMode::named(mode.name()), Some(mode));
            mode = mode.after();
        }
        assert_eq!(seen, ["In Order", "Shuffle", "Loop", "Loop One"]);
        assert_eq!(mode, PlayMode::InOrder);
        assert_eq!(PlayMode::named("something else"), None);
    }

    /// A queue of letters, as it is played: `[x]` is on, `+` marks Up
    /// Next, `|` where what was started goes on. Tracks added are numbered.
    fn seen(queue: &str, order: &Order) -> String {
        let letter = |place: usize| {
            queue.as_bytes().get(place).map_or_else(
                || char::from(b'0' + (place - queue.len()) as u8),
                |&b| b as char,
            )
        };
        let mut out = String::new();
        for (at, &place) in order.places().iter().enumerate() {
            if at == order.at() {
                out.push('[');
                out.push(letter(place));
                out.push(']');
                continue;
            }
            let up = at > order.at() && at <= order.at() + order.up_next();
            if up {
                out.push('+');
            }
            if at == order.at() + order.up_next() + 1 && order.up_next() > 0 {
                out.push('|');
            }
            out.push(letter(place));
        }
        if order.from_up_next() {
            out.push('*');
        }
        out
    }

    /// Edits a queue of letters, which becomes the new one.
    fn edit(queue: &mut String, order: &mut Order, edit: Edit) -> Option<GoesOn> {
        let new = order.edited(queue.len(), &edit)?;
        let added = match &edit {
            Edit::Add { tracks, .. } | Edit::Extend(tracks) => tracks.len(),
            _ => 0,
        };
        let mut next_added = (0..added).map(|n| char::from(b'0' + n as u8));
        *queue = new
            .before
            .iter()
            .map(|before| {
                before.map_or_else(
                    || next_added.next().unwrap(),
                    |at| queue.as_bytes()[at] as char,
                )
            })
            .collect();
        order.rearrange(&new)
    }

    fn add(at: usize, n: usize) -> Edit {
        let tracks = (0..n as u32).map(|t| (t, 1_000)).collect();
        Edit::Add { at, tracks }
    }

    #[test]
    fn up_next_plays_before_the_rest_and_once() {
        let mut queue = "abcde".to_string();
        let mut order = order(PlayMode::InOrder, 5, 1);
        assert_eq!(seen(&queue, &order), "a[b]cde");
        // Added to the queue: at the end of Up Next.
        edit(&mut queue, &mut order, add(2, 2));
        assert_eq!(seen(&queue, &order), "a[b]+0+1|cde");
        edit(&mut queue, &mut order, add(4, 1));
        assert_eq!(
            (queue.as_str(), seen(&queue, &order).as_str()),
            ("ab010cde", "a[b]+0+1+0|cde")
        );
        // Played next: at its head.
        let mut queue = "abcde".to_string();
        let mut order = self::order(PlayMode::InOrder, 5, 1);
        edit(&mut queue, &mut order, add(2, 1));
        edit(&mut queue, &mut order, add(2, 1));
        assert_eq!(
            (queue.as_str(), seen(&queue, &order).as_str()),
            ("ab00cde", "a[b]+0+0|cde")
        );

        let mut queue = "abcde".to_string();
        let mut order = self::order(PlayMode::InOrder, 5, 1);
        edit(&mut queue, &mut order, add(2, 2));
        assert!(order.skip());
        assert_eq!(seen(&queue, &order), "ab[0]+1|cde*");
        assert!(order.skip());
        assert_eq!(
            seen(&queue, &order),
            "ab[1]cde*",
            "the first is heard and gone"
        );
        // Back: the one left goes back to the head of Up Next.
        assert!(order.back());
        assert_eq!(seen(&queue, &order), "a[b]+1|cde");
        assert!(order.skip() && order.skip());
        assert_eq!(seen(&queue, &order), "ab[c]de");
        assert!(order.back());
        assert_eq!(
            seen(&queue, &order),
            "a[b]cde",
            "nothing of Up Next is left"
        );
    }

    #[test]
    fn up_next_is_neither_shuffled_nor_gone_round_again() {
        let mut queue = "abcdefgh".to_string();
        let mut order = self::order(PlayMode::InOrder, 8, 2);
        edit(&mut queue, &mut order, add(3, 2));
        assert_eq!(seen(&queue, &order), "ab[c]+0+1|defgh");
        order.set_mode(PlayMode::Shuffle);
        let mixed = seen(&queue, &order);
        assert!(mixed.starts_with("[c]+0+1|"), "{mixed}");
        assert_ne!(&mixed[8..], "abdefgh");
        assert!(order.skip());
        order.set_mode(PlayMode::InOrder);
        assert_eq!(seen(&queue, &order), "abc[0]+1|defgh*", "where it was");
        order.set_mode(PlayMode::Loop);
        for _ in 0..6 {
            assert!(order.skip());
        }
        assert_eq!(seen(&queue, &order), "abcdefg[h]");
        assert!(order.skip());
        assert_eq!(
            seen(&queue, &order),
            "[a]bcdefgh",
            "round again without them"
        );

        // Loop, when the last one is of Up Next.
        let mut queue = "ab".to_string();
        let mut order = self::order(PlayMode::Loop, 2, 1);
        edit(&mut queue, &mut order, add(2, 1));
        assert!(order.skip());
        assert_eq!(seen(&queue, &order), "ab[0]*");
        assert!(order.skip());
        assert_eq!(seen(&queue, &order), "[a]b");
        // In order it rests on it.
        let mut order = self::order(PlayMode::InOrder, 2, 1);
        let mut queue = "ab".to_string();
        edit(&mut queue, &mut order, add(2, 1));
        assert!(order.skip() && !order.skip());
        assert_eq!(seen(&queue, &order), "ab[0]*");
    }

    #[test]
    fn a_new_queue_keeps_up_next() {
        let mut order = Order::new(7);
        order.begin(7, 2, 2);
        assert_eq!(seen("abcde01", &order), "ab[c]+0+1|de");
        order.set_mode(PlayMode::Shuffle);
        order.begin(7, 2, 2);
        assert!(seen("abcde01", &order).starts_with("[c]+0+1|"));
        // Nothing was started: Up Next alone.
        order.begin(2, 0, 2);
        assert_eq!(seen("01", &order), "[0]+1*");
    }

    #[test]
    fn a_queue_is_changed_as_it_is_seen() {
        let plain = |edit: Edit| {
            let mut queue = "abcdef".to_string();
            let mut order = order(PlayMode::InOrder, 6, 2);
            self::edit(&mut queue, &mut order, add(3, 2)).unwrap();
            self::edit(&mut queue, &mut order, edit)?;
            let shown = seen(&queue, &order);
            let list: String = order
                .places()
                .iter()
                .map(|&p| queue.as_bytes()[p] as char)
                .collect();
            assert_eq!(list, queue, "in order, the list is the order");
            Some(shown)
        };
        let some = |s: &str| Some(s.to_string());
        assert_eq!(plain(Edit::Remove(0)), some("b[c]+0+1|def"));
        assert_eq!(plain(Edit::Remove(4)), some("ab[c]+0|def"));
        assert_eq!(plain(Edit::Clear), some("ab[c]def"));
        let two = Edit::Extend(vec![(7, 1), (8, 1)]);
        assert_eq!(plain(two), some("ab[c]+0+1|def01"));
        assert_eq!(
            plain(Edit::Move {
                from: 4,
                to: 3,
                up: true
            }),
            some("ab[c]+1+0|def")
        );
        // Out of Up Next and into it.
        assert_eq!(
            plain(Edit::Move {
                from: 3,
                to: 7,
                up: false
            }),
            some("ab[c]+1|def0")
        );
        assert_eq!(
            plain(Edit::Move {
                from: 7,
                to: 3,
                up: true
            }),
            some("ab[c]+f+0+1|de")
        );
        assert_eq!(
            plain(Edit::Move {
                from: 0,
                to: 5,
                up: false
            }),
            some("b[c]+0+1|daef")
        );
        assert_eq!(
            plain(Edit::Move {
                from: 5,
                to: 1,
                up: false
            }),
            some("adb[c]+0+1|ef")
        );
        // Nothing that is not there, and not the one that is on.
        for wrong in [
            Edit::Remove(2),
            Edit::Remove(8),
            Edit::Move {
                from: 2,
                to: 4,
                up: true,
            },
            Edit::Move {
                from: 0,
                to: 3,
                up: false,
            },
            Edit::Move {
                from: 6,
                to: 1,
                up: true,
            },
            add(1, 1),
            add(6, 1),
        ] {
            assert_eq!(plain(wrong.clone()), None, "{wrong:?}");
        }

        // Shuffled, the list behind it stays what it was.
        let mut queue = "abcd".to_string();
        let mut order = Order::seen(PlayMode::Shuffle, [2, 0, 3, 1].into(), 0, 0, false);
        edit(&mut queue, &mut order, add(1, 1));
        assert_eq!(
            (queue.as_str(), seen(&queue, &order).as_str()),
            ("abc0d", "[c]+0|adb")
        );
        edit(
            &mut queue,
            &mut order,
            Edit::Move {
                from: 4,
                to: 0,
                up: false,
            },
        );
        assert_eq!(
            (queue.as_str(), seen(&queue, &order).as_str()),
            ("abc0d", "b[c]+0|ad")
        );
    }

    #[test]
    fn a_song_of_the_queue_is_gone_to() {
        let mut queue = "abcde".to_string();
        let mut order = order(PlayMode::InOrder, 5, 1);
        edit(&mut queue, &mut order, add(2, 3));
        assert_eq!(seen(&queue, &order), "a[b]+0+1+2|cde");
        assert!(order.go_to(3));
        assert_eq!(
            seen(&queue, &order),
            "ab[1]+0+2|cde*",
            "the rest of Up Next stays next"
        );
        assert!(order.go_to(6));
        assert_eq!(seen(&queue, &order), "abc[d]+0+2|e", "the one left is gone");
        assert!(order.go_to(0));
        assert_eq!(seen(&queue, &order), "[a]+0+2|bcde");
        assert!(order.go_to(0) && !order.go_to(9));
    }

    #[test]
    fn what_is_on_stays_on_through_every_change() {
        let mut queue = "abcde".to_string();
        let mut order = order(PlayMode::Shuffle, 5, 3);
        order.skip();
        let on = queue.as_bytes()[order.index()];
        let changes: [fn(usize) -> Edit; 6] = [
            |at| add(at + 1, 1),
            |at| Edit::Move {
                from: at + 1,
                to: at + 3,
                up: false,
            },
            |_| Edit::Remove(0),
            |at| add(at + 1, 2),
            |at| Edit::Move {
                from: at + 3,
                to: at + 1,
                up: true,
            },
            |_| Edit::Clear,
        ];
        for change in changes {
            let change = change(order.at());
            let len = order.places().len();
            let goes_on = edit(&mut queue, &mut order, change.clone());
            assert!(matches!(goes_on, Some(GoesOn::Same(_))), "{change:?}");
            assert_eq!(queue.as_bytes()[order.index()], on, "{change:?}");
            let mut all = order.places().to_vec();
            all.sort_unstable();
            assert!(all.into_iter().eq(0..queue.len()), "{change:?}");
            assert!(order.places().len() + 3 >= len);
        }

        // Made for a song that was left meanwhile: it is the one that the
        // edit is for, wherever that went.
        let mut here = self::order(PlayMode::InOrder, 4, 0);
        let mut queue = "abcd".to_string();
        edit(&mut queue, &mut here, add(1, 1));
        let there = here.clone();
        assert!(here.skip());
        let new = there
            .edited(
                queue.len(),
                &Edit::Move {
                    from: 3,
                    to: 2,
                    up: true,
                },
            )
            .unwrap();
        assert_eq!(here.rearrange(&new), Some(GoesOn::Same(1)));
        let queue = "a0cbd";
        assert_eq!(seen(queue, &here), "a[0]+c|bd*");

        // Taken out, the one after it is on; the last gives way to the one
        // before it.
        let gone = |len: usize, at: usize| {
            let all: Vec<usize> = (0..len).collect();
            let new = Rearranged {
                before: (0..len).filter(|&p| p != at).map(Some).collect(),
                order: (0..len - 1).collect(),
                at: 0,
                next: 0,
                extra: false,
            };
            new.goes_on(&all, at)
        };
        assert_eq!(gone(3, 1), Some(GoesOn::Next(1)));
        assert_eq!(gone(3, 2), Some(GoesOn::Before(1)));
        assert_eq!(gone(1, 0), None);
    }

    #[test]
    fn an_order_is_taken_up_where_it_was() {
        let mut first = order(PlayMode::Shuffle, 6, 4);
        first.skip();
        first.skip();
        let mut again = Order::new(99);
        again.set_mode(PlayMode::Shuffle);
        again.resume(6, first.index(), first.places(), 0, false);
        assert_eq!((again.at(), again.index()), (2, first.index()));
        assert_eq!(again.places(), first.places());
        // With Up Next, in order too.
        let mut plain = Order::new(3);
        plain.resume(7, 2, &[0, 1, 2, 5, 6, 3, 4], 2, false);
        assert_eq!(seen("abcde01", &plain), "ab[c]+0+1|de");
        // Not an order of some of them with that one in it: a new one.
        for spoilt in [&[][..], &[3, 1], &[0, 1, 2, 3, 4, 4], &[4, 9, 0, 1, 2, 3]] {
            again.resume(6, 4, spoilt, 0, false);
            assert_eq!((again.at(), again.index()), (0, 4), "{spoilt:?}");
            assert_eq!(again.places().len(), 6);
        }
        plain.resume(7, 2, &[0, 1, 2, 5, 6, 3, 4], 5, false);
        assert_eq!(seen("abcde01", &plain), "ab[c]de01", "Up Next past the end");
    }

    #[test]
    fn in_order_stops_at_the_end_and_loop_starts_again() {
        let mut plain = order(PlayMode::InOrder, 3, 1);
        assert!(plain.go_on());
        assert_eq!(plain.index(), 2);
        assert!(!plain.go_on() && !plain.skip());
        assert_eq!(plain.index(), 2, "it rests on the last");

        let mut looped = order(PlayMode::Loop, 3, 2);
        assert!(looped.go_on());
        assert_eq!(looped.index(), 0);
        assert!(looped.back());
        assert_eq!(looped.index(), 2, "and backwards");
    }

    #[test]
    fn loop_one_stays_until_next_is_pressed() {
        let mut one = order(PlayMode::LoopOne, 3, 1);
        for _ in 0..3 {
            assert!(one.go_on());
            assert_eq!(one.index(), 1);
        }
        assert!(one.skip());
        assert_eq!(one.index(), 2);
        assert!(one.go_on());
        assert_eq!(one.index(), 2);
        assert!(one.skip());
        assert_eq!(one.index(), 0);
    }

    #[test]
    fn shuffle_plays_every_track_once_before_any_again() {
        let mut shuffled = order(PlayMode::Shuffle, 20, 4);
        let mut last = None;
        for round in 0..30 {
            let mut heard = Vec::new();
            for _ in 0..20 {
                heard.push(shuffled.index());
                assert!(shuffled.go_on());
            }
            if round == 0 {
                assert_eq!(heard[0], 4, "the one chosen comes first");
            }
            assert_ne!(last, Some(heard[0]), "never the same twice running");
            last = heard.last().copied();
            let in_order = heard.is_sorted();
            heard.sort_unstable();
            assert_eq!(heard, (0..20).collect::<Vec<_>>());
            assert!(!in_order);
        }
    }

    #[test]
    fn turning_shuffle_on_and_off_keeps_the_track_and_the_list() {
        let mut order = order(PlayMode::InOrder, 9, 5);
        order.set_mode(PlayMode::Shuffle);
        assert_eq!((order.index(), order.at()), (5, 0));
        assert!(order.skip() && order.skip());
        let on = order.index();
        assert!(order.back() && order.skip());
        assert_eq!(order.index(), on, "back and forth is the same way");
        order.set_mode(PlayMode::Loop);
        assert_eq!((order.index(), order.at()), (on, on));
        assert!(order.places().is_sorted());
    }

    #[test]
    fn short_queues_are_no_trouble() {
        for mode in [
            PlayMode::InOrder,
            PlayMode::Shuffle,
            PlayMode::Loop,
            PlayMode::LoopOne,
        ] {
            let mut none = order(mode, 0, 0);
            assert!(!none.go_on() && !none.skip() && !none.back());
            assert!(none.edited(0, &Edit::Clear).is_none());
            let mut one = order(mode, 1, 0);
            assert!(!one.back());
            assert_eq!(one.go_on(), mode != PlayMode::InOrder);
            assert_eq!(one.index(), 0);
        }
    }
}
