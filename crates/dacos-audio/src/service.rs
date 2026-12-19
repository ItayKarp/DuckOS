//! Playback on its own thread, steered by messages.
//!
//! The interface must never wait for the sound card, and the sound must not
//! wait for the interface. So decoding and writing happen on a thread of
//! their own; the owner sends it [`Request`]s and reads a [`Status`].
//!
//! This is the shape of `dacos audiod` in docs/software-architecture.md §8
//! with the process boundary left out: one thread where the design has a
//! reader, a decoder and an output thread, and a channel where it has a
//! socket.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime};

use crate::decode::Decoder;
use crate::engine::{End, Output};
use crate::volume::Volume;

/// Previous restarts the track when it is further in than this.
const RESTART_AFTER_MS: u32 = 3_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Replace the queue and play from `start`.
    Play {
        queue: Vec<PathBuf>,
        start: usize,
    },
    /// Pause, or carry on.
    Toggle,
    Next,
    Previous,
    /// This many steps louder (or, negative, quieter).
    Volume(i8),
    Quit,
}

/// One track's playing, once it is over.
#[derive(Debug, Clone, PartialEq)]
pub struct Played {
    /// Which `Play` request's queue it was played from: what
    /// [`Status::plays`] read while it played.
    pub play: u64,
    /// Its place in that queue.
    pub index: usize,
    pub path: PathBuf,
    /// When it started, by the wall clock.
    pub started: SystemTime,
    /// How much of it was heard. A track started again with Previous is one
    /// playing, heard for longer, so this can be more than its length.
    pub played_ms: u32,
    pub length_ms: u32,
    pub end: End,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status {
    /// Something is loaded (playing or paused).
    pub loaded: bool,
    pub playing: bool,
    pub index: usize,
    pub queue_len: usize,
    pub position_ms: u32,
    pub length_ms: u32,
    pub volume_step: u8,
    pub volume_ceiling: u8,
    /// Times the card ran dry.
    pub dropouts: u32,
    /// The last thing that went wrong, for showing.
    pub error: Option<String>,
    /// How many `Play` requests have been taken up. A reader that has just
    /// sent one can tell from this whether the rest describes it yet.
    pub plays: u64,
}

struct Shared {
    status: Status,
    played: Vec<Played>,
}

/// The handle the rest of the program holds.
pub struct Service {
    requests: Sender<Request>,
    shared: Arc<Mutex<Shared>>,
    thread: Option<JoinHandle<()>>,
}

impl Service {
    /// Starts the thread. `make_output` is run on it, the first time
    /// something is played, because a sound card's handles stay on the
    /// thread that opened them.
    pub fn spawn<F>(make_output: F, volume: Volume) -> Service
    where
        F: FnOnce() -> Result<Box<dyn Output>, String> + Send + 'static,
    {
        let (requests, inbox) = channel();
        let shared = Arc::new(Mutex::new(Shared {
            status: Status {
                volume_step: volume.step(),
                volume_ceiling: volume.ceiling(),
                ..Status::default()
            },
            played: Vec::new(),
        }));
        let for_thread = shared.clone();
        let thread = std::thread::Builder::new()
            .name("dacos-audio".into())
            .spawn(move || Worker::new(inbox, for_thread, volume).run(make_output))
            .ok();
        Service {
            requests,
            shared,
            thread,
        }
    }

    pub fn send(&self, request: Request) {
        // The thread only goes away at Quit; a send after that is nothing.
        let _ = self.requests.send(request);
    }

    /// Stops playing and waits for the thread to end. What was playing is
    /// then in [`Service::take_played`], ended as [`End::Stopped`].
    pub fn stop(&mut self) {
        self.send(Request::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    pub fn status(&self) -> Status {
        self.shared
            .lock()
            .map_or_else(|e| e.into_inner().status.clone(), |s| s.status.clone())
    }

    /// The tracks that have ended since the last call, oldest first.
    pub fn take_played(&self) -> Vec<Played> {
        match self.shared.lock() {
            Ok(mut shared) => std::mem::take(&mut shared.played),
            Err(_) => Vec::new(),
        }
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Worker {
    inbox: Receiver<Request>,
    shared: Arc<Mutex<Shared>>,
    volume: Volume,
    output: Option<Box<dyn Output>>,
    queue: Vec<PathBuf>,
    index: usize,
    decoder: Option<Decoder>,
    paused: bool,
    /// Frames of the current track sent to the card.
    frames: u64,
    /// When the current track was started.
    started: SystemTime,
    /// What was heard of it before it was started again with Previous.
    heard_before_ms: u32,
    rate: u32,
    channels: u16,
    length_ms: u32,
    error: Option<String>,
    plays: u64,
}

impl Worker {
    fn new(inbox: Receiver<Request>, shared: Arc<Mutex<Shared>>, volume: Volume) -> Worker {
        Worker {
            inbox,
            shared,
            volume,
            output: None,
            queue: Vec::new(),
            index: 0,
            decoder: None,
            paused: false,
            frames: 0,
            started: SystemTime::UNIX_EPOCH,
            heard_before_ms: 0,
            rate: 0,
            channels: 0,
            length_ms: 0,
            error: None,
            plays: 0,
        }
    }

    fn position_ms(&self) -> u32 {
        if self.rate == 0 {
            0
        } else {
            (self.frames * 1000 / u64::from(self.rate)) as u32
        }
    }

    fn publish(&self) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.status = Status {
                loaded: self.decoder.is_some(),
                playing: self.decoder.is_some() && !self.paused,
                index: self.index,
                queue_len: self.queue.len(),
                position_ms: self.position_ms(),
                length_ms: self.length_ms,
                volume_step: self.volume.step(),
                volume_ceiling: self.volume.ceiling(),
                dropouts: self.output.as_ref().map_or(0, |o| o.dropouts()),
                error: self.error.clone(),
                plays: self.plays,
            };
        }
    }

    /// Notes how the current track ended, if one is loaded.
    fn close(&mut self, end: End) {
        if self.decoder.take().is_some()
            && let Ok(mut shared) = self.shared.lock()
        {
            shared.played.push(Played {
                play: self.plays,
                index: self.index,
                path: self.queue[self.index].clone(),
                started: self.started,
                played_ms: self.heard_before_ms.saturating_add(self.position_ms()),
                length_ms: self.length_ms,
                end,
            });
        }
    }

    /// Loads the track at `self.index`, or the next one that can be played.
    /// Leaves nothing loaded if none can.
    fn open(&mut self) {
        self.frames = 0;
        self.paused = false;
        self.heard_before_ms = 0;
        while self.index < self.queue.len() {
            self.started = SystemTime::now();
            let path = self.queue[self.index].clone();
            let opened = Decoder::open(&path).and_then(|decoder| {
                let format = decoder.format();
                let output = self.output.as_mut().ok_or("no sound output")?;
                // The level first, every time: it cannot be read back.
                output.set_attenuation(self.volume.attenuation())?;
                output.start(format.rate, format.channels, format.wide())?;
                Ok(decoder)
            });
            match opened {
                Ok(decoder) => {
                    let format = decoder.format();
                    self.rate = format.rate;
                    self.channels = format.channels;
                    self.length_ms = format.seconds().map_or(0, |s| (s * 1000.0) as u32);
                    self.decoder = Some(decoder);
                    return;
                }
                Err(why) => {
                    self.error = Some(why.clone());
                    if let Ok(mut shared) = self.shared.lock() {
                        shared.played.push(Played {
                            play: self.plays,
                            index: self.index,
                            path,
                            started: self.started,
                            played_ms: 0,
                            length_ms: 0,
                            end: End::Failed(why),
                        });
                    }
                    self.index += 1;
                }
            }
        }
        // Ran off the end without finding anything playable.
        self.index = self.queue.len().saturating_sub(1);
    }

    /// Starts the current track again from its beginning. That is not
    /// leaving it: it stays one playing, with what was heard so far kept.
    fn restart(&mut self) {
        let (index, started, length_ms) = (self.index, self.started, self.length_ms);
        let heard = self.heard_before_ms.saturating_add(self.position_ms());
        self.decoder = None;
        self.open();
        if self.decoder.is_some() && self.index == index {
            self.started = started;
            self.heard_before_ms = heard;
        } else if let Ok(mut shared) = self.shared.lock() {
            // It would not open a second time (`open` has noted that): what
            // was heard of it the first time still counts.
            shared.played.push(Played {
                play: self.plays,
                index,
                path: self.queue[index].clone(),
                started,
                played_ms: heard,
                length_ms,
                end: End::Stopped,
            });
        }
    }

    /// Returns false when asked to quit.
    fn obey(&mut self, request: Request) -> bool {
        match request {
            Request::Quit => {
                if let Some(output) = self.output.as_mut() {
                    let _ = output.pause();
                }
                self.close(End::Stopped);
                return false;
            }
            Request::Play { queue, start } => {
                if let Some(output) = self.output.as_mut() {
                    let _ = output.pause();
                }
                // Before the count goes up: it belongs to the old queue.
                self.close(End::Replaced);
                self.index = start.min(queue.len().saturating_sub(1));
                self.queue = queue;
                self.error = None;
                self.plays += 1;
                self.open();
            }
            Request::Toggle => {
                if self.decoder.is_some()
                    && let Some(output) = self.output.as_mut()
                {
                    self.paused = !self.paused;
                    let _ = if self.paused {
                        output.pause()
                    } else {
                        output.resume()
                    };
                }
            }
            Request::Next => {
                if self.decoder.is_some() {
                    if let Some(output) = self.output.as_mut() {
                        let _ = output.pause();
                    }
                    self.close(End::Skipped);
                    if self.index + 1 < self.queue.len() {
                        self.index += 1;
                        self.open();
                    }
                }
            }
            Request::Previous => {
                if self.decoder.is_some() {
                    if let Some(output) = self.output.as_mut() {
                        let _ = output.pause();
                    }
                    let restart = self.position_ms() > RESTART_AFTER_MS || self.index == 0;
                    if restart {
                        self.restart();
                    } else {
                        self.close(End::Skipped);
                        self.index -= 1;
                        self.open();
                    }
                }
            }
            Request::Volume(steps) => {
                let mut changed = false;
                for _ in 0..steps.unsigned_abs() {
                    changed |= if steps > 0 {
                        self.volume.up()
                    } else {
                        self.volume.down()
                    };
                }
                if changed && let Some(output) = self.output.as_mut() {
                    let _ = output.set_attenuation(self.volume.attenuation());
                }
            }
        }
        true
    }

    fn run<F>(mut self, make_output: F)
    where
        F: FnOnce() -> Result<Box<dyn Output>, String>,
    {
        let mut make_output = Some(make_output);
        loop {
            // With nothing to play, sleep until asked for something.
            let idle = self.decoder.is_none() || self.paused;
            let request = if idle {
                match self.inbox.recv_timeout(Duration::from_millis(200)) {
                    Ok(request) => Some(request),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Some(Request::Quit),
                }
            } else {
                match self.inbox.try_recv() {
                    Ok(request) => Some(request),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => Some(Request::Quit),
                }
            };
            if let Some(request) = request {
                // The card is opened the first time something is to be played.
                if matches!(request, Request::Play { .. })
                    && self.output.is_none()
                    && let Some(make) = make_output.take()
                {
                    match make() {
                        Ok(output) => self.output = Some(output),
                        Err(why) => self.error = Some(why),
                    }
                }
                let carry_on = self.obey(request);
                self.publish();
                if !carry_on {
                    return;
                }
                continue;
            }
            if idle {
                continue;
            }

            // Playing: one block.
            let (Some(decoder), Some(output)) = (self.decoder.as_mut(), self.output.as_mut())
            else {
                continue;
            };
            let channels = usize::from(self.channels.max(1));
            let step = match decoder.next_block() {
                Ok(Some(samples)) => {
                    let frames = (samples.len() / channels) as u64;
                    output.write(samples).map(|()| Some(frames))
                }
                Ok(None) => Ok(None),
                Err(why) => Err(why),
            };
            match step {
                Ok(Some(frames)) => self.frames += frames,
                Ok(None) => {
                    // The end of the track: on to the next, or stop.
                    let last = self.index + 1 >= self.queue.len();
                    if last {
                        let _ = output.finish();
                    }
                    self.close(End::Finished);
                    if !last {
                        self.index += 1;
                        self.open();
                    }
                }
                Err(why) => {
                    self.error = Some(why.clone());
                    self.close(End::Failed(why));
                    if self.index + 1 < self.queue.len() {
                        self.index += 1;
                        self.open();
                    }
                }
            }
            self.publish();
        }
    }
}
