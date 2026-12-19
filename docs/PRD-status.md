# DACOS: Status Tracker

| | |
|---|---|
| **What this is** | The living record of what is built, what is not, and what is planned. The [PRD](PRD.md) says what DACOS should be; this file says where it actually stands. |
| **Last updated** | 2026-12-19 |
| **Code state described** | commit `6b00ac0` on `main` (the start-up film), plus the change this update is committed with (the film's strokes drawn thinner; on the Mac only) |
| **Tests** | 313 passing, 2 ignored (timing runs), 0 failing |
| **Runs on the player?** | **Yes, as one program, from the RAM disk (2026-12-19); nothing is installed.** `dacos run` scanned the owner's card on the player, built the mixes, showed them on the panel and played what the owner chose, by touch and by the buttons, for five minutes: 119 touches, 15 key presses, songs played through the DAC, a press answered on screen in 23 ms on average. It ran beside the stock player, which was paused. Not there yet: Hebrew text (a third of the library shows as blanks), album art, logging of plays, seeking, the backlight. The player runs stock firmware 1.1 with one start-up script renamed for ADB; all seven flash partitions are backed up. |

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
| Recommender v0 (tags + history) | Done on synthetic data | Scores, similarity from tags and from what is played together, album clustering, three-pool mixes. Never run on real listening. |
| Daily job, mix names, saved mixes | Done on synthetic data | Builds the day's named mixes from a library index and an event log, keeps them until tomorrow, carries clusters and recent mixes forward. `dacos run` runs it at each start, with the listening log, and keeps the result on the card (tested on the Mac; run once on the player 2026-12-19, where the card's first `today.tsv` was written). Nothing schedules it at 04:00. |
| Library scanner and index | Done; run once on real music | Stable ids across rescans, moves and missing files. First real run 2026-12-18: the owner's card, 199 files, every one read. A song stored twice is recognised and listed once. |
| History import (4 sources) | Done on synthetic exports | Spotify, ListenBrainz, Last.fm, Music.app. Never run on a real export. |
| Replay harness and report | Done on synthetic data | Compares mixes with four baselines; checks valuation; reports mix structure. |
| UI screens and simulator | Partial | Home, lists, Now Playing, mini player, status bar, slide transitions. Shows the recommender's real mixes, over an invented library or your own, with the reason for each pick on Now Playing. Lists of any length. No Queue or Discover screen. |
| Button input | Mostly done | Mapping and short / long / repeat detection. No double press, no remapping. |
| Audio analysis (embeddings, styles) | Not started | Needed for sound-based similarity and style names. |
| Discovery | Not started | Only the event kinds are reserved in the log format. |
| Build for the player's processor | Done; runs on the player | Every on-device crate compiles for MIPS, and `dacos` links as a 7.5 MB hard-float MIPS32r2 executable. **Run on the owner's player 2026-12-18** (`dacos selftest` from its RAM disk, stock system running beside it): the three checksums equal the Mac's, and the home frame it drew is the Mac's pixel for pixel. |
| On the device | Started (2026-12-18 and 19) | Root ADB and a full backup; the self-test with the Mac's checksums; the interface on the real panel under the real buttons; a FLAC played through the DAC by `dacos play`. Each as a test from the RAM disk beside the paused stock player. Nothing is installed, and the pieces have not run together. |
| Play logging | Done; run once on the player (2026-12-19) | `dacos run` writes each play to `.dacos/events.log` on the card as it ends (finished, skipped, replaced, stopped, failed), with where it was played from and whether it was chosen, and builds the mixes from that log at the next start. **On the player:** four plays in a five-minute run by the owner (two replaced, one skipped, one stopped at the end), and the Mac reads the card's log back the same. No play has yet run to its end there. |
| Audio playback | First cut | `dacos-audio` and `dacos play`: FLAC and MP3 from the card to the DAC at the file's own rate, DAC volume with a ceiling, the volume and transport keys. One thread, no gapless, `dacos run` writes every play to the listening log (2026-12-19, on the Mac and once on the player). |
| Bluetooth, Wi-Fi, own system image | Not started | Late stages. |

**Lines of Rust:** about 26,400 across nine crates, tests included, plus 874 lines of Slint (recounted 2026-12-19).

---

## 2. What exists, crate by crate

### 2.1 `dacos-events`: the event log

| | |
|---|---|
| **Status** | Done |
| **Tests** | 10 unit |
| **Size** | 789 lines |

**Built**
- A 16-byte record and a 16-byte file header (`DCEV`, version 1, record size).
- One log for plays and feedback: finished, skipped, replaced, stopped, failed, scrobbled; like, unlike, hide/unhide track, hide/unhide artist, not-for-this-mix; discover save, dismiss, get, acquired.
- Per play: track id, start time, seconds listened, track duration, context (mix, album, artist, search, shuffle, playlist, discover, radio, folder, queue), experiment variant (0–15), output route, daypart, weekend, clock-untrusted, imported, user-started, context id.
- A streaming reader (64 KB chunks), an in-memory writer, and a file log that appends with one write per record and cuts off a record torn by a power cut.
- Forward compatibility: unknown kinds and contexts are preserved; a later version may append fields and old readers skip them.

**Evidence:** `golden_bytes_are_frozen` pins the exact bytes; `every_field_round_trips` covers all 256 kind values; a file test simulates a power cut.

**Who writes it:** `dacos run` since 2026-12-19 (§2.8), in the Mac's tests and, the same day, on the player (four real plays, the first in the owner's log); the history importer; tests.

### 2.2 `dacos-rec`: the recommender (v0)

| | |
|---|---|
| **Status** | Done on synthetic data |
| **Tests** | 65 unit, 17 end-to-end, 1 doc test, 1 ignored timing run |
| **Size** | 5,446 lines, no dependencies beyond `std` and `dacos-events` |

**Built**
- **Rewards** (`reward.rs`): each play becomes positive, negative or neutral. Completed (≥ 80% or ≥ 240 s), partial, early skip. Skip weights by context: flick (< 2 s), streak (3 skips in 60 s), replaced, shuffle. Passive plays (auto-advance in a mix, radio, shuffle) and imported plays count half. Scrobbles count for activation only. The classifier streams the log with a five-play window.
- **Scores** (`scores.rs`): activation (power-law sum, d = 0.5) and valuation (Beta model with priors flowing artist → album → track, 180-day half-life, like bonus). Hidden tracks and artists, "not for this mix" with a 90-day expiry, intentional-only activation, last-play time. One pass over the whole log.
- **Similarity** (`similarity.rs`): from tags, and from what is played together. Tracks: same album 1.0, same artist 0.8, shared genre 0.3, same decade 0.1, and for different artists up to 0.4 more for co-play. Albums: every kind of evidence a pair has is weighed (same artist 0.3, genre cosine 0.6, closeness in years 0.1, co-play 0.4 × confidence) and the kinds it lacks drop out, so an untagged library runs on co-play and a tagged one is refined by it. Behind a trait so audio similarity can replace it.
- **Co-play** (`coplay.rs`): one pass cuts the log into sessions (half an hour of silence ends one) and counts, per pair of artists, the sessions that held both. Similarity is how far that is above chance; confidence grows with the number of sessions. Early skips do not count, and neither do plays from the player's own mixes, radio, Discover or whole-library shuffle, so the recommender cannot confirm its own grouping; imported history always counts. Only the 512 most active artists are tracked (about 260 KB).
- **Clustering** (`cluster.rs`): top 600 albums by activation; mass-weighted average-linkage agglomerative clustering; cut chosen by separation with 3–6 clusters, scored without pairs of albums by one artist (so one artist is never a taste of its own); clusters under 8% of activation dissolved, their albums joining another cluster only if at least 0.12 like it and otherwise left out of every cluster (nothing is forced in; the rule is dropped when it would leave under half the mass clustered); with more unrelated tastes than slots the heaviest six get them; slot numbers kept by trying every placement; daily re-assignment with a hysteresis margin.
- **Mix building** (`mix.rs`): kernel-density taste over 60 seeds per cluster; each track assigned to one cluster (ties shared out by track id); a similarity floor against the nearest seed; separate shortlists of 1,500 heard and 1,500 unheard; pools Familiar / Rediscover / Unheard / Filler with quotas 27 / 10 / 13 of 50 and a 15% Unheard floor; Thompson sampling; date-seeded Gumbel noise; diversity penalty; artist cap 7, album cap 2; shortfalls made up from known music first (album cap doubled) before extra unheard; valuation gate; 24-hour rest and 72-hour half score; recent-overlap cap; reason per pick; ordering with three anchors, Unheard spread evenly, artists four apart.
- **Daily entry point** (`daily.rs`): cold start ("Library Mixes") below 30 positive plays; weekly re-clustering, or early when 25% of activation is in unseen albums; returns the cluster state to carry to the next day.
- **Deterministic randomness** (`rng.rs`): SplitMix64 seeded by day, slot and track; Gumbel, normal, gamma, beta.

**Evidence:** end-to-end tests on synthetic libraries check: three tastes get three mixes; an untagged library is grouped into the same three tastes from sittings alone, stays put for a week, and tags alone could not do it; co-play leaves a tagged library's mixes pure; every hard rule; determinism per day and variety across days; slot and taste stability over a week; feedback (hide track, hide artist, not-for-this-mix); resting just-played tracks; the recent-overlap cap; cold start; thin tastes; tied tracks; tiny and empty libraries.

**Measured on the Mac only:** 50,000 tracks and 365,000 events: scoring about 42 ms, co-play about 30 ms (5,400 sessions), clustering plus the mixes about 220 ms (release build).

**Not built (v0 gaps)**
- On the player nothing runs it: there is no scheduler and the `dacos rec` applet is a stub. (On the Mac, `dacos-daily` runs it, saves the result and feeds the simulator: §2.9.)
- Style-based mix names (they need audio analysis). Names from genre tags exist in `dacos-daily`.
- Co-play at track level (the top-8 co-played tracks per track). In an untagged library, music by artists never played cannot be reached: there is nothing to link it to.
- Calibration on sub-styles; the neighbour prior for never-played tracks; the cap of 2 mix appearances in 7 days per track; the 90-minute passive-listening guard; the "listening days" fallback for an untrusted clock (such plays get a nominal age of 30 days); time-of-day tables; the recently-added bonus; switching from Library Mixes to personal mixes one cluster at a time.
- Sequencing by tempo, energy and key (needs audio features).

### 2.3 `dacos-library`: library index and scanner

| | |
|---|---|
| **Status** | Done on generated files |
| **Tests** | 22 unit, 9 scan tests |
| **Size** | 1,965 lines; depends on `lofty` for tags |

**Built**
- **Library index** (`libindex.rs`): a tab-separated file, one line per track: id, artist, album artist, album, title, disc, track, duration, year, genres, ISRC, MusicBrainz recording id, path, size, mtime, missing flag. A `next_id` line so ids are never reused. Written atomically. Converts to the recommender's library (two spellings of an artist or genre become one; missing tracks are hidden), and gives the genre names and each track's album identity (album artist + title) to whatever needs to show or name them.
- **Scanner** (`scan.rs`): walks a folder in name order, skips hidden files and folders and symbolic links, reads only files whose size or modification time changed. A known path keeps its id; a file at a new path whose tags match a vanished track takes over its id; a vanished track is kept as missing and gets its id back if the file returns; `forget_missing` drops it.
- **Tag reading** (`tags.rs`): artist, album artist, album, title, disc, track, duration, year (from several date fields), genres (split on `;`), ISRC, MusicBrainz recording id. Untagged files take their title from the file name and "Unknown Artist". 15 file extensions.
- **Name normalisation** (`normalize.rs`): strict (case, accents, punctuation) and loose (edition notes, "feat."), plus edit-distance similarity.
- **Genre families** (`libindex.rs`): a genre of several words belongs to the family named by its last word ("Vocal Jazz" to "Jazz", "Nu Metal" and "Progressive Metal" to "Metal") when that word is a genre of the library or ends another of its genres; "Music" never is. The recommender gets the family as a further tag, so related genres are partly alike instead of unrelated.
- **Copies** (`copies.rs`): the same song stored twice (the same file in two folders, or one album track in two formats) is recognised: same artist, title, album, disc and track number, and either the same length to within two seconds or the same size to the byte. The copy with the lowest id whose file is present is kept and stands for the others. The recommender gets each song once, a play of either file counts for it, and the lists show it once. Both files keep their lines and ids in the index. The same song on another album, a cut of another length and a cover are kept apart.

**Evidence:** scan tests cover first scan, unchanged rescan, retagging, moving, missing and returning files, forgotten ids, untagged and broken files, duplicate recordings, empty and absent folders. Copies: six unit tests (two folders, two formats, different recordings kept apart, unknown lengths, a missing file, plays of a copy), two end-to-end tests in `dacos-daily`, and the owner's card (41 copies recognised, 100 picks, 100 distinct songs).

**Not built**
- Run once on a real collection (2026-12-18): the card in the owner's player, read over USB. 199 files (105 FLAC, 94 MP3) in 7.5 s, none failed; artist, title, album and year on 100%, genre on 99%, ISRC and MusicBrainz id on none. One small collection tagged by one program, so other tagging habits are still untested.
- Recognising the same song across albums (an album track and the same recording on a compilation or single still count as two).
- Splitting an artist field that names several artists ("Stan Getz, João Gilberto" is its own artist).
- Album art (embedded or folder), and scaling it to the panel.
- A browsable database with search (SQLite was planned for the player).
- Running on the player against the microSD.

### 2.4 `dacos-sync`: the Mac companion

| | |
|---|---|
| **Status** | Six commands done on synthetic data; two not started |
| **Tests** | 37 unit, 3 end-to-end (they run the real binary) |
| **Size** | 4,136 lines; depends on `serde`, `serde_json`, `plist` |

| Command | Status | What it does |
|---|---|---|
| `scan` | Done | Runs the scanner and prints what changed and how well the collection is tagged. Refuses to write over a stand-in library. |
| `library-from-history` | Done | Builds a stand-in library from the plays themselves, for use before any music files exist. |
| `import` | Done | Matches plays to library tracks (identifier → exact → loose → fuzzy), writes an event log, reports the match rate per source and the most-played unmatched artists, and can write unmatched plays ("ghosts") to a file. |
| `replay` | Done | For weekly dates over a year: fits on the past, builds mixes, compares with the next 7 days against Activation only, Most recent, Top played and Random; reports valuation calibration and mix structure; can write JSON. Scores and co-play are both fitted on the past only. |
| `report` | Done | Skip rates, weighted skip rates and listening time by context, output route and experiment variant; feedback counts. |
| `mixes` | Done | Runs the daily job and prints each mix with its pools and the reason for every track. `--state` keeps the mixes in a file until tomorrow (the simulator reads the same file); `--date` shows another day without saving. With no library it uses the invented one. |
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
| **Tests** | 32 unit |
| **Size** | 1,931 lines, no dependencies |

**Built**
- **Buttons** (`input.rs`): the six keys, the default mapping per context (list, Now Playing, screen off), and a press detector for short, long and repeat presses with the timing supplied by the caller.
- **Navigation** (`nav.rs`): a drill-down stack (Home → Artists / Albums / Songs / a mix → artist → album → Now Playing); focus per level; a Now Playing row on Home once something is loaded; commands for transport, volume and screen on/off from any screen; tap activation. A queue started from a mix remembers the mix, so Now Playing can say why each track is there; the same track started from Songs or an album carries no reason. Choosing the song that is already loaded does not start it again (2026-12-19): Now Playing opens where the song has got to, the queue is left as it is, and a paused song carries on. That holds wherever the song is found, so choosing it in another list does not move the queue to that list.
- **A held volume key speeds up** (`input.rs`, 2026-12-19): after 0.4 s it repeats every 180 ms, from 1.5 s every 110 ms, from 3 s every 60 ms and from 5 s every 35 ms, one step each time; about 110 steps in seven seconds. Letting go starts it slowly again. The list keys keep their one pace (110 ms). Tried by the owner on the player with the 0 to 100 scale: "Volume feels right".
- **Where a queue was started from** (`PlayedFrom`, 2026-12-19): the player is told, with each queue, whether it came from a mix (and which slot), an album or the Songs list, and which track the listener chose. The interface does nothing with it; the real player writes it to the listening log. Test `the_player_is_told_where_a_queue_was_started_from`.
- **Player** (`player.rs`): the trait the UI needs from the audio engine, and a fake that advances a clock.
- **Catalogue** (`catalog.rs`): artists, albums, tracks and mixes in display order, with lookups by id that stay fast for tens of thousands of tracks; an artist's page lists their own albums and then albums by others they appear on; album pages run in disc and track order; a mix carries a reason per track. A small invented collection (12 artists, about 36 albums, about 350 tracks, four mixes) stays as the fixed catalogue for the interface tests.

**Not built:** double press; remapping from a file; Queue, Discover and working Settings pages; like / hide / not-for-this-mix actions; search; genre and folder browsing. A page's rows are all built in memory when it opens, which is fine on the Mac; the player will need to page them from the database.

### 2.6 `dacos-ui`: screens and renderer

| | |
|---|---|
| **Status** | Partial |
| **Tests** | 37 unit, 1 golden test with 17 images, 1 Hebrew test with 1 image, 1 swipe test, 1 volume bar test, 1 back-area test, 1 start-up film test with 7 images |
| **Size** | 3,302 lines of Rust, 874 lines of Slint; Slint 1.19 under its GPLv3 option |

**Built**
- Slint screens on the design scale: status bar (clock, play mark, battery), large-title Home, navigation bar with back chevron, list rows (one or two lines, art thumbnail, chevron, focus bar, pressed state, playing mark), mini player, Now Playing (art, title, artist and album, scrubber, times, transport).
- An off-screen Slint window rendering to a 240×320 RGB565 buffer, with a clock the host drives.
- A slide compositor: push and pop with parallax, ease-out, 320 ms, status bar held still.
- Focus-follow scrolling; the focus bar hides on touch and returns on the first key press.
- **Swipes (`gesture.rs`, 2026-12-19):** right, from anywhere, goes back a level; down on Now Playing goes back to the list; up from the mini player opens Now Playing. Recognised while the finger is down, after 40 pixels in one direction and at least twice as far along as across. A swipe that is acted on is withheld from Slint from then on and the press Slint had begun is called off, so a swipe is never also a tap. A swipe right where there is nothing to go back to, and any swipe left, do nothing (and tap nothing). Vertical drags on a list stay with Slint and scroll. Tested on the Mac through the rendered interface (`swipe.rs`). Used by the owner on the player the same day: the run's log shows swipes right, up from the mini player and down, and the owner's remarks after it were about what was missing (the volume bar, Now Playing coming from the side), not about swipes misfiring. Not asked, so not recorded as confirmed.
- **Volume bar (2026-12-19):** a volume key puts a bar in the status bar's place: a loudspeaker, a track filled in proportion, and the number, 0 to 100. It fades in over 150 ms, stays 1.5 s after the last press and fades out; each press starts the 1.5 s again. A press at either end still shows it. The level is read from the player every frame, so it follows the playback thread, which turns the volume a moment after it is asked. Nothing shows while the screen is off. Test `volume.rs`; two golden images (on Home and on Now Playing). **Seen by the owner on the player** in its first form (no number, full at the run's ceiling): 23 volume key presses in the run of 2026-12-19, after which the owner asked for the scale to reach 100 and for a held key to speed up. In its present form (the number, 0 to 100) the owner used it on the player the same day and said "Volume feels right". The bar only displays: it cannot be dragged.
- **Now Playing is a sheet (2026-12-19):** it comes up from the bottom edge over the list, which stays still, and drops back down when it is left; however it was opened or closed (a tap on a track, the mini player, a swipe, a button). The compositor's new `sheet()` copies rows as `slide()` does; the status bar's rows do not travel, they fade from one screen's colour to the other's with one multiplication a pixel (`mix()`). Its back mark is now a chevron pointing down. Every other screen still moves sideways. Golden images of it rising and falling. On the panel during the owner's run of 2026-12-19 (90 touches); not asked about, so not recorded as confirmed.
- **Now Playing's back mark has a large touch area (2026-12-19):** 120 by 70 pixels (15 by 9 mm) from the screen's top left corner: over the status bar, the left half of the header and the corner of the art. The mark and the square that lights when it is pressed are as they were (16 by 9 and 44 by 30 pixels). Test `back_area.rs`: taps across the area go back, taps outside it do nothing, pause still works, and a press far from the mark lights only the small square. Not yet tried on the player.
- **The start-up film (`boot.rs`, 2026-12-19).** The owner: "i want this logo as the logo of the os, when turning on the dacos, it should run the animated react version (but in rust ofcourse". The logo is the owner's six-petal flower (kept as `ui/logo.svg`), in its own colours on a near-black ground, about 174 by 212 pixels in the middle of the panel. Its strokes are drawn at three quarters of the drawing's width (5.7 and 4.7 pixels; `STROKE` in `boot.rs`): the owner, on seeing the first version at full width, "make the strokes a little thinner maybe". The tip dots are as the drawing has them, which is now as wide as the stroke. It moves as the owner's web loader does: a petal is drawn along its length in 260 ms (slow, fast, slow), the next starts 52 ms later and the one before fades over 180 ms, and after the sixth a 200 ms rest, round and round (2,252 ms a round); the hub and the six tip dots are always there. When the host says DACOS is ready (`Boot::finish`) the petal being drawn is finished, the other five are drawn in 70 ms apart, and the whole logo is held for 500 ms; every petal is shown being drawn at least once, so the film is never shorter than 2.9 s. Then `Ui::appear_from` lets Home show through the logo over 320 ms (`compositor::dissolve`). **This ending is the assistant's addition**: the loader has none, and without it the whole logo would never be on screen. It needs no Slint, so it can run before the interface exists: each petal is turned once into a list of the pixels it covers and how far along the stroke the pen first reaches each, and a frame is a few thousand pixel mixes in whole numbers. Tests: 8 in `boot.rs` (the loader's timings, the fade, the loop returning to an empty flower, an early and a late `finish`, stroke width, the flower inside the panel), `a_dissolve_starts_on_the_old_screen_and_ends_on_the_new_one`, and `the_film_matches_its_golden_images_and_gives_way_to_home` with seven golden images. **Not seen on the player, and not timed there.**
- **Lists of any length:** the renderer is only ever given the 16 rows around the screen (48 until 2026-12-19), and that window follows the scroll position (by buttons or by finger). Each row keeps its own slot in what the renderer is given and says which row of the list it is, so scrolling by a row rewrites one entry, not sixteen. Measured on the Mac with a 20,000-row list: moving the focus one row took about 38 ms before and takes about 0.3 ms now.
- **Each level's scroll position is kept** while you are deeper in the stack, so going back shows the list exactly where it was.
- Now Playing's header shows the reason for a track started from a mix, and the queue position ("3 of 11") otherwise.
- Inter Variable embedded (SIL OFL 1.1), all weights from one file.
- **Hebrew letters come from DACOS itself (2026-12-19).** Noto Sans Hebrew (SIL OFL 1.1, 184 KB, all weights) is carried inside the program. Slint takes extra fonts only from a folder named by the `SLINT_FONT_PATH` setting, so at start-up `install_fonts` writes the font to `dacos-fonts` in the temporary folder (the RAM disk on the player) and points Slint at it; a setting made from outside is left alone. A test draws a Songs list of Hebrew and mixed titles and compares it with a kept image. The same six titles drawn by `dacos fonttest` on the player, which has no system fonts, came out identical to the Mac's picture pixel for pixel; without the font the same command draws a different picture with fewer lit pixels.
- **Right-to-left text that is too long is cut by DACOS, not by Slint (`fit.rs`, 2026-12-19).** Slint drops what sticks out at one side of the picture, which in a line of mixed direction is the middle of the text. Any text with a right-to-left letter is instead cut in reading order: the longest beginning that fits, then "…", then an invisible direction mark so the dots sit beside the last letter kept. Widths are asked of Slint's own text engine through a hidden text element, so nothing is estimated. Each text is measured the first time it is shown and remembered. Covers list rows (both lines), list titles, the mini player and Now Playing. Text with no right-to-left letters is passed through and Slint shortens it as before. The widths of the text boxes moved into the theme so that Rust and the elements read the same numbers.
- **A line that reads right to left is set against the right edge of its box (2026-12-19, the owner's choice).** Each line is judged by itself, by its first letter, which is also how Slint decides the order of the line: a Hebrew title is on the right, an English one on the left, and a row can have one of each. It applies to both lines of a list row, the large list title, the mini player and Now Playing's title and artist line. Centred text stays centred. The test checks the edges: a Hebrew title ends within 3 pixels of the right edge of its box and an English one starts within 3 of the left.
- Builds for the player: on Linux the system font library is looked for at start-up rather than linked, so the cross-build needs no copy of it and a player without it still shows the embedded font (the second half read from source, not yet seen running).

**Not built or different from the plan** (also in [software-architecture.md §10.6](software-architecture.md#106-the-simulator-and-what-the-first-cut-does))
- Scrolling uses Slint's flickable: no iOS-style bounce.
- Pressed state in lists appears about 100 ms after touch-down.
- Swipes are recognised and acted on, but the screen does not follow the finger: the slide (or the sheet) plays by itself once the swipe has gone 40 pixels, and cannot be dragged back. The sheet has square corners and nothing dims behind it. No collapsing large title. Swiping left does nothing; skipping tracks by swipe is not built. The volume bar cannot be dragged.
- Album art is a coloured placeholder; Now Playing has a gradient, not blurred art.
- Icons are six simple shapes drawn in the Slint file, not an icon set.
- Glyphs are rasterised at run time, not pre-rendered. The pre-rendered fallback does not build as things stand: Slint in that mode has no vector paths, and the six icons are paths.
- Arabic and CJK are untested and have no font (none is in the owner's library).
- The device host (framebuffer and evdev) does not exist.

### 2.7 `dacos-sim`: desktop simulator

| | |
|---|---|
| **Status** | Done |
| **Tests** | 1 end-to-end test (the real mixes through the rendered screens, and a long list); 1 ignored timing run |
| **Size** | 850 lines with tests; depends on `minifb`, `png`, `libc` |

A window showing the panel's exact pixels (`--scale true|1|2|4`); keyboard as the six buttons; mouse as touch; screenshots with S; local time in the status bar. It starts with the start-up film (§2.6) at its shortest, 2.9 s, during which keys and the mouse do nothing; `--no-boot` goes straight to Home (2026-12-19; run once to its end with `--exit-after-ms`, the window not looked at by anyone).

**What it shows is real recommender output.**
- With no arguments: the invented library and listener from `dacos-daily`, run through the daily job for today's date. Nothing is saved.
- `--library <library.tsv>` with `--events <events.log>` (repeatable): your own library index and event log. Today's mixes are saved as `today.tsv` beside the library (or at `--state`) and reused until 04:00 tomorrow, or until the library or the log changes. Without `--events` you get Library Mixes.
- `--date YYYY-MM-DD` shows another day's mixes and saves nothing; `--rebuild` builds today's again.
- On start it prints where the library and history came from, whether the mixes were built or loaded, and each mix's name and length.

**Evidence:** `the_recommenders_mixes_reach_the_screen` drives the rendered interface with buttons and touches: Home lists the day's mixes by name; a mix lists its picks in order; a new pick and a familiar pick each show their reason on Now Playing; an album started from the library shows none; in Songs (about 1,400 rows) a tap 300 rows down plays the right track, going back returns to the same place, and a drag moves on to later rows. Its frames are written to `target/tmp/real-mixes-*.png` and were looked at by eye. Each mode was also started from the command line and exited cleanly.

- `--scale 2` (default), `1` and `4` enlarge the frame without smoothing. On a Retina Mac one device pixel becomes a 4×4, 2×2 or 8×8 block of screen pixels, so the picture looks blockier and softer than the real panel will.
- `--scale true` shows one device pixel per Retina screen pixel. Nothing is enlarged, so it is the closest view of the real sharpness, at about 80% of life size. On a non-Retina display it would shrink the frame instead.

**Verified by capturing the live window (2026-12-18):** at the default scale, 99.7% of device pixels were perfectly uniform blocks (the rest are the window's edge), so the window does not smooth the image. In true-pixel mode the captured window matched the golden home frame: 92.6% of pixels identical, 100% within the small colour shift the display profile adds.

**Workaround in place:** the window library shows nothing for the first frame after it sizes its texture, so the simulator always sends its first few frames.

**Verification gap:** nobody has yet driven the live window by hand; keyboard and mouse are tested through the UI code, not through the window.

### 2.8 `dacos`: the on-device binary

| | |
|---|---|
| **Status** | The four applets are stubs; `selftest`, `fbdemo`, `play`, `run` and `fonttest` are done and have run on the player |
| **Tests** | 24 unit |
| **Size** | 3,796 lines; `libc` for the framebuffer and input calls and the local time zone |

Prints usage for the four planned applets (`audiod`, `shell`, `rec`, `init`). None is implemented.

**`dacos selftest`** is the first thing to run on the player. It needs no hardware: no framebuffer, no input, no audio, and no files unless asked to save a frame.
- Runs the daily job on the invented library and listener (fastest of three runs).
- Starts the interface off-screen, draws the home screen, slides into the first mix frame by frame, and walks 30 rows down it, timing each.
- Reports peak memory where the system gives it (Linux does; the Mac does not).
- Prints three checksums: the mixes, the home frame, the mix frame. Equal frame checksums on the Mac and the player mean the simulator shows the player's exact pixels. The mixes may differ in a tie, since float maths goes through each platform's library.
- `--raw <file>` also writes the home screen as 240×320 RGB565.

**On the Mac:** daily job 11 ms, start and first frame 49 ms, 0.1 ms per slide frame, 0.3 ms per list step. These say nothing about the player.

**`dacos fbdemo`** is the interface on the real panel. It opens `/dev/fb0`, checks that it is 240×320 in 16-bit 5-6-5, and runs a 12-second tour on the invented library at 30 ticks a second: down and up the home list, into a mix, down its list, play a track, skip twice, back out. Each changed frame is copied to the page that is not on show and flipped to; rendering, the copy and the flip are timed separately. It reads no input, and it puts back what the screen showed. The tour itself is tested off the panel (it reaches Now Playing and comes home).

**On the owner's player (2026-12-18), stock player paused:** 61 frames in 12 s; render 6.5 ms on average (slowest 39.8, the first frame of a slide); copy 0.9 ms; **page flip 16.8 ms, every time**; a whole frame 24.2 ms on average, slowest 57.5; 10 of 61 frames (16%) took longer than 33 ms. A second run of 30 s, watched by the owner: 155 frames, 24.1 ms on average, 17 (11%) over 33 ms; **smooth, and it looked right.**

**`dacos fonttest`** draws a Songs list of seven Hebrew, mixed and Cyrillic titles off-screen, three of them too long for the row, and prints the count of lit pixels, a checksum of the frame, how many times text was measured, and how many characters of each long title were kept (`--raw <file>` saves the frame). It needs no hardware. Equal output on the Mac and the player means the player draws and cuts those titles exactly as the Mac does: checksum `e309610de13b93ca` on both, and the saved frames identical (2026-12-19). On the player the 21 measurements and building the rows took 23 ms together.

**`dacos run`** is the interface and the audio together on a music folder (`run.rs`, `touch.rs`). It brings the library index up to date, reads the listening log, builds today's mixes from both, starts the interface with a real player behind it (`RealPlayer`, which hands the chosen queue to the audio thread and reports what is really playing), and runs it on the panel under the buttons and the touch panel.
- **The start-up film (2026-12-19, not yet run on the player):** the panel is opened first and the logo is drawn on it from a thread of its own (`fbdemo::boot`, 33 ms a frame) while the card is scanned, the mixes built and the interface made on the main thread. When that is done the film is told, ends on the whole logo, and Home shows through it; if the start fails the film stops at once and the screen is put back. DACOS is not what the player starts into yet (stage 5), so "turning it on" is still `dacos run` over ADB. Test `the_film_runs_until_dacos_is_ready_and_ends_on_the_logo` (a counting screen and a clock the test moves). The Linux side compiles for the player (`os/build-mips.sh check`); how the film and the scan share the one processor is not measured.
- **Touch** (`touch.rs`): reads the panel's multi-touch records, follows the first finger, and gives the interface down, move and up in screen pixels. The range comes from the touch driver's own settings, because the input device states the wrong one (720×1280 for a 240×320 panel). The first touch after start-up uses the last position the kernel knew.
- **On the owner's player (2026-12-19), driven by the owner for five minutes:** the card scanned on the player in 7.0 s (199 files, none unreadable), five mixes built in about 55 ms, the same five as on the Mac. 119 touches (57 taps, 62 drags) and 15 key presses; songs chosen on screen played through the DAC, 15 track starts in all. 1,627 frames at 20.7 ms on average, 2.6% over 33 ms; **a press or a touch answered on the panel in 23.4 ms on average** (111 measured, slowest 45). Memory: 8.6 MB for the whole program. The owner's verdict on touch: it felt right.
- **Seen in that run and an earlier one:** the owner could not find how to go back from a song with the buttons (it is a long hold of Play), which touch's back arrow now covers; Hebrew titles had no glyphs on the player (fixed the same day, see §2.6); the Power key blacks the frame but not the backlight.
- **Its own folder on the card (2026-12-19):** `.dacos` in the music folder (or `--data <folder>`) holds `library.tsv`, `events.log` and `today.tsv`. At each start the kept index is read and the card scanned against it, so tracks keep their ids and new music appears; files that have not changed are not opened, and the index is written only when it changed. A folder that cannot be written (a card mounted read-only) is said and does not stop the music: the mixes are built and nothing is kept or logged. Tests `the_index_is_kept_and_tracks_keep_their_ids`, `a_folder_that_cannot_be_written_does_not_stop_the_music`.
- **Play logging (`playlog.rs`, 2026-12-19):** each play is written to `events.log` as it ends and pushed to the card at once. The audio thread says how it ended: finished, skipped (Next, or Previous to the track before), replaced (something else was chosen), stopped (DACOS was closed) or failed. Recorded with it: when it started, whole seconds heard (rounded down, since the skip rules ask "under 2 s?"), the length, whether it came from a mix (and which slot), an album or the Songs list, whether the listener chose that track or it came up next, the part of the day and weekend in local time. **A track started again with Previous is one play**, heard for longer, not a skip. **A clock that reads earlier than 2026-12-01 is not believed**: the play is logged and marked, and the recommender does not date it (the player's clock reads March 2020). Plays are logged only when the index is kept, since without it the ids would not last. Tests: four in `playlog.rs`, `every_play_is_written_to_the_log` (a queue played, skipped, replaced and closed, then the file read back), `every_play_is_reported_with_how_it_ended` in `dacos-audio`.
- **The mixes read the log (2026-12-19):** at start the daily job is run with the log (`refresh`), and the result is kept in `today.tsv`, so the mixes stay the same through the day and keep their slots from day to day. Test `what_was_played_shapes_the_next_mixes`: with no log the mixes are Library Mixes; with a stretch of listening written to the log they are built from it and differ.
- **On the owner's player with logging (2026-12-19), driven by the owner for five minutes**, the card where the stock player mounts it, writable, volume 28: the card scanned in 7.7 s (199 files, all new, none unreadable), `.dacos` made on it with `library.tsv` (37,812 bytes), `events.log` and `today.tsv`; five mixes in 86 ms. **Four plays logged:** a track from the second mix replaced after 51 of 314 s; one from the first mix replaced after 166 of 231 s; one skipped with Next after 5 of 181 s; the one that came up next stopped after 69 of 276 s when the time ran out, and it alone is not marked as chosen. All four are marked "clock not set". The start times and seconds heard add up with no gap (51, 166, 5 and 69 s in a 300 s run that began with a scan). Previous was pressed once, during the second: no record was written for it and the seconds heard equal the wall time to the next play, as one play should. The log is 80 bytes (a 16-byte header and four records); copied to the Mac it is byte-identical and the Mac's reader gives the same four plays. 43 touches and 5 key presses; 1,406 frames at 19.8 ms on average, 3.0% over 33 ms, slowest 91.1; a press answered in 23.9 ms on average (36 measured, slowest 38.1). Exit 0; the stock player resumed. **Not seen there yet:** a play that runs to its end, a play from an album or the Songs list, a second start that reads the log and keeps the day's mixes, a failed file.
- **The player's clock is wrong (March 2020), which matters now.** The "day" the mixes are kept for is the clock's day, so until the clock is set the mixes change when that wrong clock passes 04:00, and every play is undated. Whether the clock survives a power-off is still not known ([hardware.md](hardware.md)).
- Not built: seeking. Not recorded yet: which socket the earphones are in (every play says "other"); the play in progress when DACOS is killed or the power goes (it is never written); likes and hides (no screen makes them). The log is not backed up off the card.

**`dacos play`** plays files through the DAC with the volume keys, Play to pause, the skip keys to change file and Power to end; `--check` decodes without playing and prints the speed and a checksum, and `--wav` writes what was decoded to a file. The audio code itself is in `dacos-audio` (§2.10).

**`dacos fbdemo --live`** hands the interface to the player's own buttons (`keys.rs`). It reads key edges from the two input devices that carry them (`md-gpio-keys`, `jz adc keyboard`), takes those devices for itself while it runs so nothing else acts on the same presses, and turns edges into short, long and repeated presses with the same detector the simulator uses. The keys are looked at every 5 ms. It times each press from the kernel's stamp on the key going down to the answering frame being on the panel. Holding both volume keys ends it. Tested off the player with scripted edges.

**On the owner's player (2026-12-18), driven by the owner for 90 s:** 79 presses, all six buttons read (key codes 114, 115, 116, 163, 164, 165); **press to picture 34.6 ms on average** over 61 presses, slowest 61.2; 101 frames, 26.9 ms on average, 34 (34%) over 33 ms. The two skip keys are named backwards by the kernel, as other owners report; with that allowed for, the owner confirmed Next moves down and Previous up. Before that, a single still frame written by hand was seen on the panel by the owner, right way up and in the right colours.

**Built for the player** with `os/build-mips.sh`: ELF 32-bit little-endian, MIPS32r2, O32, hard-float (FP32), legacy NaN, position-independent, 7.5 MB stripped; needs `libc`, `libm`, `libpthread`, `libdl` at symbol versions up to glibc 2.18. **Never executed.**

### 2.9 `dacos-daily`: the daily job and what the screens list

| | |
|---|---|
| **Status** | Done on synthetic data |
| **Tests** | 24 unit, 13 end-to-end |
| **Size** | 2,986 lines with tests; depends only on the other DACOS crates |

The part around the recommender that every host needs: the simulator and the companion use it now, and the player's `rec` applet will be a thin wrapper around it.

**Built**
- **The job** (`job.rs`): library index + event log + the last saved result in, today's mixes out. It scores the listening, counts what is played together, and clusters on tags and co-play together. The day runs from 04:00 to 04:00 local time. Listening is scored as of the start of the day, so the mixes of a day are the same whenever they are built, even after more listening. `refresh` reuses the saved mixes if they are for today and were built from the same library and log, and otherwise builds and saves new ones. A saved file that cannot be read is reported and replaced, never fatal.
- **Carrying state forward:** yesterday's clusters keep each mix in its slot; the last three mixes of each slot limit repeats. Clusters are saved as one track per album, because album numbers change when the library changes and track ids do not.
- **The saved file** (`today.rs`, `today.tsv`): a small tab-separated file with the day, the clusters, each mix's title, subtitle and picks with pool and reason, and the recent mixes. Written atomically. Unknown lines and unknown reasons are tolerated.
- **Mix names** (`names.rs`): the title is the genre tag that most sets a cluster apart from the others (its share of the cluster's listening times how much more common it is there), plus a second genre if it scores at least half as much and both fit in 18 characters. A genre must be on a quarter of the cluster's listening, counting untagged albums against it. Two clusters of one genre are told apart by decade ("Rock · 70s"). With no usable tags: "Daily Mix N", or "Library Mix N" before there is a history. A slot keeps its title between weekly clusterings. The subtitle names the artists with the most picks.
- **The catalogue** (`view.rs`): artists, albums and songs from the library index, sorted by name; compilations under their album artist and under each guest; missing files left out; a placeholder colour per album derived from its name; a fixed colour per mix slot; a short reason for every pick ("On repeat lately", "Not played since Mar", "New · artist you play", "New · like *track*", "New to you", "Fits this mix"); a song stored twice listed once, and a saved pick that names the other file shown as the kept one.
- **An invented library and listener** (`demo.rs`): 48 artists in eight styles, about 140 albums and 1,400 tracks; a listener with three long-standing tastes, one recent interest, one old favourite not played for four months, and three styles never played. About 3,000 plays over 300 days, generated relative to the date asked for.

**Evidence:** on the invented listener the five tastes become five named mixes of 50 (Hard Bop, Dream Pop, Trip Hop, Folk, Soul) with nothing from the three unplayed styles; the old favourite comes back as rediscoveries with nothing "familiar" in it; the same day gives the same mixes at any hour and after more listening; the next day differs within the repeat limit; ten days carried through the saved file keep every slot and its genre; no history gives Library Mixes; with every genre and year removed the same five tastes still come out, each mix at least 95% one taste, as numbered mixes; the clusters survive an artist's files vanishing, an album being retitled and new music arriving; `refresh` loads, rebuilds, previews and replaces a damaged file as described.

**Not built**
- Never run on real listening or a real library.
- No scheduler: something has to call it. On the player that is the `rec` applet and the shell's job timer.
- "Hide" and "not for this mix" do not yet remove a track from today's saved mix at once (FR-MIX-7); they act at the next build.
- Mix names say nothing useful for a library without genre tags.

---

### 2.10 `dacos-audio`: decoding and output

| | |
|---|---|
| **Status** | First cut done; has played a file on the player |
| **Tests** | 3 unit, 9 end-to-end (the playback loop and the playback thread, on WAV files made in the tests) |
| **Size** | 2,245 lines with tests; `symphonia` 0.5 (FLAC, MP3, WAV); `libc` on Linux |

**Built**
- **Decoding** (`decode.rs`): a file as blocks of integer samples through `symphonia`. 16-bit sources stay 16-bit; anything wider is handed on as 24 bits in 32-bit words; lossy formats come out as 16-bit. A damaged packet is skipped.
- **The playback loop** (`engine.rs`): plays a list of files to an `Output`, asking for key presses between blocks: volume up and down, pause, next, previous, quit. The level is written before the card is started, every time. A file that cannot be played is reported and passed over. It reports, per track, how much was played, the time spent decoding and the card's dropouts.
- **What was played** (`service.rs`, 2026-12-19): the playback thread reports each play when it ends: which queue and place, when it started, how long it was heard, its length and the ending. Choosing something else ends a track as *replaced*, not skipped. Previous well into a track starts it again without ending it, and what was heard before is kept. `Service::stop` ends the thread and leaves the last play to be read.
- **The volume scale** (`volume.rs`): 0 to 100 (2026-12-19; it was 40 steps of 1.5 dB), written to the DAC as attenuation: silence at 0, full volume at 100. Steps are 2 dB from 1 to 10 (78 to 60 dB down), 1 dB from 10 to 40 (to 30 dB down) and half a decibel from 40 to 100. A ceiling the keys cannot pass is still there as an option (`--max-volume`); `dacos run` no longer sets one unless asked, `dacos play` keeps one at 52 (24 dB down) and starts at 25 (45 dB down). Only the top step can produce the value that means full volume.
- **The player's sound card** (`alsa.rs`, Linux only): `libasound` loaded at run time, not linked. Opens the controls, sets `DOP_EN` off, port 2, mute and volume, then opens `hw:0,0` at the file's own rate and width with the library's resampling off. Refuses at once if another program has the device. On exit it leaves the card muted-then-unmuted, routed nowhere and turned down, never at full volume.
- **The playback thread** (`service.rs`): the same loop on a thread of its own, steered by messages (play this queue from here, pause, next, previous, louder, quieter, quit) and read through a status (what is loaded, where it is, the volume, the last fault). The card is opened on that thread the first time something is played. Previous restarts a track that is more than three seconds in. Tracks that end are queued up for whoever wants to log them.
- **Checking tools** (`wav.rs`): an output that writes a WAV file, and one that only keeps a checksum of every sample.

**Evidence**
- Tests: every sample of a 16-bit and a 24-bit file reaches the output unchanged and in order; the keys are obeyed and the ceiling holds; a bad file is passed over and the card is not started for it; a WAV written from a decode is the source file byte for byte.
- A real FLAC from the owner's card decodes to exactly the samples Apple's decoder gives (compared on the Mac), and to the same checksum on the player.
- **On the owner's player (2026-12-19):** `dacos play` played 13.5 s of a 44.1 kHz 16-bit FLAC from the card at 45 dB below full volume. The owner heard it and ended it with the Power key. No dropouts; decoding took 2.0% of the processor.
- Decode speed on the player: CD-quality FLAC 46 times as fast as it plays; a 44.1 kHz MP3 14 times.

**Not built, against the design in [software-architecture.md §8](software-architecture.md#8-audio-engine-dacos-audiod)**
- It is one thread: decode a block, write it. No read-ahead of the file, no separate output thread, no real-time priority. A slow card read would be heard.
- No gapless joins; the card is reopened when the format changes and prepared again when it does not.
- No play is logged. Seeking, resume, shuffle and repeat do not exist.
- The volume changes in jumps of one step (half a decibel to 2 dB), not a ramp, and is not remembered. Nothing limits it unless `--max-volume` is given: there is no setting for a limit yet, and 100 is the DAC's full output.
- MP3 output differs in its last bits between the Mac and the player (rounding in the decoder); FLAC does not.
- Not heard or measured: left and right, clicks at start and stop, 24-bit and rates above 44.1 kHz, the 3.5 mm jack, and anything bit-perfect at the jack.
- The stock player keeps the sound device for about 30 s after its own music is paused; until then `dacos play` reports that the device is in use.

---

## 3. Requirements, one by one

IDs and priorities are from [PRD §5](PRD.md#5-functional-requirements). **None of these has been verified on the device.**

### 3.1 Safety and installation

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-SAFE-1 | Partition-dump script over ADB | P0 | Done (run on the owner's unit) | `os/backup/dump-partitions.sh`. Run 2026-12-18: seven partitions, 125 MiB, in 55 s; every 2 MiB piece compared by MD5 on both sides, each partition read a second time on the player and compared, SHA-256 recorded. No automated test (it needs the player). |
| FR-SAFE-2 | Rescue `v1.upt` from the unit's own dump, tested once | P0 | Not started | Needs FR-SAFE-1 and the device. |
| FR-SAFE-3 | Run from the microSD with fallback to stock | P0 | Not started | |
| FR-SAFE-4 | Never write `uboot`, `kernel2`, recovery rootfs, `ota` | P0 | Holds trivially | No DACOS code touches the device yet. The two flashes so far (2026-12-18) went through the stock updater, which writes `kernel`, `rootfs` and, itself, the `ota` flag last; the backup shows `kernel2` still equal to `kernel` and the flag reading `ota:kernel`. Must be enforced in the tooling when it exists. |
| FR-SAFE-5 | `.upt` packer | P1 | Done (run on the owner's unit) | `os/upt/upt.py` unpacks, checks, rebuilds and packs. The owner's player accepted and booted a file it packed (2026-12-18). It packs a kernel and a root filesystem it is given; building a DACOS root filesystem is separate and not started. No automated test (the vendor files cannot be in the repository). |

### 3.2 Playback

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-PB-1 | Bit-perfect FLAC on wired outputs | P0 | Partial | `dacos play` plays FLAC from the card: decoding is bit-exact (compared with Apple's decoder and between the Mac and the player), the card is opened at the file's rate and width with no conversion, and volume is set in the DAC. Heard by the owner. That what leaves the jack is bit-perfect has not been measured, and only 44.1 kHz 16-bit has been played. |
| FR-PB-2 | ALAC, WAV, AIFF, MP3, AAC, Vorbis | P1 | Partial | MP3 and WAV decode (MP3 checked on the player by decoding, not by ear). ALAC, AIFF, AAC and Vorbis are not enabled. |
| FR-PB-3 | Gapless; click-free rate changes | P0 | Not started | |
| FR-PB-4 | Queue, shuffle, repeat; resume after reboot | P0 | Model only | The fake player has a queue with next, previous, seek and stop-at-end. No shuffle, repeat or resume. |
| FR-PB-5 | Hardware volume with a cap and per-output memory | P0 | Partial | Real since 2026-12-19: `dacos play` sets the DAC's own volume in steps (1.5 dB each at first) under a ceiling, from the player's volume keys. No memory of the level, no ramp, one output. The interface's fake player still has its own 0–100 volume. The scale is 0 to 100 and a volume bar with the number shows when the keys are pressed (2026-12-19; on the player the owner said "Volume feels right"). The limit is an option of the command, off by default in `dacos run`; no setting for it, no memory of the level. |
| FR-PB-6 | Output selection as a setting | P0 | Not started | "Output" is a dead row in Settings. |
| FR-PB-7 | Playback survives a UI crash | P0 | Not started | The two-process split exists only in the design. |
| FR-PB-8 | Every play logged from day one | P0 | Partial | `dacos run` writes every play to the log on the card as it ends, with its ending, where it was played from and whether it was chosen (2026-12-19; tested on the Mac, and **on the player once: four plays by the owner, read back the same on the Mac**). Not covered: no play has run to its end on the player; the player's clock is unset, so its plays are undated; `dacos play` logs nothing; the play in progress is lost if DACOS is killed; the output socket is not recorded; no backup of the log. |
| FR-PB-9 | Bit-perfect / DSP indicator; ReplayGain; EQ | P2 | Not started | |
| FR-PB-10 | USB digital out; USB-DAC mode | P2 | Not started | |

### 3.3 Library

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-LIB-1 | Index the microSD; incremental rescans; stable ids | P0 | Partial | Scanner with stable ids and incremental rescans is done on the Mac and has read the owner's card over USB (199 files). Not run on the player. A song stored twice keeps both ids and is listed once. **On the player 2026-12-19:** the card was scanned by `dacos run` on the player itself: 199 files in 7.0 s, none unreadable. The index was kept on the RAM disk for the test, not on the card. **Kept on the card since 2026-12-19:** `dacos run` wrote the index to `.dacos/library.tsv` on the card (199 tracks); a second start there, which should open no file again, has not been run. |
| FR-LIB-2 | Browse by artist, album, genre, folder; diacritics-blind prefix search | P0 | Partial | The UI browses artists, albums and songs of a real library index (or the invented one), with a compilation listed under each guest artist too. No genre or folder browsing, no search. Diacritics folding exists in `normalize`. |
| FR-LIB-3 | Tags incl. MusicBrainz ids; art, pre-scaled | P0 | Partial | Tags, ISRC and MusicBrainz recording id are read. No album art at all. |
| FR-LIB-4 | Favourites; hide a track or artist | P0 | Partial | The recommender obeys like and hide records. No UI action creates them. |
| FR-LIB-5 | Non-Latin tags displayed correctly | P1 | Done, on the device, for the scripts in the owner's library | The library has Hebrew (66 of 199 tracks) and a little Cyrillic (2). Hebrew letters come from a font DACOS carries, are drawn right to left and right-aligned (the owner's choice), and a title too long for its row is cut at its end in reading order, also when it mixes Hebrew and Latin. **The owner looked at their own library on the player's panel on 2026-12-19: "Hebrew looks right."** The test picture on the player, which has no system fonts, is identical to the Mac's. Cyrillic is in the main font and is in that test picture; the owner has not looked at it on the panel. No font for Arabic or CJK: none is in the library, and a library that had them would show blanks. |
| FR-LIB-6 | USB mass-storage transfer | P0 | Not started | Device work. |
| FR-LIB-7 | Playlists (M3U8) | P2 | Not started | |

### 3.4 Interface

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-UI-1 | Home, Library, Now Playing, Queue, Discover, Settings | P0 | Partial | Home, library lists and Now Playing work. Settings is five dead rows. Queue and Discover do not exist. **On the player 2026-12-19:** Home, the library lists and Now Playing run on the real panel with real playback behind them. |
| FR-UI-2 | Everything usable from six buttons with a focus bar | P0 | Done (simulator) | Navigation tests drive every screen with buttons only; golden images show the focus bar. **On the player 2026-12-18:** the owner moved through lists, into a mix and Now Playing and back with the real buttons. |
| FR-UI-3 | Pressed feedback within one frame | P0 | Partial | Keys act at once. Touch inside lists shows the pressed state after about 100 ms. On the player, a key press is answered on the panel in 34.6 ms on average: one frame, just over the 33 ms budget. |
| FR-UI-4 | Drill-down with remembered positions; Now Playing reachable from everywhere | P0 | Partial | Each level remembers its focused row and its scroll position (tested 300 rows down a 1,400-row list). By buttons, Now Playing is reachable from Home only; by touch, from the mini player on any list. |
| FR-UI-5 | Finger-tracked scrolling with momentum and bounce | P1 | Partial | Lists scroll by touch through Slint's flickable. No bounce. **On the player 2026-12-19:** lists scroll under a finger (62 drags in the owner's run), and the owner said touch felt right: taps hit what was aimed at. |
| FR-UI-6 | Push/pop with swipe-back; mini player as a sheet | P1 | Partial | Push and pop slides are done. Swipe right goes back, swipe down leaves Now Playing, swipe up from the mini player opens it (2026-12-19; used by the owner on the player). Now Playing rises from the bottom as a sheet and falls away again (2026-12-19; on the panel in the owner's run, not asked about). Neither motion follows the finger. |
| FR-UI-7 | Now Playing: rounded art over blurred art | P1 | Partial | Layout done with placeholder art and a gradient. No real art, no blur. |
| FR-UI-8 | Design scale; dark; one accent | P0 | Done (simulator) | Implemented in `app.slint`. Needs a finger test on the device. |
| FR-UI-9 | Compact rows; large text | P2 | Not started | |
| FR-UI-10 | macOS simulator at 240×320 | P0 | Done | `dacos-sim`, showing real mixes. |
| FR-UI-12 | A start-up film: the logo (the owner's six-petal flower) drawn petal by petal while DACOS starts, then Home | P1 | Partial | Built on the Mac 2026-12-19 (§2.6): the film, its ending on the whole logo, and Home showing through it; in the simulator and at the start of `dacos run` (tests `the_film_matches_its_golden_images_and_gives_way_to_home`, `the_film_runs_until_dacos_is_ready_and_ends_on_the_logo`). Not seen on the player. It plays when DACOS starts, not when the player is switched on: that waits for DACOS to be what the player starts into (FR-SYS-5). The logo appears nowhere else yet. |

### 3.5 Buttons

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-BTN-1 | Default mapping | P0 | Done (tried on the player) | Tested per context. The owner drove the interface with the real buttons for 90 s (2026-12-18): directions right. Whether the mapping is comfortable is still the owner's to say (Q1). |
| FR-BTN-2 | Short Power: screen off, touch locked, buttons live | P0 | Done (simulator) | Screen goes black, touch is ignored, transport and volume still work. On the player the Power key is read, but the backlight is not switched yet: the frame goes black and the light stays on. |
| FR-BTN-3 | Short, long, double, repeat presses | P0 | Partial | Short, long and repeat are done, and work from the player's real keys. No double press. |
| FR-BTN-4 | Remapping stored as TOML | P1 | Not started | |

### 3.6 Daily Mixes

| ID | Requirement | Pri | Status | Detail |
|---|---|---|---|---|
| FR-MIX-1 | 3–6 mixes of about 50, each a taste cluster of albums | P0 | Done (synthetic) | On one real library (158 songs, no history) the mixes are coherent but short, 7 to 27 tracks, and can be fewer than three when fewer kinds of music are related. |
| FR-MIX-2 | Daily refresh after 04:00; identical if regenerated | P0 | Partial | The day turns at 04:00 local time; regeneration at any hour of the day is identical, even after more listening; the mixes are saved and reused until the next day (all tested). `dacos run` does this at each start and keeps the mixes on the card (2026-12-19, tested on the Mac). Nothing schedules the refresh at 04:00, and the clock on the player is unset, so its "day" is not the real one. On the player the mixes were built and kept once (2026-12-19); a second start that reuses them has not been run there. |
| FR-MIX-3 | Three pools, 15% Unheard floor, Adventurousness | P0 | Done (synthetic) | The setting exists as a parameter; no UI for it. |
| FR-MIX-4 | Artist and album caps; no track in two mixes; artists 4 apart | P0 | Done, with a change | The album cap doubles for known music when the Familiar quota cannot be met otherwise; both caps double as a last resort for a thin taste. Unheard music keeps the normal album cap except in that last resort. |
| FR-MIX-5 | Works on tags and history alone | P0 | Done (synthetic) | Also on history alone, for a library with no tags: albums are then grouped by which artists are played together. |
| FR-MIX-6 | Works with no history | P0 | Done (synthetic) | Library Mixes. |
| FR-MIX-7 | Feedback shapes the next refresh; hide and not-for-this-mix act at once | P0 | Partial | The next refresh obeys skips, likes, hides and not-for-this-mix. Skips made on the player now reach the log, so they reach the next refresh (2026-12-19, on the Mac). Likes and hides have no screen; acting at once is not built. |
| FR-MIX-8 | Audio similarity, style names, tempo/energy/key sequencing | P1 | Not started | Needs `analyze`. |
| FR-MIX-9 | Mixes keep slot and name | P1 | Done (synthetic) | Slots are stable and a slot keeps its title between weekly clusterings (tested over ten days). Titles come from genre tags for now; style names are FR-MIX-8. The "stable on 80% of days" target needs real use. |
| FR-MIX-10 | "Why this track?" | P1 | Done (simulator) | Now Playing shows the stored reason for a track started from a mix. Weak spot: with tag-only similarity, "New · like *track*" names the mix's strongest track for most same-genre picks, so it says little until audio similarity exists. The track named is always one that has been played, never the pick itself; with no history the line is "New to you" (fixed 2026-12-18). |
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
| (added) | `mixes` | — | Done (synthetic) | Not in the PRD list; prints the day's mixes with reasons. |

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
| P0 | 14 | 15 | 8 | 37 |
| P1 | 4 | 5 | 14 | 23 |
| P2 | 0 | 0 | 7 | 7 |
| **All** | **18** | **20** | **29** | **67** |

"Done" here includes FR-SAFE-4 (holds trivially) and rows done on synthetic data or in the simulator only. The three companion commands added outside the PRD list are not counted. Recount this table from the rows above whenever a status changes.

---

## 4. Goals

From [PRD §3](PRD.md#3-goals-and-non-goals).

| # | Goal | Status | Where it stands |
|---|---|---|---|
| G1 | Never brick the device | Not started | Nothing has been written to the device, and nothing protects it yet either. Stage 0 is the work. |
| G2 | Bit-perfect wired playback | Not started | |
| G3 | Feels like an Apple product | Partial | In the simulator: buttons-only navigation, the design scale, slide transitions. The frame-rate and one-frame-feedback targets can only be judged on the device. |
| G4 | Daily Mixes worth playing | Partial | The engine exists and its mixes can be browsed and played through in the simulator, with names and reasons. Whether they are worth playing can only be judged on real listening: the skip-rate and name-stability targets need real use. |
| G5 | Weekly discovery | Not started | |
| G6 | Fits the device | Unknown | On the Mac the daily job is far under budget. Memory and speed on the player are unmeasured. |
| G7 | Battery no worse than stock | Not started | |
| G8 | Private | Holds so far | Nothing sends anything anywhere. `data/` is git-ignored for personal history. |

---

## 5. Performance targets

From [PRD §6](PRD.md#6-non-functional-requirements). **First measurements on the player: 2026-12-18, `dacos selftest`, off-screen, with the stock system running beside it.** Nothing has been measured on the panel or with audio.

| Target | Value | Measured |
|---|---|---|
| RAM for all of DACOS, radios off | ≤ 30 MB | Not measured |
| Root filesystem image | ≤ 45 MiB | No image exists |
| Play → sound | ≤ 300 ms | No audio |
| Key or touch → feedback | ≤ 33 ms | **Met on the player (2026-12-19): 23.4 ms on average from a key or a finger going down to the answering frame on the panel** (111 presses and touches, slowest 45.4), with real playback running. It was 34.6 ms before the speed work. |
| Full-screen redraw | ≤ 25 ms | On the panel, in the owner's five-minute run with touch and playback (2026-12-19): 20.7 ms on average for a changed frame over 1,627 frames, of which the page flip is a fixed 16.8 ms. The slowest, the first frame of a slide, 61 ms. |
| Transitions | ≥ 30 fps | On the panel in the owner's run (2026-12-19): 42 of 1,627 frames (2.6%) took longer than 33 ms. Those are the first frame of a slide, which draws the new screen in full. |
| UI process memory | ≤ 10 MB | On the player: 7.4 MB peak for the recommender and the interface together in one process (1,411 tracks). 8.5 MB with the build for speed (2026-12-19). **The whole of `dacos run` (interface, library, mixes and the audio thread) held 8.6 MB on the player.** **9.2 MB** in the self-test on 2026-12-19, with the Hebrew font loaded: still under the target, with less room. |
| Daily mix job, 50,000 tracks | ≤ 15 s, ≤ 3 MB | Not measured at that size on the player. Measured there: 348 ms for 1,411 tracks and 3,011 plays, against 13.7 ms on the Mac, so the player is about 25 times slower. The Mac takes about 0.29 s for 50,000 tracks, which puts the player near 7 s by that ratio: an estimate, not a measurement. Heap: not measured separately. **Since 2026-12-19 (built for speed): 258 ms** for the same library on the player, about 19 times the Mac. |
| Underruns in a 24 h soak | 0 | No audio |
| Cold boot | No worse than stock | Not measured |
| Battery, wired FLAC | Within 10% of stock | Not measured |

---

## 6. Roadmap stages

From [PRD §8](PRD.md#8-release-plan).

### Stage 0: Safety net — Not started (waiting on the owner and the backup kit)

- [x] Confirm the SoC, firmware version and module names on the unit. Read over ADB 2026-12-18: machine `ingenic,x1600_halley6_module_base`, XBurst with FPU, `mips32r2`, kernel `4.4.94+ #245` built 2025-08-13, firmware 1.1, 30 modules loaded. The chip's printed marking (X1600 or X1600E) has not been looked at.
- [x] Root ADB. Working since 2026-12-18: `adb devices` shows `ingenic_2233` (USB `18d1:d002`) and the shell is `uid=0`. There is no route without a flash on this unit (the About taps lead to a developer mode without ADB; the USB-mode menu is hidden), so it was done by flashing the maker's 1.1 with `etc/init.d/T90adb` renamed to `S90adb`, following [first-flash-plan.md](first-flash-plan.md). The first update attempt failed part-way and the updater started again by itself and finished. While ADB is on, the card does not appear on the Mac as a drive.
- [x] Dump and hash all seven partitions; keep the dumps off the device. Done 2026-12-18 with `os/backup/dump-partitions.sh`, into `data/backup/2026-12-18-fw1.1-adb/` on the Mac (git-ignored). Checked: `kernel` holds the maker's 1.1 kernel byte for byte, `rootfs` holds the patched image byte for byte, `kernel2` equals `kernel`, the recovery system is a valid squashfs built 2025-08-13, `userdata` is a UBI image. **Still to do by the owner: a second copy somewhere other than this Mac.** The dump is of the patched system; the factory `rootfs` is the maker's published 1.1 image.
- [ ] Build a rescue package the unit's own recovery accepts
- [x] Rehearse Power + Volume Up recovery with a deliberate stock reflash. Done by the owner 2026-12-18: the maker's unmodified 1.1 from the card, entered with Power + Volume Up from off; the update screen ran and the player came back on 1.1. The card's contents were copied to the Mac first.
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
- [x] Show real recommender output in the simulator (invented listener by default; your own library and event log with `--library` and `--events`)

**Exit: "Replay beats the baselines; core screens navigable with six keys."**
- Core screens navigable with six keys: **met** in the simulator.
- Replay beats the baselines: **not met, and not yet testable.** It has only run on an invented listener. There the mixes beat Random (38% recall against 14%) and trail Activation only (77%), Most recent (74%) and Top played (78%). For a listener who replays a few favourites that is expected, because replay cannot credit the unheard picks, but it is not a pass. Artist-level recall was 99.7% for every method, so it decided nothing.

### Stage 2: Spikes on the stock system — Started: S2 runs on the device; the others not begun

See §7.

### Stage 3: DACOS from the microSD — Not started

- [ ] The microSD hook (the one `rootfs` write)
- [ ] `dacos audiod`: decode, ALSA output, volume, transport keys, event logging
- [ ] `dacos shell`: the UI on the framebuffer with evdev input
- [ ] Library scan on the player
- [ ] `dacos rec` run daily, with saved cluster state and mixes (the job and the saved file exist and are tested on the Mac in `dacos-daily`; the applet and its schedule do not)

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
| S2 | Toolchain: hard-float MIPS hello-world, then compile-check the crates | Done for what exists | With a pinned nightly and `-Zbuild-std`, all seven on-device crates compile, generate code and link. **Run on the owner's player 2026-12-18** (`dacos selftest` from its RAM disk, stock system running beside it): the three checksums equal the Mac's, and the home frame it drew is the Mac's pixel for pixel. So floats, atomics, the allocator, threads and the C library agree on this processor for everything the self-test touches. Still unchecked on this target: `symphonia`, bundled `rusqlite`, `alsa`, `rustls`. |
| S3 | Hardware interfaces: framebuffer, input, ALSA without the stock player | Partial | **Done on the owner's unit with the stock player frozen beside it:** the framebuffer with page flips (`dacos fbdemo`), the six buttons (`--live`), and, on 2026-12-19, sound: a test tone played with the stock `aplay` through ALSA device 0 after setting the mixer by hand, heard by the owner through the 4.4 mm jack, louder at each lower volume setting. **Not done:** sound from DACOS's own code (nothing in the repository opens the sound device yet), touch, anything with the stock player gone altogether, and rates above 44.1 kHz. **2026-12-19, later the same day:** sound from DACOS's own code too (`dacos play`, a FLAC from the card, heard by the owner). **Touch too (2026-12-19):** the touch panel is read and drives the interface on the player. |
| S4 | Budgets: decode CPU, dot-product speed, card read speed, log scan time | Partial | **Decode CPU measured on the player (2026-12-19):** CD-quality FLAC decodes 46 times as fast as it plays (2% of the processor), 44.1 kHz MP3 14 times (7%). The planning estimate was low single digits for CD FLAC. Not measured: 24-bit and high-rate FLAC, dot products, card read speed, log scan time. |
| S5 | UI stack on the device: redraw time, slide frame rate, tearing, scripts, memory | Not started | The Mac half is done: Slint's software renderer works at 240×320 with a custom platform, and it builds and links for MIPS. `dacos selftest` will give the first redraw, slide and memory figures on the unit. **On the player 2026-12-18, off-screen:** the renderer produces the same frames as the Mac; start-up plus first frame 52 to 74 ms, a slide frame 2.8 ms, a list step with redraw 15.5 ms, 7.4 MB peak. Not done: the panel itself (push time, tearing), touch and keys, and text in scripts the embedded font lacks. **On the panel 2026-12-18:** a still frame seen by the owner; then `dacos fbdemo`, 12 s of the scripted interface, 24.2 ms a frame on average with a fixed 16.8 ms flip, 16% of frames late. The flip is refused while the stock system has the screen asleep, and waking it from software works. A second run of 30 s was **watched by the owner: smooth, and it looked right** (155 frames, 24.1 ms on average, 11% over 33 ms, no tearing or stutter reported). Not done: touch and keys, scripts the embedded font lacks, memory with the real shell. Status: **Partial**. **Keys (2026-12-18):** the owner drove it with the six buttons for 90 s; press to picture 34.6 ms on average. Touch still not read. **2026-12-19, after the speed work:** the tour on the panel averages 21.4 ms a frame with 7% late; a list step is 10.2 ms off-screen. **With touch and real playback, 2026-12-19:** five minutes driven by the owner, 20.7 ms a frame, 2.6% late, 23.4 ms from press to picture. |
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
| Similarity from what is played together (artist level) | Done (synthetic) | Brought forward from v2. |
| Agglomerative clustering, weekly, hysteresis, slot matching | Done | |
| Three pools, caps, Gumbel sampling, reason codes, ordering by anchors and artist spacing | Done | |
| History import | Done (synthetic) | |
| Replay and report | Done (synthetic) | |
| MusicBrainz id and genre lookup for untagged files | Not started | |
| Clock set at sync | Not started | |
| Cold start: Library Mixes | Done | |
| Daily job with state carried from day to day (clusters, recent mixes), saved to a file | Done (synthetic) | `dacos-daily`. |
| Mix names from genre tags; reasons as text | Done (synthetic) | `dacos-daily`. Style names wait for v1. |
| Cold start: recently-added bonus | Not started | |
| **Done when:** replay beats random, top-played and most-recent on artist-level recall | **Not met** | Inconclusive on synthetic data (see Stage 1). |
| **Done when:** daily job < 15 s and < 3 MB on the player | **Not measured** | |

### v1: audio from the Mac — Not started

Analyzer; golden test; float cache; sidecars (`vec64.i8`, `feat.bin`, `knn.bin`, `albumvec.i8`, styles); blended audio + style + co-play similarity; style names; kernel-density taste on audio; calibration on sub-styles; outro→intro sequencing with an energy arc; gapless-pair protection; neighbour priors for unheard tracks; on-player DSP fallback; Track Radio and Album Radio.

### v2: graph, bandits, discovery — Not started

Track-level co-play edges (the artist-level part is in v0); Thompson sampling on pool quotas; live skip-aware reordering; "right now" shelf from daypart and output route; discovery pipeline with a 300–600 item pool; wishlist round trip; optional ListenBrainz account mode; interleaving harness (the log already carries a variant id and `report` already groups by it).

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
| A day's mixes are scored as of the start of the day (04:00), not the moment they are built | Built at noon and again at three, the mixes differed slightly, which FR-MIX-2 forbids. |
| v0 names a mix from genre tags: at most 18 characters, a second genre only if both fit, untagged albums counted against a genre, same-genre clusters told apart by decade | Two-genre titles were cut off on the 240-pixel screen, and one tagged album named a cluster of untagged ones. |
| Clusters are saved as one track from each album | Album numbers change when the library changes; track ids do not. |
| Co-play was brought forward from v2 into v0, counted between artists rather than albums | A library built from a streaming history has no tags, and then nothing else links two artists. Album pairs are too sparse for one listener. |
| The number of clusters is scored without pairs of albums by one artist | In an untagged library those pairs were the only strong similarity, and the clustering settled on one-artist groups. |
| Plays from the player's own mixes do not count as co-play | Otherwise the recommender would confirm its own grouping. |

### Open findings

| Finding | Status |
|---|---|
| On the synthetic replay, mixes were 39% familiar / 4% rediscover / 45% unheard / 12% filler against a 55 / 20 / 25 target | Open. For that listener the limit is the artist cap (four known artists × seven tracks). Whether that is a fault is the owner's call; the setting is `artist_cap_share`. To be re-read on real history. |
| Valuation does not beat a constant guess on the synthetic replay (0.539 against 0.514) | Expected there (every track has the same finish rate). To be re-read on real history. |
| Pool quotas must not be tuned on replay | Standing rule (replay cannot credit unheard picks). |
| A library with no genre tags got arbitrary clusters (one mix of 50 from 20 albums, three of 8 from 2 each) | **Fixed for listening that has a pattern.** With all tags removed, the invented listener's five tastes come out as five mixes, each one taste. Limits: a listener who picks styles at random in every sitting still gets arbitrary (though even-sized) mixes, as the synthetic stand-in data shows; music by artists never played cannot be reached without tags; untagged mixes are only numbered. How much pattern real listening has is unknown. |
| On the invented listener each mix is about 40–55% new-to-you tracks | Same cause as the first finding: four known artists per taste and the artist cap. To be re-read on real history. |
| A song stored twice is offered twice | **Fixed 2026-12-18** (found on the first real library: 40 of 139 picks were the second copy of a song already in the same mix). Copies are recognised in `dacos-library`. On the same card afterwards: 41 copies recognised, 100 picks, 100 distinct songs. Tests: `a_song_stored_twice_is_listed_and_offered_once`, `mixes_saved_before_copies_were_recognised_still_show_each_song_once`. Not covered: the same song on two albums. |
| With no listening history, the reason line names the song itself | **Fixed 2026-12-18** (found on the owner's card: 56 of 139 picks read "New · like X" on X itself, and 37 more named their own copy). "Like X" is now given only when X has been played and is not the pick; otherwise the line is "New to you". On the card afterwards all 100 picks read "New to you". Tests: `with_no_history_the_library_itself_is_clustered`, `every_mix_explores_what_is_owned_but_unplayed`, `no_history_gives_library_mixes_over_the_whole_collection`. |
| Mixes take in music that is like nothing else in them | **Fixed 2026-12-18.** Found on the owner's card (62 albums, 21 genres): "Israeli Rock" held Nina Simone, Tiësto and Stan Getz. Cause: every album had to land in some cluster, so an album that was the only one of its genre went wherever the release years matched. Now an album joins a cluster only if it is at least 0.12 like it, and is otherwise left out; related genre names count as related (genre families). On the card afterwards: five mixes (Rock, Jazz, Pop, Alternative, Metal), every pick of the mix's genre family except two that are there through their artist; 41 albums clustered, 21 left out. Not a library fault and not fixed: wrong tags in the files. Tests: `music_that_is_like_nothing_else_is_left_out_of_the_mixes`, `albums_that_are_like_nothing_else_are_left_out`, `more_unrelated_tastes_than_slots_leaves_the_lightest_without_a_mix`, `reassign_leaves_out_an_album_that_is_like_no_cluster`, `a_genre_belongs_to_the_family_its_last_word_names`. Synthetic tagged replay unchanged (recall 38.3%, NDCG 0.401). |
| Music left out of every cluster is in no mix | Open, by design for now. On the owner's card that is 21 of 62 albums (Electronic, Indie, Latin, Trip Hop and others with one or two albums each): 80 of 158 songs are in a mix on a given day. They are still in the library lists. A mix for the leftovers, or audio similarity (v1), would bring them in. |
| Mixes are short on a small library | Open. With 158 songs the mixes are 7 to 27 tracks (target 50); the artist and album caps bind. |
| Clusters saved by an older build are kept for up to a week | Open, minor. The saved file has no mark of which rules made its clusters, so after a change to the clustering the old clusters are only re-assigned until the weekly clustering. Deleting `today.tsv` forces it. |

---

## 9. Interface plan

| Item | Status | Detail |
|---|---|---|
| Design scale (4 px grid, 44 px rows, 28 / 17 / 13 / 12 px type) | Done | |
| Dark theme with one accent | Done | Accent `#3ddc97`. |
| Inter typeface, three weights | Done | Rasterised at run time. |
| Status bar | Done | Clock, play mark, battery. |
| Volume bar | Done | Takes the status bar's place for 1.5 s when a volume key is pressed: a track and the number, 0 to 100. On the player 2026-12-19: "Volume feels right" (the owner). Display only. |
| Start-up film | Partial | The logo drawn petal by petal while DACOS starts, completed and held, then Home showing through it. Mac 2026-12-19; not seen on the player. |
| Home with large title and mixes | Done | The day's real mixes, by name. |
| Drill-down lists | Done | |
| Focus bar for buttons, hidden on touch | Done | |
| Now Playing | Partial | Placeholder art. |
| Mini player | Done | Opens Now Playing as a sheet, by a tap or a swipe up. |
| Push / pop slide with parallax, status bar fixed | Done | |
| Instant feedback on key-down | Done | |
| Instant feedback on touch-down | Partial | About 100 ms inside lists. |
| Momentum and rubber-band scrolling | Not started | |
| Swipe-back | Partial | A swipe right goes back, recognised under the finger after 40 pixels. The slide then plays by itself; it is not bound to the finger and cannot be cancelled by dragging back. Used by the owner on the player 2026-12-19. |
| Rounded art with a cached shadow | Partial | Rounded, no shadow. |
| Blurred, darkened art background | Not started | |
| Mini player rising into a sheet | Partial | Now Playing rises from the bottom over the list and falls away (2026-12-19, on the Mac). It is the whole screen moving: the mini player does not grow into it, the corners are square, nothing dims behind, and it does not follow the finger. |
| Collapsing large title | Not started | |
| Scrubber that thickens when grabbed; seeking by touch | Not started | The scrubber only displays. |
| Fast-scroll letter overlay | Not started | |
| Queue screen | Not started | |
| Discover screen with QR | Not started | |
| Settings that do something | Not started | |
| Like / hide / not-for-this-mix actions | Not started | |
| "Why this track?" | Done | In Now Playing's header, for tracks started from a mix. |
| Search | Not started | |
| Real album art pipeline | Not started | |
| Windowed lists for large libraries | Done | The renderer holds 16 rows and is given one new row per scroll step. The view model still builds a whole page in memory. |
| Scroll position remembered per level | Done | |
| Non-Latin text | Not started | |
| Button remapping | Not started | |
| Double press | Not started | |
| Device host (framebuffer + evdev), tearing handling | Not started | |
| LVGL fallback | Not needed so far | Triggered only if spike S5 fails. |

---

## 10. What has and has not been verified

| Thing | Verified how | Not verified |
|---|---|---|
| Event log format | Byte-exact tests | Read back after a year of real use |
| Play logging | On the Mac: a queue played through the real playback thread into a silent output, skipped, replaced and closed, and the log file read back; the mixes built from a written log. On the player: four plays by the owner in one run, and the card's log read back on the Mac, byte for byte | A play that runs to its end on the player, and a second start there that reads the log; a power cut while writing to the card; a week of real listening feeding the mixes |
| Recommender | Synthetic libraries and listeners; one real library with no history; the invented library on the player (same mixes as the Mac, 348 ms) | Real listening; a large library on the player |
| Scanner | Generated WAV and FLAC files tagged by the same library; one run on the owner's exFAT card over USB (199 FLAC and MP3 files tagged by another program, all read; 41 second copies recognised) | A large collection; more tagging programs; the player reading its own card |
| History import | Synthetic exports in all four formats | Any real export |
| Replay and report | Synthetic data | Real history |
| Daily job, mix names, saved mixes | An invented library and listener; ten days carried through the saved file; a changed library | Real listening; a real library; the player |
| Co-play similarity | Invented listeners whose sittings keep to a taste, with and without tags; a before-and-after replay on the synthetic tagged library (unchanged) | Real listening, where sittings are messier; a library of real size |
| UI frames | 25 golden images, pixel for pixel (seven of the start-up film), one of them a list of Hebrew titles with three too long for the row; real mixes checked through the rendered interface and looked at by eye; the owner's library, Hebrew titles included, looked at by eye on the Mac; the Hebrew list drawn on the player identical to the Mac's; the owner's own Hebrew titles seen by the owner on the panel (2026-12-19): they look right | Arabic and CJK (no font, none in the library); Cyrillic on the panel itself |
| Simulator window | Opens and exits cleanly in every mode (invented data, own files, another date, no history); captured and measured for scaling (no smoothing; true-pixel mode is one to one) | Driven by hand |
| Device facts in [hardware.md](hardware.md) | Read from other people's repositories | The owner's own unit |
| Build for the player | Compiles, generates code and links on the Mac; the executable's header, libraries and glibc versions were read; **runs on the owner's unit: three checksums and one whole frame equal to the Mac's** | Anything that touches hardware |
| Firmware tool (`os/upt/upt.py`) | On the maker's 1.1 and 1.2 files: every MD5 checked on unpack; an unchanged rebuild of the root filesystem is byte-identical to stock for both; a repack holds the same 82 files; the patched 1.1 differs in one name out of 3,973 entries | No automated test (the vendor files cannot be in the repository). Whether the player's updater accepts the result |
| Anything on the player | The update path, the emergency entry, ADB, the backup and `dacos selftest`, each by a run on the owner's unit (2026-12-18) | The panel, input, audio, radios, power, and DACOS as the running system |

---

## 11. Waiting on the owner

| What | Why it matters |
|---|---|
| Request the listening-history exports and put them in `data/` (Spotify can take up to 30 days) | Unblocks spike S7 and the Stage 1 exit. |
| Have the player in hand, charged, with its firmware version noted | Unblocks Stage 0. After the backup, the first DACOS code to try is `dacos selftest` (it touches no hardware); its checksums are compared with the Mac's. |
| Point `scan` at real music files when there are some | Done 2026-12-18 for the card in the player (199 files, index in `data/library.tsv`). A larger collection would be a harder test. |
| Say what the folders under `Playlists/` on the card are for | Their 44 files are copies of songs under `Artists/` (41 of them exact). DACOS now lists each such song once. Still to decide: whether those folders should show up as playlists (FR-LIB-7). |
| Try the simulator by hand (`cargo run --release -p dacos-sim`) | The window has not been driven by a person, and it now shows real mixes to judge. |
| Once history is imported, look at your own mixes: `dacos-sim --library data/library.tsv --events data/history.log` | The first look at the recommender on real listening, and the first real test of grouping by what is played together (a stand-in library has no tags). |
| Decide whether mixes that are about 45% unheard are acceptable for a narrow listener | Governs the artist cap. |
| The PRD's open questions (below) | |

### Open questions from the PRD

| # | Question | Status |
|---|---|---|
| Q1 | Is the default button mapping comfortable? | Open; needs the device or at least the simulator tried by hand. |
| Q2 | Will DACOS ever be published? | Open. Decides whether GPLv3 (Slint), CC BY-NC-SA (Essentia models) and vendor modules matter. |
| Q3 | Which non-Latin scripts are in the library's tags? | Answered 2026-12-18 from the card: Hebrew (66 of 199 tracks) and a little Cyrillic (2); no CJK, no Arabic. Cyrillic is in the embedded font. Hebrew has its own embedded font since 2026-12-19, draws right to left without system fonts, long titles are cut at the right end, and right-to-left lines are right-aligned (the owner's choice). |
| Q4 | Which history exports exist? | Answered 2026-12-18: all four (Spotify, Last.fm, ListenBrainz, Music.app). Music files: 199 on the player's card as of 2026-12-18. The stock system also keeps play counts on the card (`.temp/most_played.db`: a count per song, no dates); no importer reads it. |
| Q5 | ListenBrainz: token only, or submit listens? | Open. |
| Q6 | Stay on the stock kernel? | Open; not urgent. |
| Q7 | Does the player keep time across power-off? | Open. One observation 2026-12-18: three and a half minutes after a restart the system clock read 1 March 2020, so either it was never set or it is not kept. Not yet told apart. |

---

## 12. Risks

From [PRD §9](PRD.md#9-risks). None has been retired yet.

| Risk | Status |
|---|---|
| Device facts come from hobby repositories | Open until Stage 0. |
| USB boot-ROM unbrick unverified; its tool has no macOS build | Open. |
| Firmware 1.3's recovery refuses the published 1.2 file | Open until the rescue package is built. |
| ADB on the V1 may need a firmware flash, and the backup needs ADB | **Closed 2026-12-18.** The flash was done as planned in [first-flash-plan.md](first-flash-plan.md): a rehearsal with the maker's own 1.1 through Power + Volume Up, then the patched 1.1. ADB works and the full backup exists. What it cost: one write without a backup, and a first update attempt that failed part-way before the updater's own retry went through (cause not known; a bad read from the card is the likely one). Still standing: the USB rescue is untried and needs a Windows or Ubuntu PC, and **the unit should not be updated by OTA** (1.3 is not published and a 1.3 unit refused the 1.2 file). |
| Closed audio stack (codec set-up, 8 MiB contiguous buffer, no jack detect) | Mostly answered 2026-12-19: the kernel drivers do the codec set-up, so plain ALSA with five mixer controls makes sound; the owner heard a test tone. The 8 MiB buffer is something the stock player itself opens (`/dev/sa_hgl_dma`); the test tone was played by a program that never touched it. Still true: no jack detection (the stock player always uses one port for both jacks), the volume controls cannot be read back, and nothing has been tried without the stock player in memory. |
| Rust Tier 3 on an unmaintained LLVM backend | Answered for today's code: it compiles, links and **runs correctly on the player** (2026-12-18: recommender and renderer give bit-identical results to the Mac). Open for the crates not yet in the build (audio decoding, database, TLS) and for each move of the pinned nightly. |
| 64 MB of RAM with radios on | Open. First data 2026-12-18: with the stock player running, about 19 MB is available; the DACOS self-test peaks at 7.4 MB (no audio, no database, small library). |
| Slint unproven on MIPS; western-script text only | Mostly answered for building: it works on the Mac and compiles and links for MIPS (once the system font library is loaded at run time instead of linked). Open: running on the device and its speed there. Non-Latin text is now a known gap, not an unknown: a third of the owner's library is Hebrew. Since 2026-12-19 DACOS carries a Hebrew font and Slint shapes and orders the text itself, the same on the player as on the Mac, so the `fontdue` route is not needed for Hebrew (see FR-LIB-5). The pre-rendered-glyph fallback would need the icons redone as images. **It runs on the player (2026-12-18):** frames identical to the Mac's, with no system font library present. |
| Tearing-effect signal unknown | Mostly answered 2026-12-18: the owner watched 30 s of slides and scrolling drawn with page flips and saw it smooth, with no tearing. A flip blocks for 16.8 ms every time, one 60 Hz frame. Whether the driver waits for the panel or the transfer just takes that long is not known, and does not need to be for now. |
| Bluetooth on a 4.4 kernel | Open until spike S8. |
| Battery life and suspend | Open. |
| Recommender budgets are arithmetic; single-user methods unvalidated | Open. Complexity looks right on the Mac; the player and real listening are untested. |
| ListenBrainz access rules | Open; nothing calls it yet. |
| Licences if published | Open; see Q2. |

**New since the PRD**

| Risk | Status |
|---|---|
| The parsers for Last.fm, ListenBrainz and Music.app were written from documentation | Open until run on real exports. |
| Tag reading tested only on files this project generated | Answered for one collection (the owner's card, 199 files, all read, 2026-12-18). Open for larger collections and other tagging programs. |
| The stock system's glibc (2.22) is older than the floor Rust documents for this target (2.23) | Answered for the current binary: it needs symbol versions up to 2.18 only. Re-check with `os/build-mips.sh` as dependencies are added. **Confirmed by running on the player's glibc 2.22 (2026-12-18).** |
| The MIPS build's float ABI or NaN encoding may not match the stock system's | **Answered 2026-12-18** from the maker's 1.1 image: `hiby_player` and `libc` are O32, hard-float (FP32), legacy NaN, MIPS32r2, the same as the DACOS build. Running it on the unit is still the proof. |
| A pinned nightly toolchain will age | Accepted. It is pinned because MIPS gets little upstream testing; moving it is a change to verify. |

---

## 13. Dependencies and licences

| Crate or asset | Used by | Licence | Note |
|---|---|---|---|
| `slint`, `slint-build` 1.19 | `dacos-ui` | GPLv3 (the free option chosen) | Only binds if DACOS is distributed. |
| `minifb` 0.29 | `dacos-sim` | MIT or Apache-2.0 | Mac only. |
| `png` 0.18 | `dacos-sim`, `dacos-ui` tests | MIT or Apache-2.0 | |
| `libc` | `dacos-sim` | MIT or Apache-2.0 | Local time and the UTC offset. |
| `fontique` 0.12 (already a Slint dependency; named directly for one feature) | `dacos-ui`, Linux targets only | MIT or Apache-2.0 | Loads the system font library at run time instead of linking it. |
| Rust `nightly-2026-12-17` with `rust-src` | MIPS builds only | MIT or Apache-2.0 | Pinned. Mac builds and tests stay on stable. |
| `zig` 0.17 | MIPS builds only, as the linker | MIT | Was already installed. |
| `lofty` 0.26 | `dacos-library` | MIT or Apache-2.0 | Tag reading. |
| `serde`, `serde_json`, `plist` | `dacos-sync` | MIT or Apache-2.0 / MIT | |
| Inter Variable font | `dacos-ui` | SIL OFL 1.1 | Licence file beside the font. |
| Noto Sans Hebrew font (variable weight) | `dacos-ui` | SIL OFL 1.1 | Licence file beside the font. Taken from the `cosmic-text` crate already on the Mac; nothing downloaded. |

`dacos-events`, `dacos-rec`, `dacos-ui-model` and `dacos-daily` have no outside dependencies of their own.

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
| 2026-12-18 | `67c757e` | Simulator: checked the live window for smoothing (none); added `--scale true` for a one-to-one view on a Retina display; first frames are always sent to work around a blank first frame. |
| 2026-12-18 | `8183727` | Real mixes in the simulator. New crate `dacos-daily`: the daily job (day from 04:00, scored as of its start), state carried between days, the saved `today.tsv`, mix names from genre tags, the catalogue built from a library index, an invented library and listener. Simulator: `--library`, `--events`, `--state`, `--date`, `--rebuild`. `dacos-sync mixes`. UI: reason on Now Playing, lists of any length (48-row window), scroll position kept per level; one golden image re-accepted (Home after going back by touch now returns to where it was). Found: a library without genre tags gets arbitrary clusters. |
| 2026-12-18 | `8183727` | Mixes for libraries without tags. Recommender: similarity from what artists are played together (`coplay.rs`), blended with tags where there are tags; the number of clusters is scored without same-artist album pairs. Used by the daily job and by replay. With all tags removed the invented listener's five tastes are recovered; a tagged library and the synthetic replay are unchanged. |
| 2026-12-18 | `d6351b5` | First build for the player's processor (spike S2, the Mac half). Pinned nightly and `-Zbuild-std`; `os/build-mips.sh`; `zig cc` as the linker. All seven on-device crates compile for MIPS and `dacos` links (7.5 MB, hard-float MIPS32r2, glibc ≤ 2.18). `dacos selftest` added as the first thing to run on the unit. Slint needed its system font library loaded at run time instead of linked. Found: the pre-rendered-glyph fallback does not build without redoing the icons. Nothing has been executed on MIPS. |
| 2026-12-18 | `d6351b5` | No code changed. First scan of real music: the card in the owner's player, read over USB in storage mode (199 files, all read). Mixes built from it and looked at on screen. Found: songs stored twice are indexed and offered twice; reasons that name the song itself; incoherent Library Mixes on a small library; Hebrew in a third of the tags, drawn only through a macOS font. Q3 answered. |
| 2026-12-18 | `d6351b5` | Two faults found on the owner's card, fixed. A song stored twice is recognised (`dacos-library`: `copies.rs`), given to the recommender once, counted once whichever file was played, and listed once; `scan` reports how many copies it saw. A reason no longer names the pick itself or an unplayed track: new reason "New to you" (`Reason::Unheard`, saved as `new` in `today.tsv`). `Kind::subject_is_track` in `dacos-events`. 8 new tests. The player build still compiles; the self-test checksums are unchanged. |
| 2026-12-18 | `f2949c3` | Mix coherence. Clustering no longer forces every album into a cluster: a minimum likeness of 0.12 for merging and joining, albums left out remembered between days (`left_out` in `today.tsv`), the heaviest six of more unrelated tastes, and a fallback to grouping everything when the rule would leave under half the mass clustered. Release years no longer stand in for genre between a tagged and an untagged album. Genre families in `dacos-library`. 7 new tests. Self-test checksums and the synthetic tagged replay are unchanged. |
| 2026-12-18 | `f2949c3` | Stage 0 planning, no code. `adb` installed on the Mac. The owner's unit is on firmware 1.1 and has no test-mode route to ADB. [first-flash-plan.md](first-flash-plan.md) written: what a patched flash would involve, its stop points and what remains unproven. Nothing downloaded or flashed. |
| 2026-12-18 | `f2949c3` | Stage 1 of the flash plan, on the Mac only. `os/upt/upt.py`: unpack, check, rebuild and pack `.upt` firmware. Stock 1.1 and 1.2 fetched from the maker and verified; patched 1.1 built and proven to differ by one file name. From the stock image: the binary format matches the DACOS build, glibc 2.22 and its loader are there, there is no fontconfig, and why the About taps gave no ADB. `squashfs` and `xorriso` installed. Nothing flashed. |
| 2026-12-18 | `f2949c3` | Stages 2 and 3 of the flash plan. The card's 259 files copied to the Mac. The owner reflashed the maker's unmodified 1.1 with Power + Volume Up: the updater ran and the player is back on 1.1. First write to the player, and the emergency entry is proven on this unit. |
| 2026-12-18 | `f2949c3` | Stages 4 and 5 of the flash plan. The owner flashed the patched 1.1; root ADB works. `os/backup/dump-partitions.sh` written and run: all seven partitions on the Mac with hashes, checked against the firmware files. FR-SAFE-1 and FR-SAFE-5 done; tally recounted (17 / 17 / 32). No DACOS code has run on the player yet. |
| 2026-12-18 | `f2949c3` | **First DACOS code on the player.** `dacos selftest` pushed to the RAM disk over ADB and run twice: exit 0, the three checksums equal the Mac's, the home frame identical pixel for pixel; daily job 348 ms, list step with redraw 15.5 ms, slide frame 2.8 ms, 7.4 MB peak. Spike S2 done for what exists; first numbers in the performance table. Nothing installed; the test files were removed. |
| 2026-12-18 | `f2949c3` | **First DACOS pixels on the panel.** A still frame written to `/dev/fb0` was seen by the owner. New applet `dacos fbdemo` (framebuffer, page flipping, a scripted tour, timings; 2 tests) ran on the player: 24.2 ms a frame on average, the flip a fixed 16.8 ms, 16% of frames over 33 ms. Found: the panel is exactly the format the interface renders; the flip is refused while the screen is asleep; waking it through `blank` works. |
| 2026-12-18 | `f2949c3` | **The player's buttons drive DACOS.** `keys.rs` reads the six buttons from the Linux input devices; `dacos fbdemo --live` runs the interface on the panel under them and times press to picture (2 new tests). The owner drove it for 90 s: all six read, directions right, 34.6 ms from press to picture on average, a third of frames over 33 ms. The skip keys' swapped kernel names are confirmed on this unit. |
| 2026-12-19 | `f2949c3` | **Drawing speed, first round.** The release build is now optimised for speed, not size (`opt-level = 3`): on the player the daily job went from 348 to 258 ms and the executable from 7.6 to 8.5 MB. The interface no longer copies its finished frame on every draw. Together, on the player: a list step with redraw 15.5 → 12.7 ms, the slowest slide frame 39 → 33 ms, same checksums. **Not finished:** a smaller row window measured 11.5 ms on average but 18 ms when the window moves; the fix (each row keeps its slot, so moving the window rewrites one row) is designed and not built. The panel timings in §5 are from before this change. |
| 2026-12-19 | `bc69858` | **Drawing speed, second round.** The list gives the renderer 16 rows instead of 48, and each row keeps its slot and carries its own place in the list, so a scroll step rewrites one entry. On the player: a list step with redraw 12.7 → 10.2 ms, steady (slowest 11.1), the slowest slide frame 33 → 27 ms, checksums unchanged. On the panel the scripted tour averages 21.4 ms a frame (24.2 before the speed work) and 7% of frames are late (16% before); only the first frame of each slide still is. The deep-scroll test now checks one row per step and that scrolling down and back gives the same picture. |
| 2026-12-19 | `bc69858` | **First sound made outside the stock player, no code.** With the stock player frozen, a tone played through ALSA device 0 by the stock `aplay` was heard by the owner through the 4.4 mm jack. Learned on the unit: the port numbers (2 is what the stock player uses), that lower volume numbers are louder, the formats the device offers (S16_LE, S24_LE), and that the audio path's FPGA loads without the stock player's help. The first attempts were silent because the plug was not fully in. |
| 2026-12-19 | `bc69858` | **DACOS plays music.** New crate `dacos-audio` (decoding through `symphonia`, the playback loop, the volume scale with a ceiling, the sound card through `libasound` loaded at run time) and the applet `dacos play`. On the player it played a FLAC from the owner's card, heard by the owner, with no dropouts and 2% of the processor spent decoding. FLAC decoding is bit-exact against Apple's decoder and between the Mac and the player. 7 new tests. FR-PB-1, FR-PB-2 and FR-PB-5 are Partial; tally recounted (17 / 19 / 30). It is a first cut: one thread, no gapless, nothing logged. |
| 2026-12-19 | `bc69858` | **The halves joined: `dacos run`.** A playback thread in `dacos-audio` (`service.rs`), a real player behind the interface, the touch panel (`touch.rs`), and one command that scans the card, builds the mixes, shows them and plays what is chosen. The owner drove it on the player for five minutes by touch and buttons: songs played, 23.4 ms from press to picture, 2.6% of frames late, 8.6 MB. The card was scanned on the player for the first time (199 files, 7 s). Found on the way: the input device states the wrong range for the touch panel; the player lists two batteries, one always empty; the stock player holds the sound device for 30 s after a pause. 12 new tests. |
| 2026-12-19 | `bc69858` | **Hebrew letters on the player.** Slint accepts extra fonts only through the `SLINT_FONT_PATH` setting, so `dacos-ui` now carries Noto Sans Hebrew, writes it to the temporary folder at start-up and points Slint at it. New test and kept image for a list of Hebrew and mixed titles; new applet `dacos fonttest`, which draws six such titles off-screen and prints a checksum. On the player (no system fonts) the checksum and every pixel equal the Mac's (`8bd7db050b563be5`); with the font withheld the picture differs (20,372 lit pixels against 23,142). The executable grew from 10.1 to 10.3 MB. FR-LIB-5 moves to Partial: alignment and the cut-off end of mixed titles remain. 267 tests. |
| 2026-12-19 | `dcb36ad` | **Long Hebrew titles are cut at the right end.** Slint shortens a line that is too wide by dropping what sticks out at one side of the picture. In a title that mixes Hebrew and Latin that side is the middle of the text: "אל תלכי מכאן (Live at TEDER)" was shown as "…EDER) אל תלכי מכאן". `dacos-ui` now cuts any text that has right-to-left letters itself (`fit.rs`): the longest beginning that fits, in reading order, then "…" with a direction mark so the dots stay beside the cut. Widths come from Slint's own text engine through a hidden text element, so the cut is exact; each text is measured once and remembered. It covers list rows, list titles, the mini player and Now Playing. Text with no right-to-left letters is untouched, and the 14 older kept images did not change. On the player: the test picture (seven titles, three of them too long) equals the Mac's pixel for pixel, checksum `644b433bd9155c77` at that point; 21 measurements and building the rows took 23 ms together, once; the list step is unchanged at 10.1 ms. 275 tests. |
| 2026-12-19 | `dcb36ad` | **Hebrew lines are right-aligned.** Asked which they wanted, the owner chose right. Every line of tag text now carries whether it reads right to left (its first letter decides) and is set against that edge of its box: list rows, the large title, the mini player, Now Playing. The Hebrew test checks the edges and its kept image was remade; the 14 older images did not change. On the player the test picture again equals the Mac's pixel for pixel (checksum `e309610de13b93ca`), list step 10.0 ms, peak 9.2 MB. 276 tests. |
| 2026-12-19 | `dcb36ad` | **Hebrew seen on the panel.** `dacos run` on the owner's card, on the player, with the stock player paused: the card scanned in 6.3 s (199 files, none unreadable), the same five mixes built, and the owner browsed their library by touch. The owner: "Hebrew looks right." FR-LIB-5 moves to Done for the scripts in the library; the tally is now 18 done, 19 partial, 29 not started. |
| 2026-12-19 | `976274e` | **Swipes.** The owner, after the Hebrew run: swiping is not supported and is needed, "like swiping right to go back and so on". `dacos-ui` now watches each touch for a swipe (`gesture.rs`: 40 pixels in one direction, at least twice as far along as across) and acts while the finger is still down: **right** goes back a level from anywhere, **down** leaves Now Playing, **up** from the mini player opens Now Playing. A swipe that is acted on is taken from Slint and what Slint had begun is called off, so it never also taps the row under it; a finger going up or down a list still scrolls it. The slide plays by itself once the swipe is recognised: it does not follow the finger, and Now Playing still arrives from the side, not from below. New test `swipe.rs` and 6 unit tests. (Now Playing arriving from the side was changed in the same commit; see the next row.) **Also recorded here, from the Hebrew run on the player that ended after the last commit:** 300 s, 82 button presses, 1,245 frames at 20.8 ms on average, 2.7% over 33 ms, press to picture 22.9 ms on average (61 samples, slowest 43.4); one frame took 97.9 ms (80.7 of it drawing), cause not looked into, the first list of Hebrew titles suspected (the font is read and each long title measured the first time it is shown). |
| 2026-12-19 | `976274e` | **The owner used the swipes on the player, and asked for two things.** `dacos run`, 300 s: 54 touches, among them swipes right, up from the mini player and down; 441 frames at 20.8 ms on average, 6.1% over 33 ms, press to picture 23.1 ms on average (17 samples), slowest frame 91.4 ms. The owner's remarks: "volume bar does not exist currently, we need to add that too", and "when swiping up on the current song playing, it should slide up and not slide from the side, so it feels nicer". **Volume bar:** a volume key now puts a bar in the status bar's place for 1.5 s, filled against the volume ceiling (`PlayerState.volume_max`, new). **Sheet:** Now Playing now rises from the bottom and falls away, however it is opened or closed; new `sheet()` and `mix()` in the compositor, the status bar fading between the two screens' colours; its back mark points down. New test `volume.rs`, 5 compositor unit tests, 3 new golden images and 4 re-made (the chevron, and the fall where the pop was); 289 tests. Neither has been seen on the player yet. **Found while measuring:** the player's stock ADB service (`adbd`) had one thread using a whole processor's worth of time (495 of 500 ticks in 5 idle seconds; 9 minutes of processor time in an uptime of 83), so everything else on the one core ran at about half speed: the self-test's list step measured 20 ms where it had been 10 (three runs, 19.8 to 20.7), with the frame checksums unchanged and the same as the Mac's. When it began is not known, so this run's frame figures, and perhaps the Hebrew run's, are not a fair measure of DACOS. Not fixed: `adbd` is the maker's program, restarted by its own script if it ends; the owner has not been asked yet. Peak memory in the self-test 9.4 to 9.5 MB (was 9.2). |
| 2026-12-19 | `976274e` | **A larger touch area for Now Playing's back mark.** The owner, during the next run: "make the hitbox of the go back button bigger (the button should not grow ui wise only the hitbox, so if the user isnt swiping its easy to go out)". The area was 44 by 30 pixels under the status bar; it is now 120 by 70 from the screen's top left corner, the status bar included. Nothing drawn changed: the golden images pass unre-made. New test `back_area.rs`; 290 tests. **The ADB service:** with the owner's leave `adbd` was ended (`kill`, its pid) and the maker's script started a new one; the link was back in about 3 s, `/tmp` untouched. The new one used no processor time in 5 idle seconds, and the self-test's list step went back to 10.3 ms (slowest 11.1), the slide to 1.8 ms a frame, peak memory 9.2 MB: the 20 ms and 9.4 MB of the row above were the stuck service, not the change. |
| 2026-12-19 | `976274e` | **Run on the player with the volume bar and the sheet, after the ADB restart.** `dacos run`, 300 s, load average 1.0: 90 touches and 9 key presses (Next, Previous, Play), 897 frames at 19.6 ms on average, 4.2% over 33 ms, press to picture 22.4 ms on average (69 samples, slowest 45.9), slowest frame 80.9 ms (62.9 of it drawing), copying to the screen never over 0.5 ms; exit 0, the stock player resumed. The owner used Now Playing by touch throughout and asked only for the larger back area, so the sheet was on the panel in front of the owner; how it looked was not asked and is not recorded as confirmed. **No volume key was pressed in this run** (the log has none), so the volume bar has still not been seen on the player. The build with the larger back area was copied to the player's RAM disk afterwards and not run. |
| 2026-12-19 | `976274e` | **The ADB restart had unmounted the card, and the run above had no music.** Found before the next run: ending `adbd` made the USB link drop and come back, the stock player took that as a cable being plugged in, went to its USB screen and unmounted the card 2 s later (kernel log; the stock screen read from `/dev/fb0`). The run above was started from the saved index, so it listed the 199 tracks, but none of them could be opened. **DACOS said nothing about it**, on the panel or in the log: a track that cannot be opened is a gap in `dacos run` (not fixed). The card is not offered to the Mac (the mass-storage gadget is not bound). For the next run the card is mounted read-only at `/tmp/card` while the stock player is frozen and unmounted before it is resumed: 199 files scanned in 7.2 s, 0 unreadable. The stock player is left on its USB screen; leaving that screen is the owner's to do. |
| 2026-12-19 | `976274e` | **The playing song is not started again.** The owner, during the run with the card mounted: "when opening a song thats currently playing, it shouldnt re run it, but rather just open the currently playing window". `App::activate` now shows Now Playing for the loaded song without calling the player: position and queue are kept; if it was paused it resumes (my choice, not asked for: choosing a song is asking to hear it). New test `choosing_the_song_that_is_playing_shows_it_without_starting_it_again`; 291 tests. Not yet on the player. |
| 2026-12-19 | `976274e` | **Run on the player with the card mounted read-only and the larger back area.** `dacos run`, 300 s: 206 touches, no key presses; 2,674 frames at 20.0 ms on average, 4.2% over 33 ms, press to picture 23.3 ms on average (145 samples, slowest 53.3), slowest frame 67.5 ms; exit 0, the card unmounted, the stock player resumed. The owner's one remark was the request in the row above, so songs were being played and opened; the larger back area was not remarked on, and **no volume key was pressed, again**: the volume bar is still unseen on the player. **The stuck ADB thread, located:** it is the thread of `adbd` that served the long `adb shell` a run was started through, and it starts to spin when that shell ends (it was made just before DACOS's own process, and its processor time matched the seconds since the run ended). So a run is not slowed by its own shell, only by the one before it: the swipe run was, the two runs after the restart were not. **A milder cure than ending `adbd`:** `renice 19` on that one thread; the self-test's list step then measured 10.2 ms beside it (it was 20). No USB reconnect, so the stock player is not disturbed. **Runs are now started detached** (a script on the RAM disk under `setsid`, the shell returning at once), so no shell stays open for five minutes; whether that keeps the thread from getting stuck is to be seen when the run in progress ends. |
| 2026-12-19 | `976274e` | **Run on the player with the playing-song change; the volume bar seen.** `dacos run`, 300 s, started detached: 22 touches, 23 volume key presses, 3 of Power; 487 frames at 20.6 ms on average, 6.4% over 33 ms (31 frames; the stuck ADB thread of the run before was still spinning beside it at the lowest priority), press to picture 24.6 ms on average (16 samples), slowest frame 78.6 ms; exit 0, card unmounted, stock player resumed. **Started detached, no new ADB thread got stuck** (one run; the thread list afterwards had only the old one). The owner's remarks, both about volume: "make the volume bar go up to 100 and not 24 or whatever it is" (the run's ceiling was 26 of 40, and the bar was full there), and "when holding the volume bar for a long time, make it start going incrementally faster with time". **Volume is now 0 to 100:** the scale in `dacos-audio` has 100 steps (2 dB, 1 dB and 0.5 dB steps from the bottom up, 78 dB down to full), `dacos run` sets no ceiling unless asked, the bar fills against 100 and shows the number; `PlayerState.volume_max`, added earlier in this change, is gone again. Old step 12 (where the runs started, 42 dB down) is 28 on the new scale, old 26 (the runs' ceiling) is 58. **A held volume key speeds up:** every 180 ms, then 110, 60 and 35 ms after 1.5, 3 and 5 s. Tests: the scale's and the audio tests' expected values moved to the new scale, new `a_held_volume_key_speeds_up`, two golden images re-made; 292 tests. On the player: build copied to the RAM disk, self-test checksums as on the Mac, list step 10.2 ms, peak 9.1 MB; then run for the owner (`dacos run --volume 28`, no limit, started detached), who answered while it was still running: **"Volume feels right, commit it"**. That run's figures were not in when this was committed. |
| 2026-12-19 | (this change) | **Plays are logged.** The owner chose it as the next step ("Log plays"). `dacos-audio`: each play is reported with its queue, start time, time heard and ending; a new ending, *replaced*, for a track left because something else was chosen; Previous well into a track restarts it as the same play; `Service::stop`. `dacos-ui-model`: `PlayedFrom` (mix and slot, album, or the Songs list) goes to the player with each queue. `dacos`: new `playlog.rs` turns each play into the 16-byte record and appends it to `.dacos/events.log`, synced at each track boundary; `RealPlayer` names the track from the queue the play belonged to and marks the chosen one; what is playing when DACOS closes is written as stopped. `dacos run` keeps its files in `.dacos` on the card (`--data` to put them elsewhere): the index (read, then the card scanned against it, so ids last and new music appears), the log, and the day's mixes, which are now built from the log through the daily job's `refresh`. A folder that cannot be written does not stop the music. Decisions made while building: time heard is rounded down; the output socket is written as "other" until it can be read; a clock before 2026-12-01 marks the play as undated (the player's reads March 2020); with no kept index nothing is logged. Tests: 10 new (four in `playlog.rs`, four in `run.rs`, one each in `dacos-audio` and `dacos-ui-model`); 302 in all. On the player: the build (10.47 MB) is on the RAM disk and its self-test gives the Mac's checksums, list step 10.3 ms, peak 9.4 MB; **not yet run with music, so no real play has been logged**. Also: the last run of `976274e` was stopped by the owner after 88 seconds ("i stopped early because i saw it was working already"), so it has no figures; DACOS's test files were then removed from the player's RAM disk, and the stock player has the card mounted again. |
| 2026-12-19 | (this change) | **First plays logged on the player.** The owner: "Ready, start it". Five minutes from the RAM disk beside the frozen stock player, on the card where that player mounts it, writable for the first time, volume 28. DACOS made `.dacos` on the card (index 37,812 bytes, log, the day's mixes) and logged four plays: replaced after 51 of 314 s (second mix), replaced after 166 of 231 s, skipped after 5 of 181 s, stopped after 69 of 276 s at the end (first mix); the last, which came up by itself, is the only one not marked as chosen. A press of Previous during the second wrote no record. All are marked as undated, the clock reading March 2020. The three files were copied to `data/player-2026-12-19/` (not in git): identical by checksum, and the Mac's reader gives the same four plays. Mixes built on the Mac from that index with and without the four plays already differ, though four plays are far too few to count as a taste. Figures: scan 7.7 s, mixes 86 ms, 43 touches, 5 key presses, 1,406 frames at 19.8 ms, 3.0% over 33 ms, press to picture 23.9 ms, exit 0. Open: no play ran to its end; no second start on the player yet; the wrong clock now also decides when the player's "day" turns. The stock player was resumed and has the card; the build and the run script are still on the RAM disk. |
| 2026-12-19 | `6b00ac0` | **The logo, and a start-up film that draws it.** The owner, having found their six-petal flower in an older project: "i want this logo as the logo of the os, when turning on the dacos, it should run the animated react version (but in rust ofcourse". `dacos-ui`: `boot.rs`, the film, with no Slint in it (the logo's own colours and stroke widths, the web loader's timings: 260 ms a petal, 52 ms between, 180 ms fade, 200 ms rest); an ending the loader does not have, added by the assistant (the missing petals drawn in, the whole logo held 500 ms); `compositor::dissolve` and `Ui::appear_from`, by which Home shows through the logo; the drawing kept as `ui/logo.svg`. `dacos-sim` starts with it (`--no-boot` skips it). `dacos run` opens the panel first and draws the film from a thread of its own while the card is scanned and the interface made (`fbdemo::boot`; `Panel` may now cross threads). 11 new tests, 7 new golden images; compiles for the player. New requirement FR-UI-12 (11 is taken by work not yet committed), Partial: **nothing of it has run on the player**, and it plays when DACOS starts, not when the player is switched on. Design: [PRD.md](PRD.md) FR-UI-12, [software-architecture.md §10.9](software-architecture.md). |
| 2026-12-19 | (this change) | **Thinner strokes in the start-up film.** The owner, after seeing frames of the committed film: "make the strokes a little thinner maybe". The petals are drawn at three quarters of the drawing's stroke width (`STROKE` in `boot.rs`): 5.7 and 4.7 pixels, from 7.6 and 6.3. Colours, timings, the dots and the hub are unchanged; `ui/logo.svg` is still the owner's drawing as it was. The seven golden images of the film were made again and looked at. Not seen on the player. |
