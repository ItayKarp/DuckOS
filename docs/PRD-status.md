# DACOS: Status Tracker

| | |
|---|---|
| **What this is** | The living record of what is built, what is not, and what is planned. The [PRD](PRD.md) says what DACOS should be; this file says where it actually stands. |
| **Last updated** | 2026-12-18 |
| **Code state described** | commit `fc77698` on `main`, plus the simulator change this update is committed with |
| **Tests** | 167 passing, 1 ignored (a timing run), 0 failing |
| **Runs on the player?** | **No.** Nothing here has touched the TempoTec Variations V1 yet. |

---

## 0. How to keep this file current

This file is only useful if it is true. The rules:

1. **Update it in the same change as the work.** Any change that builds, finishes, breaks or re-plans something updates the matching rows here before it is committed.
2. **Update the header:** the date, the commit the file describes (the commit *before* the one that carries the update is fine; say which), and the test totals from `cargo test`.
3. **Add a line to the change log** (§14) for every commit that changes status.
4. **Never mark something Done without evidence.** Evidence is a named test, a measurement, or a run the owner did. "It compiles" is not evidence.
5. **"Done" means done on the Mac** unless the row says "on the device". Device verification is tracked separately (§10) because it is the larger unknown.
6. **When the design changes, change the design doc too.** This file tracks status; [PRD.md](PRD.md), [software-architecture.md](software-architecture.md), [recommendation-engine.md](recommendation-engine.md) and [hardware.md](hardware.md) hold the design.
7. **Do not delete rows.** A dropped requirement is marked Dropped with the reason.

### Status words

| Status | Meaning |
|---|---|
| **Done** | Built and covered by automated tests on the Mac. |
| **Partial** | Some of it is built. The row says exactly what is and is not. |
| **Model only** | The logic exists in the simulator or a fake, with nothing real behind it yet. |
| **Not started** | No code. |
| **Waiting** | Cannot move until the owner does something or something external arrives. |
| **Dropped** | No longer planned. |

---

## 1. At a glance

| Area | Status | In one line |
|---|---|---|
| Research and design docs | Done | Report and four design docs for the 2025 Variations V1; the original custom-hardware design is archived. |
| Event log format | Done | Frozen as version 1, guarded by a byte-for-byte test. |
| Recommender v0 (tags + history) | Done on synthetic data | Scores, album clustering, three-pool mixes. Never run on real listening. Not connected to the UI or to a scheduler. |
| Library scanner and index | Done on generated files | Stable ids across rescans, moves and missing files. Never run on a real collection. |
| History import (4 sources) | Done on synthetic exports | Spotify, ListenBrainz, Last.fm, Music.app. Never run on a real export. |
| Replay harness and report | Done on synthetic data | Compares mixes with four baselines; checks valuation; reports mix structure. |
| UI screens and simulator | Partial | Home, lists, Now Playing, mini player, status bar, slide transitions. Shows invented music, not the recommender's output. No Queue or Discover screen. |
| Button input | Mostly done | Mapping and short / long / repeat detection. No double press, no remapping. |
| Audio analysis (embeddings, styles) | Not started | Needed for sound-based similarity and style names. |
| Discovery | Not started | Only the event kinds are reserved in the log format. |
| Anything on the device | Not started | No backup, no toolchain test, no audio, no framebuffer host. |
| Bluetooth, Wi-Fi, own system image | Not started | Late stages. |

**Lines of Rust:** about 13,000 across eight crates, plus 729 lines of Slint.

---

## 2. What exists, crate by crate

### 2.1 `dacos-events`: the event log

| | |
|---|---|
| **Status** | Done |
| **Tests** | 10 unit |
| **Size** | 769 lines |

**Built**
- A 16-byte record and a 16-byte file header (`DCEV`, version 1, record size).
- One log for plays and feedback: finished, skipped, replaced, stopped, failed, scrobbled; like, unlike, hide/unhide track, hide/unhide artist, not-for-this-mix; discover save, dismiss, get, acquired.
- Per play: track id, start time, seconds listened, track duration, context (mix, album, artist, search, shuffle, playlist, discover, radio, folder, queue), experiment variant (0–15), output route, daypart, weekend, clock-untrusted, imported, user-started, context id.
- A streaming reader (64 KB chunks), an in-memory writer, and a file log that appends with one write per record and cuts off a record torn by a power cut.
- Forward compatibility: unknown kinds and contexts are preserved; a later version may append fields and old readers skip them.

**Evidence:** `golden_bytes_are_frozen` pins the exact bytes; `every_field_round_trips` covers all 256 kind values; a file test simulates a power cut.

**Not built:** nothing writes real events yet (there is no audio engine). Only tests and the history importer write logs.

### 2.2 `dacos-rec`: the recommender (v0)

| | |
|---|---|
| **Status** | Done on synthetic data |
| **Tests** | 47 unit, 15 end-to-end, 1 doc test, 1 ignored timing run |
| **Size** | 4,209 lines, no dependencies beyond `std` and `dacos-events` |

**Built**
- **Rewards** (`reward.rs`): each play becomes positive, negative or neutral. Completed (≥ 80% or ≥ 240 s), partial, early skip. Skip weights by context: flick (< 2 s), streak (3 skips in 60 s), replaced, shuffle. Passive plays (auto-advance in a mix, radio, shuffle) and imported plays count half. Scrobbles count for activation only. The classifier streams the log with a five-play window.
- **Scores** (`scores.rs`): activation (power-law sum, d = 0.5) and valuation (Beta model with priors flowing artist → album → track, 180-day half-life, like bonus). Hidden tracks and artists, "not for this mix" with a 90-day expiry, intentional-only activation, last-play time. One pass over the whole log.
- **Similarity** (`similarity.rs`): tag-only. Tracks: same album 1.0, same artist 0.8, shared genre 0.3, same decade 0.1. Albums: 0.6 genre cosine + 0.3 same artist + 0.1 closeness in years. Behind a trait so audio similarity can replace it.
- **Clustering** (`cluster.rs`): top 600 albums by activation; mass-weighted average-linkage agglomerative clustering; cut chosen by separation with 3–6 clusters; clusters under 8% of activation dissolved into their nearest; slot numbers kept by trying every placement; daily re-assignment with a hysteresis margin.
- **Mix building** (`mix.rs`): kernel-density taste over 60 seeds per cluster; each track assigned to one cluster (ties shared out by track id); a similarity floor against the nearest seed; separate shortlists of 1,500 heard and 1,500 unheard; pools Familiar / Rediscover / Unheard / Filler with quotas 27 / 10 / 13 of 50 and a 15% Unheard floor; Thompson sampling; date-seeded Gumbel noise; diversity penalty; artist cap 7, album cap 2; shortfalls made up from known music first (album cap doubled) before extra unheard; valuation gate; 24-hour rest and 72-hour half score; recent-overlap cap; reason per pick; ordering with three anchors, Unheard spread evenly, artists four apart.
- **Daily entry point** (`daily.rs`): cold start ("Library Mixes") below 30 positive plays; weekly re-clustering, or early when 25% of activation is in unseen albums; returns the cluster state to carry to the next day.
- **Deterministic randomness** (`rng.rs`): SplitMix64 seeded by day, slot and track; Gumbel, normal, gamma, beta.

**Evidence:** end-to-end tests on synthetic libraries check: three tastes get three mixes; every hard rule; determinism per day and variety across days; slot and taste stability over a week; feedback (hide track, hide artist, not-for-this-mix); resting just-played tracks; the recent-overlap cap; cold start; thin tastes; tied tracks; tiny and empty libraries.

**Measured on the Mac only:** 50,000 tracks and 365,000 events: scoring about 44 ms, clustering plus six mixes about 224 ms (release build).

**Not built (v0 gaps)**
- Not connected to anything: no scheduler runs it daily, the `dacos rec` applet is a stub, cluster state and mixes are not saved to files, and the UI does not show its output.
- No mix names (they need style labels from audio analysis).
- Calibration on sub-styles; co-play; the neighbour prior for never-played tracks; the cap of 2 mix appearances in 7 days per track; the 90-minute passive-listening guard; the "listening days" fallback for an untrusted clock (such plays get a nominal age of 30 days); time-of-day tables; the recently-added bonus; switching from Library Mixes to personal mixes one cluster at a time.
- Sequencing by tempo, energy and key (needs audio features).

### 2.3 `dacos-library`: library index and scanner

| | |
|---|---|
| **Status** | Done on generated files |
| **Tests** | 13 unit, 9 scan tests |
| **Size** | 1,507 lines; depends on `lofty` for tags |

**Built**
- **Library index** (`libindex.rs`): a tab-separated file, one line per track: id, artist, album artist, album, title, disc, track, duration, year, genres, ISRC, MusicBrainz recording id, path, size, mtime, missing flag. A `next_id` line so ids are never reused. Written atomically. Converts to the recommender's library (two spellings of an artist or genre become one; missing tracks are hidden).
- **Scanner** (`scan.rs`): walks a folder in name order, skips hidden files and folders and symbolic links, reads only files whose size or modification time changed. A known path keeps its id; a file at a new path whose tags match a vanished track takes over its id; a vanished track is kept as missing and gets its id back if the file returns; `forget_missing` drops it.
- **Tag reading** (`tags.rs`): artist, album artist, album, title, disc, track, duration, year (from several date fields), genres (split on `;`), ISRC, MusicBrainz recording id. Untagged files take their title from the file name and "Unknown Artist". 15 file extensions.
- **Name normalisation** (`normalize.rs`): strict (case, accents, punctuation) and loose (edition notes, "feat."), plus edit-distance similarity.

**Evidence:** scan tests cover first scan, unchanged rescan, retagging, moving, missing and returning files, forgotten ids, untagged and broken files, duplicate recordings, empty and absent folders.

**Not built**
- Never run on a real collection. Test files were tagged by the same library that reads them, so other programs' tagging habits are untested.
- Album art (embedded or folder), and scaling it to the panel.
- A browsable database with search (SQLite was planned for the player).
- Running on the player against the microSD.

### 2.4 `dacos-sync`: the Mac companion

| | |
|---|---|
| **Status** | Five commands done on synthetic data; two not started |
| **Tests** | 34 unit, 3 end-to-end (they run the real binary) |
| **Size** | 3,920 lines; depends on `serde`, `serde_json`, `plist` |

| Command | Status | What it does |
|---|---|---|
| `scan` | Done | Runs the scanner and prints what changed and how well the collection is tagged. Refuses to write over a stand-in library. |
| `library-from-history` | Done | Builds a stand-in library from the plays themselves, for use before any music files exist. |
| `import` | Done | Matches plays to library tracks (identifier → exact → loose → fuzzy), writes an event log, reports the match rate per source and the most-played unmatched artists, and can write unmatched plays ("ghosts") to a file. |
| `replay` | Done | For weekly dates over a year: fits on the past, builds mixes, compares with the next 7 days against Activation only, Most recent, Top played and Random; reports valuation calibration and mix structure; can write JSON. |
| `report` | Done | Skip rates, weighted skip rates and listening time by context, output route and experiment variant; feedback counts. |
| `analyze` | Not started | Audio embeddings, style labels, DSP features, sidecar files. |
| `discover` | Not started | Candidate pool from ListenBrainz and MusicBrainz. |

**History parsers:** Spotify extended streaming history and the short account-data format; ListenBrainz JSON Lines or JSON array; Last.fm CSV with or without a header; Music.app `Library.xml` (one play per count, or `--spread-play-counts`).

**Not built**
- Never run on a real export. The Last.fm, ListenBrainz and Music.app parsers follow the formats as documented.
- Spotify exports carry no ISRC, so Spotify plays match by name only; no Web API lookup.
- Ghost plays are written out but not used for artist-level scoring.
- Setting the player's clock and backing up its event log at sync.

### 2.5 `dacos-ui-model`: view models

| | |
|---|---|
| **Status** | Done for what the simulator shows |
| **Tests** | 26 unit |
| **Size** | 1,463 lines, no dependencies |

**Built**
- **Buttons** (`input.rs`): the six keys, the default mapping per context (list, Now Playing, screen off), and a press detector for short, long and repeat presses with the timing supplied by the caller.
- **Navigation** (`nav.rs`): a drill-down stack (Home → Artists / Albums / Songs / a mix → artist → album → Now Playing); focus per level; a Now Playing row on Home once something is loaded; commands for transport, volume and screen on/off from any screen; tap activation.
- **Player** (`player.rs`): the trait the UI needs from the audio engine, and a fake that advances a clock.
- **Catalogue** (`catalog.rs`): an invented demo collection (12 artists, about 36 albums, about 350 tracks, four mixes).

**Not built:** double press; remapping from a file; Queue, Discover and working Settings pages; like / hide / not-for-this-mix actions; search; any connection to the real library index or the recommender.

### 2.6 `dacos-ui`: screens and renderer

| | |
|---|---|
| **Status** | Partial |
| **Tests** | 8 unit, 1 golden test with 14 images |
| **Size** | 873 lines of Rust, 729 lines of Slint; Slint 1.19 under its GPLv3 option |

**Built**
- Slint screens on the design scale: status bar (clock, play mark, battery), large-title Home, navigation bar with back chevron, list rows (one or two lines, art thumbnail, chevron, focus bar, pressed state, playing mark), mini player, Now Playing (art, title, artist and album, scrubber, times, transport).
- An off-screen Slint window rendering to a 240×320 RGB565 buffer, with a clock the host drives.
- A slide compositor: push and pop with parallax, ease-out, 320 ms, status bar held still.
- Focus-follow scrolling; the focus bar hides on touch and returns on the first key press.
- Inter Variable embedded (SIL OFL 1.1), all weights from one file.

**Not built or different from the plan** (also in [software-architecture.md §10.6](software-architecture.md#106-the-simulator-and-what-the-first-cut-does))
- Scrolling uses Slint's flickable: no iOS-style bounce.
- Pressed state in lists appears about 100 ms after touch-down.
- No swipe-back; no mini player rising as a sheet; no collapsing large title.
- Album art is a coloured placeholder; Now Playing has a gradient, not blurred art.
- Icons are six simple shapes drawn in the Slint file, not an icon set.
- Glyphs are rasterised at run time, not pre-rendered.
- Every list row is instantiated; a real library needs a windowed list.
- Non-Latin text is untested (Slint's software renderer documents western scripts only).
- The device host (framebuffer and evdev) does not exist.

### 2.7 `dacos-sim`: desktop simulator

| | |
|---|---|
| **Status** | Done |
| **Tests** | None of its own; the frames are covered by `dacos-ui`'s golden test |
| **Size** | 277 lines; depends on `minifb`, `png`, `libc` |

A window showing the panel's exact pixels (`--scale true|1|2|4`); keyboard as the six buttons; mouse as touch; screenshots with S; local time in the status bar.

- `--scale 2` (default), `1` and `4` enlarge the frame without smoothing. On a Retina Mac one device pixel becomes a 4×4, 2×2 or 8×8 block of screen pixels, so the picture looks blockier and softer than the real panel will.
- `--scale true` shows one device pixel per Retina screen pixel. Nothing is enlarged, so it is the closest view of the real sharpness, at about 80% of life size. On a non-Retina display it would shrink the frame instead.

**Verified by capturing the live window (2026-12-18):** at the default scale, 99.7% of device pixels were perfectly uniform blocks (the rest are the window's edge), so the window does not smooth the image. In true-pixel mode the captured window matched the golden home frame: 92.6% of pixels identical, 100% within the small colour shift the display profile adds.

**Workaround in place:** the window library shows nothing for the first frame after it sizes its texture, so the simulator always sends its first few frames.

**Verification gap:** nobody has yet driven the live window by hand; keyboard and mouse are tested through the UI code, not through the window.

### 2.8 `dacos`: the on-device binary

| | |
|---|---|
| **Status** | Stub (34 lines) |

Prints usage for the four planned applets (`audiod`, `shell`, `rec`, `init`). None is implemented.

---

## 3. Requirements, one by one

IDs and priorities are from [PRD §5](PRD.md#5-functional-requirements). **None of these has been verified on the device.**

### 3.1 Safety and installation

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-SAFE-1 | Partition-dump script over ADB | P0 | Not started | Planned as the "device backup kit". |
| FR-SAFE-2 | Rescue `v1.upt` from the unit's own dump, tested once | P0 | Not started | Needs FR-SAFE-1 and the device. |
| FR-SAFE-3 | Run from the microSD with fallback to stock | P0 | Not started | |
| FR-SAFE-4 | Never write `uboot`, `kernel2`, recovery rootfs, `ota` | P0 | Holds trivially | No DACOS code touches the device yet. Must be enforced in the tooling when it exists. |
| FR-SAFE-5 | `.upt` packer | P1 | Not started | |

### 3.2 Playback

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-PB-1 | Bit-perfect FLAC on wired outputs | P0 | Not started | No audio engine. |
| FR-PB-2 | ALAC, WAV, AIFF, MP3, AAC, Vorbis | P1 | Not started | |
| FR-PB-3 | Gapless; click-free rate changes | P0 | Not started | |
| FR-PB-4 | Queue, shuffle, repeat; resume after reboot | P0 | Model only | The fake player has a queue with next, previous, seek and stop-at-end. No shuffle, repeat or resume. |
| FR-PB-5 | Hardware volume with a cap and per-output memory | P0 | Model only | The fake player has a 0–100 volume. Nothing touches a DAC. |
| FR-PB-6 | Output selection as a setting | P0 | Not started | "Output" is a dead row in Settings. |
| FR-PB-7 | Playback survives a UI crash | P0 | Not started | The two-process split exists only in the design. |
| FR-PB-8 | Every play logged from day one | P0 | Partial | The log format and writer are done and tested. Nothing plays music, so nothing logs. |
| FR-PB-9 | Bit-perfect / DSP indicator; ReplayGain; EQ | P2 | Not started | |
| FR-PB-10 | USB digital out; USB-DAC mode | P2 | Not started | |

### 3.3 Library

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-LIB-1 | Index the microSD; incremental rescans; stable ids | P0 | Partial | Scanner with stable ids and incremental rescans is done on the Mac (generated files only). Not run on a real collection or on the player. |
| FR-LIB-2 | Browse by artist, album, genre, folder; diacritics-blind prefix search | P0 | Partial | The UI browses artists, albums and songs of an invented catalogue. No genre or folder browsing, no search, no link to the real index. Diacritics folding exists in `normalize`. |
| FR-LIB-3 | Tags incl. MusicBrainz ids; art, pre-scaled | P0 | Partial | Tags, ISRC and MusicBrainz recording id are read. No album art at all. |
| FR-LIB-4 | Favourites; hide a track or artist | P0 | Partial | The recommender obeys like and hide records. No UI action creates them. |
| FR-LIB-5 | Non-Latin tags displayed correctly | P1 | Not started | Untested, and a known risk of the UI toolkit. |
| FR-LIB-6 | USB mass-storage transfer | P0 | Not started | Device work. |
| FR-LIB-7 | Playlists (M3U8) | P2 | Not started | |

### 3.4 Interface

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-UI-1 | Home, Library, Now Playing, Queue, Discover, Settings | P0 | Partial | Home, library lists and Now Playing work. Settings is five dead rows. Queue and Discover do not exist. |
| FR-UI-2 | Everything usable from six buttons with a focus bar | P0 | Done (simulator) | Navigation tests drive every screen with buttons only; golden images show the focus bar. |
| FR-UI-3 | Pressed feedback within one frame | P0 | Partial | Keys act at once. Touch inside lists shows the pressed state after about 100 ms. |
| FR-UI-4 | Drill-down with remembered positions; Now Playing reachable from everywhere | P0 | Partial | Each level remembers its focused row; the scroll offset is rebuilt from it, not stored. By buttons, Now Playing is reachable from Home only; by touch, from the mini player on any list. |
| FR-UI-5 | Finger-tracked scrolling with momentum and bounce | P1 | Partial | Lists scroll by touch through Slint's flickable. No bounce. |
| FR-UI-6 | Push/pop with swipe-back; mini player as a sheet | P1 | Partial | Push and pop slides are done. No swipe-back, no sheet. |
| FR-UI-7 | Now Playing: rounded art over blurred art | P1 | Partial | Layout done with placeholder art and a gradient. No real art, no blur. |
| FR-UI-8 | Design scale; dark; one accent | P0 | Done (simulator) | Implemented in `app.slint`. Needs a finger test on the device. |
| FR-UI-9 | Compact rows; large text | P2 | Not started | |
| FR-UI-10 | macOS simulator at 240×320 | P0 | Done | `dacos-sim`. |

### 3.5 Buttons

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-BTN-1 | Default mapping | P0 | Done (model) | Tested per context. A proposal still to be tried with real thumbs. |
| FR-BTN-2 | Short Power: screen off, touch locked, buttons live | P0 | Done (simulator) | Screen goes black, touch is ignored, transport and volume still work. No real backlight. |
| FR-BTN-3 | Short, long, double, repeat presses | P0 | Partial | Short, long and repeat are done. No double press. |
| FR-BTN-4 | Remapping stored as TOML | P1 | Not started | |

### 3.6 Daily Mixes

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-MIX-1 | 3–6 mixes of about 50, each a taste cluster of albums | P0 | Done (synthetic) | |
| FR-MIX-2 | Daily refresh after 04:00; identical if regenerated | P0 | Partial | Regeneration is identical (tested). Nothing schedules the refresh, saves the mixes or runs on the player. |
| FR-MIX-3 | Three pools, 15% Unheard floor, Adventurousness | P0 | Done (synthetic) | The setting exists as a parameter; no UI for it. |
| FR-MIX-4 | Artist and album caps; no track in two mixes; artists 4 apart | P0 | Done, with a change | The album cap doubles for known music when the Familiar quota cannot be met otherwise; both caps double as a last resort for a thin taste. Unheard music keeps the normal album cap except in that last resort. |
| FR-MIX-5 | Works on tags and history alone | P0 | Done (synthetic) | |
| FR-MIX-6 | Works with no history | P0 | Done (synthetic) | Library Mixes. |
| FR-MIX-7 | Feedback shapes the next refresh; hide and not-for-this-mix act at once | P0 | Partial | The next refresh obeys skips, likes, hides and not-for-this-mix. Acting at once needs the player and UI. |
| FR-MIX-8 | Audio similarity, style names, tempo/energy/key sequencing | P1 | Not started | Needs `analyze`. |
| FR-MIX-9 | Mixes keep slot and name | P1 | Partial | Slots are stable (tested). Mixes have no names yet. |
| FR-MIX-10 | "Why this track?" | P1 | Partial | A reason is stored with every pick. Nothing displays it. |
| FR-MIX-11 | On Repeat, Rewind, Deep Cuts, Track Radio | P2 | Not started | |

### 3.7 Mac companion

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-SYNC-1 | `import` with match rate | P0 | Done (synthetic) | Four sources. Not run on a real export. |
| FR-SYNC-2 | `replay` and `report` | P0 | Done (synthetic) | |
| FR-SYNC-3 | `analyze` and sidecars | P1 | Not started | |
| FR-SYNC-4 | Set the clock and back up the log at sync | P1 | Not started | |
| FR-SYNC-5 | `discover` | P1 | Not started | |
| FR-SYNC-6 | Wishlist with store links | P2 | Not started | |
| (added) | `scan` | — | Done (generated files) | Not in the PRD list; needed before any real import. |
| (added) | `library-from-history` | — | Done (synthetic) | Not in the PRD list; lets replay run before music files exist. |

### 3.8 Discovery

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-DISC-1 | Weekly pick of about 30 from the pool | P1 | Not started | |
| FR-DISC-2 | Save, Not for me, Get it (QR) | P1 | Not started | The event kinds are reserved in the log format. |
| FR-DISC-3 | Mark a suggestion acquired | P1 | Not started | Event kind reserved. |
| FR-DISC-4 | Token-only default; account mode opt-in | P1 | Not started | |
| FR-DISC-5 | On-device Wi-Fi refresh | P2 | Not started | |

### 3.9 Radios and system

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-SYS-1 | Boot back to the last state | P0 | Not started | |
| FR-SYS-2 | Battery percentage; screen timeout; power menu | P0 | Model only | The status bar shows a battery figure the simulator makes up. No timeout, no power menu. |
| FR-SYS-3 | Radios off by default | P0 | Not started | |
| FR-BT-1 | Bluetooth A2DP: SBC, then LDAC and aptX | P1 | Not started | |
| FR-BT-2 | AVRCP | P1 | Not started | |
| FR-NET-1 | Wi-Fi and network time | P1 | Not started | |
| FR-SYS-4 | Suspend-to-RAM | P1 | Not started | |
| FR-SYS-5 | Own root filesystem with a Rust PID 1 | P1 | Not started | |

### 3.10 Tally

| Priority | Done | Partial or model only | Not started | Total |
|---|---|---|---|---|
| P0 | 13 | 14 | 10 | 37 |
| P1 | 0 | 5 | 17 | 22 |
| P2 | 0 | 0 | 7 | 7 |
| **All** | **13** | **19** | **34** | **66** |

"Done" here includes FR-SAFE-4 (holds trivially) and rows done on synthetic data or in the simulator only. The two companion commands added outside the PRD list are not counted. Recount this table from the rows above whenever a status changes.

---

## 4. Goals

From [PRD §3](PRD.md#3-goals-and-non-goals).

| # | Goal | Status | Where it stands |
|---|---|---|---|
| G1 | Never brick the device | Not started | Nothing has been written to the device, and nothing protects it yet either. Stage 0 is the work. |
| G2 | Bit-perfect wired playback | Not started | |
| G3 | Feels like an Apple product | Partial | In the simulator: buttons-only navigation, the design scale, slide transitions. The frame-rate and one-frame-feedback targets can only be judged on the device. |
| G4 | Daily Mixes worth playing | Partial | The engine exists. The skip-rate target needs real use; the name-stability target needs names. |
| G5 | Weekly discovery | Not started | |
| G6 | Fits the device | Unknown | On the Mac the daily job is far under budget. Memory and speed on the player are unmeasured. |
| G7 | Battery no worse than stock | Not started | |
| G8 | Private | Holds so far | Nothing sends anything anywhere. `data/` is git-ignored for personal history. |

---

## 5. Performance targets

From [PRD §6](PRD.md#6-non-functional-requirements). **No target has been measured on the player.**

| Target | Value | Measured |
|---|---|---|
| RAM for all of DACOS, radios off | ≤ 30 MB | Not measured |
| Root filesystem image | ≤ 45 MiB | No image exists |
| Play → sound | ≤ 300 ms | No audio |
| Key or touch → feedback | ≤ 33 ms | Not measured on the device |
| Full-screen redraw | ≤ 25 ms | Not measured on the device |
| Transitions | ≥ 30 fps | Not measured on the device |
| UI process memory | ≤ 10 MB | Not measured |
| Daily mix job, 50,000 tracks | ≤ 15 s, ≤ 3 MB | Mac only: about 0.27 s. Player: not measured. Heap: not measured anywhere. |
| Underruns in a 24 h soak | 0 | No audio |
| Cold boot | No worse than stock | Not measured |
| Battery, wired FLAC | Within 10% of stock | Not measured |

---

## 6. Roadmap stages

From [PRD §8](PRD.md#8-release-plan).

### Stage 0: Safety net — Not started (waiting on the owner and the backup kit)

- [ ] Confirm the SoC, firmware version and module names on the unit
- [ ] Root ADB
- [ ] Dump and hash all seven partitions; keep the dumps off the device
- [ ] Build a rescue package the unit's own recovery accepts
- [ ] Rehearse Power + Volume Up recovery with a deliberate stock reflash
- [ ] Look for the USB boot-ROM device and its key combination

**Exit:** a deliberate stock reflash through recovery has succeeded.

### Stage 1: Mac foundations — Mostly done; exit criteria not yet met

- [x] Cargo workspace
- [x] Event-log format frozen
- [x] Recommender v0: activation, valuation, clustering on tags, three pools
- [x] History import (four sources) — synthetic data only
- [x] Replay harness — synthetic data only
- [x] Library scanner — generated files only (added to this stage)
- [x] Slint UI in a 240×320 simulator with a fake player
- [ ] Run import and replay on the owner's real history (waiting on exports)
- [ ] Show real recommender output in the simulator

**Exit: "Replay beats the baselines; core screens navigable with six keys."**
- Core screens navigable with six keys: **met** in the simulator.
- Replay beats the baselines: **not met, and not yet testable.** It has only run on an invented listener. There the mixes beat Random (38% recall against 14%) and trail Activation only (77%), Most recent (74%) and Top played (78%). For a listener who replays a few favourites that is expected, because replay cannot credit the unheard picks, but it is not a pass. Artist-level recall was 99.7% for every method, so it decided nothing.

### Stage 2: Spikes on the stock system — Not started

See §7.

### Stage 3: DACOS from the microSD — Not started

- [ ] The microSD hook (the one `rootfs` write)
- [ ] `dacos audiod`: decode, ALSA output, volume, transport keys, event logging
- [ ] `dacos shell`: the UI on the framebuffer with evdev input
- [ ] Library scan on the player
- [ ] `dacos rec` run daily, with saved cluster state and mixes

**Exit:** daily use for music, with stock one reboot away.

### Stage 4: Audio intelligence — Not started

- [ ] `dacos-sync analyze`: Discogs-EffNet embeddings, style labels, DSP features
- [ ] Golden test against Essentia; quantisation recall test
- [ ] Sidecar files; audio similarity; style-based mix names
- [ ] Kernel-density selection on audio vectors; calibration; outro→intro sequencing

**Exit:** int8 recall ≥ 0.85; mix skip rate < 25% over two weeks; slot names stable on > 80% of days.

### Stage 5: Own system and radios — Not started

- [ ] Squashfs with a Rust PID 1 and the stock modules, as a `.upt`
- [ ] Bluetooth (SBC first)
- [ ] Wi-Fi time sync
- [ ] Companion discovery with the pool; then on-device refresh

**Exit:** the stock userland is no longer needed for daily use.

### Stage 6: Optional — Not started

Rebuilt kernel with zram; USB-DAC mode; a mainline-kernel track; bandits and live skip-aware reordering.

---

## 7. First spikes

From [PRD §8.1](PRD.md#81-first-spikes).

| # | Spike | Status | Detail |
|---|---|---|---|
| S1 | Identity and backup | Not started | Waiting on the owner having the device, and on the backup kit. |
| S2 | Toolchain: hard-float MIPS hello-world, then compile-check the crates | Not started | Nothing has been cross-compiled. Not even a 32-bit build has been tried. |
| S3 | Hardware interfaces: framebuffer, input, ALSA without the stock player | Not started | |
| S4 | Budgets: decode CPU, dot-product speed, card read speed, log scan time | Not started | |
| S5 | UI stack on the device: redraw time, slide frame rate, tearing, scripts, memory | Not started | The Mac half is done: Slint's software renderer works at 240×320 with a custom platform. |
| S6 | Embeddings: Discogs-EffNet through `ort`, golden test, recall test | Not started | |
| S7 | History: import the owner's exports, match rate, replay | Partial | The tooling is built and tested on synthetic exports. Waiting on real exports. |
| S8 | Radios: BlueZ on the 4.4 kernel; an HTTPS call from the device | Not started | |

---

## 8. Recommender roadmap

From [recommendation-engine.md §8](recommendation-engine.md#8-roadmap).

### v0: tags and history

| Piece | Status | Detail |
|---|---|---|
| Event log | Done | |
| Activation and valuation with context-weighted skips and satiation | Done | |
| Metadata similarity | Done | |
| Agglomerative clustering, weekly, hysteresis, slot matching | Done | |
| Three pools, caps, Gumbel sampling, reason codes, ordering by anchors and artist spacing | Done | |
| History import | Done (synthetic) | |
| Replay and report | Done (synthetic) | |
| MusicBrainz id and genre lookup for untagged files | Not started | |
| Clock set at sync | Not started | |
| Cold start: Library Mixes | Done | |
| Cold start: recently-added bonus | Not started | |
| **Done when:** replay beats random, top-played and most-recent on artist-level recall | **Not met** | Inconclusive on synthetic data (see Stage 1). |
| **Done when:** daily job < 15 s and < 3 MB on the player | **Not measured** | |

### v1: audio from the Mac — Not started

Analyzer; golden test; float cache; sidecars (`vec64.i8`, `feat.bin`, `knn.bin`, `albumvec.i8`, styles); blended audio + style + co-play similarity; style names; kernel-density taste on audio; calibration on sub-styles; outro→intro sequencing with an energy arc; gapless-pair protection; neighbour priors for unheard tracks; on-player DSP fallback; Track Radio and Album Radio.

### v2: graph, bandits, discovery — Not started

Co-play edges and album-level PMI; Thompson sampling on pool quotas; live skip-aware reordering; "right now" shelf from daypart and output route; discovery pipeline with a 300–600 item pool; wishlist round trip; optional ListenBrainz account mode; interleaving harness (the log already carries a variant id and `report` already groups by it).

### Changes made to the design while building

Each is written into [recommendation-engine.md](recommendation-engine.md).

| Change | Why |
|---|---|
| The log stores listened seconds and duration, not a fraction | The skip rules need "under 2 s" and "under 30 s". |
| The number of clusters is chosen by separation, not within-cluster similarity | Within-cluster similarity always chose the maximum of six. |
| A candidate must resemble its nearest seed | Stops unrelated music padding a thin taste. |
| Heard and unheard tracks are shortlisted separately | One shortlist left large libraries with no unheard picks. |
| Scrobbles are their own play ending, counted for activation only | Counting them as finished made valuation overconfident. |
| A pool's shortfall is filled from known music first, with the album cap doubled | So that Unheard does not balloon when a few albums are on heavy rotation. |
| Tracks equally close to several clusters are shared out | With coarse genre tags, one cluster took all the unheard music. |
| The Rediscover reason stores the last-played date, not the month of peak plays | Peak month needs a second pass over the log. |

### Open findings

| Finding | Status |
|---|---|
| On the synthetic replay, mixes were 39% familiar / 4% rediscover / 45% unheard / 12% filler against a 55 / 20 / 25 target | Open. For that listener the limit is the artist cap (four known artists × seven tracks). Whether that is a fault is the owner's call; the setting is `artist_cap_share`. To be re-read on real history. |
| Valuation does not beat a constant guess on the synthetic replay (0.539 against 0.514) | Expected there (every track has the same finish rate). To be re-read on real history. |
| Pool quotas must not be tuned on replay | Standing rule (replay cannot credit unheard picks). |

---

## 9. Interface plan

| Item | Status | Detail |
|---|---|---|
| Design scale (4 px grid, 44 px rows, 28 / 17 / 13 / 12 px type) | Done | |
| Dark theme with one accent | Done | Accent `#3ddc97`. |
| Inter typeface, three weights | Done | Rasterised at run time. |
| Status bar | Done | Clock, play mark, battery. |
| Home with large title and mixes | Done | Invented mixes. |
| Drill-down lists | Done | |
| Focus bar for buttons, hidden on touch | Done | |
| Now Playing | Partial | Placeholder art. |
| Mini player | Done | Opens Now Playing with a slide, not a sheet. |
| Push / pop slide with parallax, status bar fixed | Done | |
| Instant feedback on key-down | Done | |
| Instant feedback on touch-down | Partial | About 100 ms inside lists. |
| Momentum and rubber-band scrolling | Not started | |
| Swipe-back | Not started | |
| Rounded art with a cached shadow | Partial | Rounded, no shadow. |
| Blurred, darkened art background | Not started | |
| Mini player rising into a sheet | Not started | |
| Collapsing large title | Not started | |
| Scrubber that thickens when grabbed; seeking by touch | Not started | The scrubber only displays. |
| Fast-scroll letter overlay | Not started | |
| Queue screen | Not started | |
| Discover screen with QR | Not started | |
| Settings that do something | Not started | |
| Like / hide / not-for-this-mix actions | Not started | |
| "Why this track?" | Not started | |
| Search | Not started | |
| Real album art pipeline | Not started | |
| Windowed lists for large libraries | Not started | |
| Non-Latin text | Not started | |
| Button remapping | Not started | |
| Double press | Not started | |
| Device host (framebuffer + evdev), tearing handling | Not started | |
| LVGL fallback | Not needed so far | Triggered only if spike S5 fails. |

---

## 10. What has and has not been verified

| Thing | Verified how | Not verified |
|---|---|---|
| Event log format | Byte-exact tests | Written by a real audio engine |
| Recommender | Synthetic libraries and listeners | Real listening; the player's CPU and memory; a 32-bit build |
| Scanner | Generated WAV and FLAC files tagged by the same library | A real collection; other programs' tags; exFAT cards |
| History import | Synthetic exports in all four formats | Any real export |
| Replay and report | Synthetic data | Real history |
| UI frames | 14 golden images, pixel for pixel | The device's panel; real fonts for non-Latin text |
| Simulator window | Opens and exits cleanly; captured and measured for scaling (no smoothing; true-pixel mode is one to one) | Driven by hand |
| Device facts in [hardware.md](hardware.md) | Read from other people's repositories | The owner's own unit |
| Anything on the player | — | Everything |

---

## 11. Waiting on the owner

| What | Why it matters |
|---|---|
| Request the listening-history exports and put them in `data/` (Spotify can take up to 30 days) | Unblocks spike S7 and the Stage 1 exit. |
| Have the player in hand, charged, with its firmware version noted | Unblocks Stage 0. |
| Point `scan` at real music files when there are some | First real test of the scanner; gives the recommender genres and years. |
| Try the simulator by hand | The window has not been driven by a person. |
| Decide whether mixes that are about 45% unheard are acceptable for a narrow listener | Governs the artist cap. |
| The PRD's open questions (below) | |

### Open questions from the PRD

| # | Question | Status |
|---|---|---|
| Q1 | Is the default button mapping comfortable? | Open; needs the device or at least the simulator tried by hand. |
| Q2 | Will DACOS ever be published? | Open. Decides whether GPLv3 (Slint), CC BY-NC-SA (Essentia models) and vendor modules matter. |
| Q3 | Which non-Latin scripts are in the library's tags? | Open. May decide Slint against LVGL. |
| Q4 | Which history exports exist? | Answered 2026-12-18: all four (Spotify, Last.fm, ListenBrainz, Music.app). No music files yet. |
| Q5 | ListenBrainz: token only, or submit listens? | Open. |
| Q6 | Stay on the stock kernel? | Open; not urgent. |
| Q7 | Does the player keep time across power-off? | Open; a Stage 0 check. |

---

## 12. Risks

From [PRD §9](PRD.md#9-risks). None has been retired yet.

| Risk | Status |
|---|---|
| Device facts come from hobby repositories | Open until Stage 0. |
| USB boot-ROM unbrick unverified; its tool has no macOS build | Open. |
| Firmware 1.3's recovery refuses the published 1.2 file | Open until the rescue package is built. |
| Closed audio stack (codec set-up, 8 MiB contiguous buffer, no jack detect) | Open until spike S3. |
| Rust Tier 3 on an unmaintained LLVM backend | Open until spike S2. Nothing has been cross-compiled. |
| 64 MB of RAM with radios on | Open. |
| Slint unproven on MIPS; western-script text only | Half answered: it works on the Mac. Open on the device and for non-Latin text. |
| Tearing-effect signal unknown | Open until spike S5. |
| Bluetooth on a 4.4 kernel | Open until spike S8. |
| Battery life and suspend | Open. |
| Recommender budgets are arithmetic; single-user methods unvalidated | Open. Complexity looks right on the Mac; the player and real listening are untested. |
| ListenBrainz access rules | Open; nothing calls it yet. |
| Licences if published | Open; see Q2. |

**New since the PRD**

| Risk | Status |
|---|---|
| The parsers for Last.fm, ListenBrainz and Music.app were written from documentation | Open until run on real exports. |
| Tag reading tested only on files this project generated | Open until run on a real collection. |

---

## 13. Dependencies and licences

| Crate or asset | Used by | Licence | Note |
|---|---|---|---|
| `slint`, `slint-build` 1.19 | `dacos-ui` | GPLv3 (the free option chosen) | Only binds if DACOS is distributed. |
| `minifb` 0.29 | `dacos-sim` | MIT or Apache-2.0 | Mac only. |
| `png` 0.18 | `dacos-sim`, `dacos-ui` tests | MIT or Apache-2.0 | |
| `libc` | `dacos-sim` | MIT or Apache-2.0 | Local time. |
| `lofty` 0.26 | `dacos-library` | MIT or Apache-2.0 | Tag reading. |
| `serde`, `serde_json`, `plist` | `dacos-sync` | MIT or Apache-2.0 / MIT | |
| Inter Variable font | `dacos-ui` | SIL OFL 1.1 | Licence file beside the font. |

`dacos-events`, `dacos-rec` and `dacos-ui-model` have no outside dependencies.

---

## 14. Change log

| Date | Commit | What changed |
|---|---|---|
| 2026-11-10 | — | Original design docs (custom i.MX 8ULP board, colour e-ink, GPUI). |
| 2026-12-18 | — | Research into the TempoTec V1; target fixed as the 2025 Variations V1; UI style fixed as iOS look with iPod simplicity. |
| 2026-12-18 | `b77ffc2` | Design docs rewritten for the V1 (originals archived). Cargo workspace. Event log frozen. Recommender v0. View models, Slint screens, slide compositor, simulator, golden images. |
| 2026-12-18 | `ca0a373` | `dacos-sync`: history import (four sources), stand-in library, replay, report. Recommender: scrobbles as their own ending, shortfall filled from known music first, tied tracks shared out. |
| 2026-12-18 | `f517a71` | `dacos-library`: library index with stable ids, folder scanner, tag reading. `dacos-sync scan`. |
| 2026-12-18 | `fc77698` | This status tracker and `CLAUDE.md` added. |
| 2026-12-18 | (this change) | Simulator: checked the live window for smoothing (none); added `--scale true` for a one-to-one view on a Retina display; first frames are always sent to work around a blank first frame. |
