# DACOS: Recommendation Engine

Draft v0.2 · 2026-12-18 · Part of the [DACOS PRD](PRD.md)

> **What changed in v0.2.** The product is the same: 3–6 stable Daily Mixes built offline on the player, plus a weekly list of music you don't own. The engine behind it is redesigned for the TempoTec Variations V1 (1 GHz MIPS, 64 MB RAM) and against current research. §9 lists every change. The v0.1 design is kept in [archive/v0.1-custom-hardware](archive/v0.1-custom-hardware/recommendation-engine.md).

> **Evidence levels.** Formulas marked *starting value* are engineering judgment to be tuned, not evidence-backed. Every runtime and memory figure is arithmetic, not a measurement, until spike 4 runs on the device ([PRD §8.1](PRD.md#81-first-spikes)).

**In one line:** the Mac listens to the music, the player decides what to play. A Mac companion (`dacos-sync`) computes audio embeddings once and writes about 14 MB of compact sidecar files per 50,000 tracks to the microSD. The player logs every play, turns that log into two scores per track (how much you want it now, and whether you finish it), clusters your albums into 3–6 tastes, and builds each mix from three pools (familiar, rediscover, unheard) in an estimated 5–15 s and about 2.5 MB of RAM per day.

> **Mixes that keep to their kind (2026-12-24, on the player since that day): [mixes-plan.md](mixes-plan.md)** has the reasons and the measurements. It changed §2.4, §4.1 and §4.2.

Everything on the player lives in the `dacos-rec` crate, a plain Rust library with no OS dependencies, so the identical code runs in the Mac replay harness.

> **Implementation status (2026-12-18).** The event log (`crates/dacos-events`) and the **v0 engine** (`crates/dacos-rec`: scores, album clustering, three-pool mixes on tag similarity) are written and tested on synthetic libraries. Nothing has run on the device or on real listening history yet. §10 lists where the code differs from this document. **2026-12-19:** `dacos run` writes plays to the log on the card and builds the mixes from it (tested on the Mac; run once on the player the same day: four real plays logged and read back).

---

## 1. Overview

```mermaid
flowchart LR
    subgraph Mac["Mac companion: dacos-sync (at sync time)"]
        AN["analyze<br/>Discogs-EffNet embedding<br/>+ style labels + DSP features"]
        KNN["PCA → 64-d int8<br/>24-nearest-neighbour graph"]
        DISC["discover<br/>ListenBrainz / MusicBrainz<br/>→ pool of 300–600 candidates"]
        EVAL["import · replay · report"]
        AN --> KNN
    end
    subgraph Card["microSD: /.dacos/"]
        SIDE["rec/ sidecars<br/>(read-only on the player)"]
        POOL["discover/pool.bin"]
        LOG["events.log<br/>(append-only)"]
    end
    subgraph Player["Player: dacos-rec"]
        SC["Activation + valuation<br/>(daily, from the whole log)"]
        CL["Album clusters<br/>(weekly, daily re-assignment)"]
        MIX["Daily Mixes ×3–6<br/>pools → select → sequence"]
        PICK["Discover: weekly pick of 30"]
    end
    KNN --> SIDE
    DISC --> POOL
    LOG --> EVAL
    LOG --> DISC
    SIDE --> CL
    SIDE --> MIX
    LOG --> SC --> CL --> MIX
    POOL --> PICK
    MIX -->|plays, skips, likes| LOG
    PICK -->|save, dismiss| LOG
```

**What runs where**

| Work | Mac companion | Player |
|---|---|---|
| Audio decode at scale, neural embedding, style labels | ✔ | ✘ (not feasible, §2.3) |
| Tempo, key, loudness, intro/outro features | ✔ | Fallback only, for tracks with no sidecar |
| PCA, quantisation, neighbour graph, album vectors | ✔ | ✘ |
| MusicBrainz ID lookup, history import | ✔ | ✘ |
| Discovery: API calls, candidate pool, cover art | ✔ first | Weekly pick of 30; Wi-Fi pool refresh later (§5.4) |
| Event logging | — | ✔ live, from day one |
| Activation, valuation, clustering, mix building, sequencing | — | ✔ daily / weekly |
| Evaluation and replay | ✔ (same crate) | Rolling counters on a debug page |

---

## 2. Data

### 2.1 Signals

| Signal | Source | Notes |
|---|---|---|
| Metadata | Tags (`lofty`) | Artist, album artist, album, genre, year, duration, MusicBrainz IDs, ISRC |
| Play events | `dacos audiod` | Start time, fraction listened, end reason, context, output route |
| Explicit feedback | UI and buttons | ♥ like, hide track/artist, "not for this mix", what kind of music a song or artist is, discover save / dismiss |
| Audio embedding | Mac companion | 64-d int8 per track, from Discogs-EffNet |
| Style labels | Mac companion | Top 3 of 400 Discogs styles per track; they name the mixes |
| DSP features | Mac companion (player as fallback) | Tempo, key (Camelot), loudness, energy, separate intro and outro tempo/energy |
| Co-play | Derived from the event log | Sparse, album-level and for the most-played tracks only |

### 2.2 Event log

**Build this first.** Listening data not logged cannot be recovered later, and every later improvement is judged against it. It records from the first day DACOS plays music, even while the recommender itself is a stub.

- Append-only file `/.dacos/events.log` on the microSD, 16 bytes per event, little-endian, with a periodic backup to `userdata`.
- 100 plays a day for ten years is 365,000 events ≈ 5.8 MB. The daily job **re-scans the whole log**, so there is no incremental state to corrupt.
- **The format is frozen as version 1** in `crates/dacos-events`, guarded by a golden-bytes test. Plays and feedback actions (like, hide, "not for this mix", discover save/dismiss) share the one log.

```
header, 16 bytes:  "DCEV" · version (1) · record size (16) · 10 reserved bytes

record, 16 bytes:
subject      u32   track id (stable: assigned once by the library, never reused);
                   for hide-artist one of the artist's tracks (artists have no lasting
                   ids: their numbers change with the library); pool item id for
                   discover actions
time         u32   Unix seconds (UTC) when the play started
listened_s   u16   seconds actually heard
duration_s   u16   track duration in seconds
kind         u8    how the play ended: finished | skipped | replaced | stopped | failed | scrobbled
                   or the feedback action: like | hide | not-for-mix | song-is | artist-is | discover-save | …
context      u8    low 4 bits: mix | album | artist | search | shuffle-all | playlist |
                   discover | radio | folder | queue; high 4 bits: experiment variant (0 = none)
env          u8    output route (2 bits) · daypart (2 bits) · weekend · clock untrusted ·
                   imported · user started
context_id   u8    mix slot, playlist number, kind of music (its number, 0 = automatic), …
```

- **"Queue" is a song put into the queue by hand,** whatever that queue was started from. It counts as chosen, and says nothing about the mix it was put into.
- **Seconds, not a fraction.** The skip rules need "under 2 s" and "under 30 s", and storing the duration beside the listened time keeps the record meaningful after a track leaves the library.
- **"Replaced" is its own ending:** the user started something else. It is weaker evidence than pressing next.
- **"Scrobbled" is its own ending,** used only for history imported from Last.fm and ListenBrainz. A scrobble exists because the track was heard; a skipped play would not have been scrobbled. So it counts towards activation and never towards valuation (§3.3).
- **"User started"** separates a track the user picked from one that auto-advanced, which is what the intent multiplier needs.
- **Derived at scan time, not stored:** sessions, skip streaks, and what happened next.
- **Compatibility:** unknown kinds and contexts are preserved, never rejected. A later version may append fields; readers take the record size from the header. A partial record left by a power cut is cut off when the log is next opened.
- The track id must stay stable across library rescans and sidecar rebuilds.
- **Undated plays and the day's mixes (2026-12-19):** a play logged with the clock untrusted cannot be placed before or after the start of the day, so it does not change the mixes already built for today; it counts from the next day's build. (`dacos_daily::inputs_of` compares dated plays only.)
- **As built (2026-12-19, `crates/dacos/src/playlog.rs`):** seconds heard are rounded down, so 1.9 s is "under 2 s"; a track started again with Previous is one play, heard for longer than its length if it then plays through; the output route is written as "other" until the player can tell which socket is in use; daypart and weekend (Saturday and Sunday) are taken in the player's local time; a play is marked clock-untrusted when the clock reads earlier than 2026-12-01; plays are logged only when the library index is kept beside the log, because the ids must last. The play in progress when DACOS is killed or the power is cut is not written.

### 2.3 Audio analysis happens on the Mac

**Why not on the player.** No current music embedding model fits. MERT is about 380 MB of weights, MuQ about 1.2 GB, the CLAP music checkpoint is 2.35 GB. Even a small EfficientNet-class model is estimated at 15–30 s per track on a scalar 1 GHz MIPS core: 9–17 days of continuous CPU for 50,000 tracks. v0.1's "about 2 s per track" is not achievable with a neural model on this chip.

**Measured on the player on 2026-12-23, and that estimate was too high.** A network of the size and shape of Discogs-EffNet (EfficientNet-B0, 3.96 M weights, a picture of 128 frames by 96 bands for each 2 s of sound), with int8 weights read straight from a file on the card and loops written by hand in C, with made-up weights, since the time does not depend on them:

| | Medium (B0) | Tiny (half the width, no squeeze-and-excite, 0.74 M weights) |
|---|---|---|
| One piece of 2 s, int8 | 0.70 s (134 M multiply-adds a second) | 0.22 s |
| The same, int8 weights and f32 activations | 0.82 s | 0.27 s |
| A song, four pieces, with decoding, on five real songs | 3.2 s of the processor for FLAC, 3.6 s for MP3 | 1.3 s and 1.7 s |
| Memory at most, model alone | 6.3 MB int8, 9.6 MB f32 | 2.9 MB and 4.1 MB |
| The same with decoding a song | 9.0 MB | 5.9 MB |

Of the 6.3 MB about 4 MB are the weights' file, which the system can drop. By the clock, at the lowest priority but one step with DACOS idle beside it, a song took 3.5 to 3.9 s with the medium model: about 5 hours for 5,000 songs. So the analysis can be done on the player. **Not known yet:** what it does to the battery, and whether music plays on undisturbed beside it.

**The real model on the Mac, the same day.** Discogs-EffNet (`discogs-effnet-bsdynamic-1`, 18 MB in f32; 92.9 M multiply-adds a piece, as in the timing) with Essentia's own sound picture, on 247 songs of the owner's library (71 artists). Vectors are averaged over the pieces, made unit length and centred on the library:

| | Same ten nearest as with the whole song | The whole song's nearest is among the ten | Same artist, of the three nearest from other albums | Same genre tag, of the ten nearest by other artists |
|---|---|---|---|---|
| Whole song | 100% | 100% | 59% | 29% |
| 8 pieces of 2 s | 78% | 99% | 58% | 29% |
| 4 pieces | 72% | 94% | 55% | 27% |
| 1 piece | 40% | 55% | 43% | 23% |
| 4 pieces, weights in int8 and the rest in f32 | 72% | 96% | 55% | 27% |
| 4 pieces, everything in int8 | 28% | 42% | 30% | 18% |
| By chance | 4% | 5% | 8% | 6% |

So: **int8 weights (one scale for each output channel) with f32 activations lose nothing**, and are the version timed at 0.82 s a piece and 9.6 MB; everything in int8, converted in the simplest way (range of 40 of the songs), is not usable. Four pieces keep nearly all of what helps, eight a little more. With decoding that is about 4 s a song for four pieces, or 8 s for eight. The sound picture must be Essentia's (Slaney bands, `log10(1 + 10000 x)`); that of the timing program was only of the same size. The licence stays a matter (non-commercial, share alike): the file is not in the repository.

**Model: Essentia Discogs-EffNet** (ONNX, 1280-d). It was built for similarity, it is a small CNN, and it comes with a 400-style Discogs classifier that names mixes for free. Licence: **CC BY-NC-SA 4.0** (v0.1 said NC-ND; that was wrong). Fine for a personal non-commercial project, a blocker for anything commercial. MAEST is the upgrade if style accuracy disappoints.

**As built (2026-12-23), the player listens itself** (`crates/dacos-listen`, `crates/dacos/src/listening.rs`): four pieces of 2 s a song, on the cable, with the screen off and no music. It keeps 128 numbers of a song in `.dacos/sounds`: the 1,280 of the network along the directions in which it tells its 400 styles apart. The analyzer on the Mac below was not built; what only it would give (tempo, energy, key, loudness) is still to come. The styles are read back from the 128 numbers (below, §2.4).

**`dacos-sync analyze`** (runs when music is copied; `ort` crate with the Core ML provider):

```
for each new or changed audio file:
  decode with Symphonia → mono
  A. 16 kHz → mel front end matching Essentia's → Discogs-EffNet
       mean-pool patch embeddings over the whole track   → 1280-d float (cached on the Mac)
       style head                                        → top 3 of 400 styles with weights
  B. DSP at native rate
       EBU R128 loudness, tempo, key → Camelot, energy, spectral stats;
       separate tempo and energy for the first and last 20 s (for transitions)
  C. identity
       MusicBrainz recording / artist / release-group IDs and ISRC from tags; content hash
after all files:
  project with a frozen, versioned PCA basis to 64-d → L2-normalise → one global scale → i8
  build the 24-nearest-neighbour graph over the library
  flag gapless-continuous track pairs (never split them in a mix)
  write the sidecar files
```

- The 1280-d floats stay on the Mac (about 256 MB for 50,000 tracks) so the basis, dimension or quantisation can change later without re-analysing audio.
- **One global int8 scale**, not per-dimension, keeps integer dot products proportional to cosine.
- **Golden test before trusting any embedding:** the Rust mel front end must match Essentia's Python output on about 10 tracks (cosine > 0.99).
- **Acceptance test:** recall@20 of the int8 64-d neighbours against the float 1280-d neighbours ≥ 0.85 on the owner's own library; otherwise use 96-d.

**Sidecar files** (`/.dacos/rec/`, fixed-width rows indexed by a dense track index; the player reads them and never writes them)

| File | Row | 50,000 tracks | Content |
|---|---|---|---|
| `manifest.json` | — | < 1 KB | Model id, `pca_version`, schema version, track count, build time |
| `tracks.idx` | 16 B | 0.8 MB | Stable track id, content hash, flags |
| `vec64.i8` | 64 B | 3.2 MB | Quantised embedding |
| `feat.bin` | 48 B | 2.4 MB | Tempo, key, loudness, energy, intro/outro tempo and energy, year, duration, top-3 style ids + weights, artist and album index |
| `knn.bin` | 96 B | 4.8 MB | 24 nearest neighbours with similarity |
| `ids.bin` | 48 B | 2.4 MB | MusicBrainz recording, artist and release-group IDs (used by discovery) |
| `albumvec.i8`, `styles.txt` | — | about 0.3 MB | Mean embedding per album; the 400 style names |
| **Total** | | **≈ 14 MB** | |

**Tracks with no sidecar row** (copied from another computer) still join mixes through artist, album and tag links. Optionally the player computes bliss-style DSP features for them while charging (estimated 1–2 s per track). `bliss-rs` is GPL-3.0, so either accept that for the firmware or re-implement the public features.

### 2.4 Similarity

| Stage | Track similarity |
|---|---|
| **v0 (no audio analysis yet)** | Metadata: same album 1.0 · same artist 0.8 · shared genre tag 0.3 · same decade 0.1. For two tracks by different artists, up to 0.4 more for how much the artists are played together (§3.5) |
| **v1** | Cosine of the 64-d int8 vectors: `i8 × i8` accumulated in `i32` (maximum 64 × 127² ≈ 1.03 M, no overflow) |
| **As built (2026-12-23)** | v0, and up to 0.6 more or less for sound: 128 numbers a song, made on the player, their direction from the middle of the library in `i8`; a cosine of 0.35 changes nothing, 0.8 adds all of it, and less than 0.35 takes away. Between albums sound weighs 0.8 beside the tags' 0.6. A song that was not listened to is compared as in v0 |
| **v2** | v1 blended with co-play (sparse track edges; the artist-level part was brought forward into v0) |

**The kind of a song (2026-12-24).** Likeness alone does not tell what music is: a soft rock song can be more like metal than a jazz singer is like the rest of the jazz. So each song also has a kind out of sixteen: Metal, Rock, Indie, Pop, Electronic, Downtempo, Hip-Hop, Jazz, Brazilian, Soul, Blues, Folk, Classical, World, Reggae and Israeli (`kinds.rs` in `dacos-daily`; the engine itself knows only numbers, `kinds.rs` in `dacos-rec`).

- **By sound:** a table on the card, `.dacos/styles` (55 KB, made by `os/model/make.py` beside `model`), turns the 128 numbers back into the 400 styles, and those into the kinds. The shares of a song add up to 1.
- **By tag:** an exact one ("Progressive Metal") adds 0.5 to its kind. A broad one ("Rock", "Pop", "Alternative") adds 0.05, or 0.3 if the song was not listened to and there is nothing else.
- **By company:** half of it is the song's own, a quarter the mean of its album and a quarter that of its artist.
- **Its kind** is the first of these, and it could **pass for** every kind that has at least 0.6 of what the first has. With hardly anything known it has none, and is treated as before.
- **Israeli** is told by the language, which the network does not hear: an artist with a third of their songs in Hebrew letters or tagged so. Rap in Hebrew is Hip-Hop. With fewer songs than a mix needs they go by their sound.

- **The listener's word goes before all of it (2026-12-24).** Kind of Music, on a song's or an artist's page, writes `song-is` or `artist-is` to the log with the number of the kind, so the numbers never change and a new kind comes last (`kinds.rs` in `dacos-ui-model`). The last word holds; one on a song goes before one on its artist. "Artist" is the artist of the album if the song's begins with that name ("Costa Verde, Mira Lund"). Such a song is of that kind alone, is let into its mix however it sounds, and is no witness about the songs around it. It takes effect at once: the day's mixes are made again and the music is grouped anew. (`corrections.rs` in `dacos-daily`.)
- **Nothing is learnt from the sound of what is skipped.** The owner decided against it (2026-12-24): it is a wrong assumption that a skip says something about the sound.

Without the table, or with one of another network, the tags decide.

Brute force is fine: one query against 50,000 vectors is 3.2 M multiply-adds, an estimated 20–30 ms. No approximate-nearest-neighbour index is needed.

---

## 3. Two scores replace one

v0.1 used a single exponentially decayed sum with a 21-day half-life, squashed by a logistic curve. It has three faults:

1. **It forgets too fast for an owned library.** A play from 90 days ago keeps about 5% of its weight; under a power law it keeps about 10%. An album loved last spring vanishes.
2. **It mixes "how much" with "how well".** A track played 100 times and skipped 30 times looks like one played 70 times and never skipped.
3. **The squash saturates.** Every favourite maps to about 1.0, erasing the order among them.

**The evidence.** In a study of relistening on Last.fm data, ACT-R base-level activation (a power-law sum over past plays) was the best single predictor; the default decay of 0.5 did nearly as well as a fitted one; and **embedding similarity alone was no better than noise**. v0.1's largest scoring term was `0.45·sim`. So: similarity decides which taste a track belongs to; activation and valuation decide which tracks get picked.

### 3.1 Event reward

For an event on a track of duration `D` with `L` listened, `r = L / D` (*starting values*):

```
completed      r ≥ 0.8 or L ≥ 240 s                → positive, weight 1.0
partial        0.3 ≤ r < 0.8                        → positive, weight 0.3
early skip     r < 0.3 and L < 30 s                 → negative, weight c(e)
session end    stop/pause with nothing after it     → ignored (censored, not a skip)
scrobble       imported, listening time unknown     → positive for activation only, weight 1.0;
                                                      says nothing about finishing (§3.3)

intent multiplier on positives:   manual pick / album / search   1.0
                                  auto-advance inside a mix      0.5
skip context weight c(e):         L < 2 s (flicking through)     0.1
                                  3+ skips within 60 s           0.3 each
                                  next action is a manual pick   0.3
                                  whole-library shuffle          0.5
                                  otherwise                      1.0
```

**A song flicked past was not heard.** A skip under 2 s, or one in a run of 3 or more within 60 s, keeps its small negative weight, but it is not an exposure and not a last play: the song does not rest the next day, does not stop being unheard, and its "not played since" stays true. It still counts towards the four tries after which a song with a low valuation is dropped, so one that is always flicked past leaves the mixes. Added 2026-12-23: on the owner's player an evening of flicking through 142 songs, 44 of them heard for 30 s or more, had put all of them to rest, and the next day had two mixes of five songs. Scored again with this rule, the same day has three mixes of 42 songs.

### 3.2 Activation: how much you want it now

```
B(t) = ln Σ_j  w_j · max(Δt_j, 0.25 day)^(−d),      d = 0.5
```

Summed over the positive events `j` on track `t`; `w_j` is the positive weight times the intent multiplier. Fit `d` once on imported history by grid search over {0.3, 0.5, 0.7, 0.9}.

### 3.3 Valuation: do you finish it when it plays

A hierarchical Beta model, so a track with little history borrows from its album, and the album from its artist:

```
global   p_g = overall completion rate
artist   p_a = (C_a + 5·p_g) / (N_a + 5)
album    p_b = (C_b + 4·p_a) / (N_b + 4)
track    α = 3·p_b + Σ decayed positives        β = 3·(1 − p_b) + Σ decayed c(e)
         q = α / (α + β)                        decay half-life 180 days
like     α += 6, never decayed
hide     excluded everywhere
```

A never-played track with no artist or album history takes its prior from the similarity-weighted mean `q` of its audio neighbours that have at least 3 exposures.

**Only plays that could have been skipped count here.** Scrobbles are left out of `α`: counting them as "finished" made valuation overconfident in replay (it predicted 97% where 86% was observed), because nothing in a scrobble log could ever contradict it. A track known only from scrobbles keeps its prior.

### 3.4 How the scores are used

| Quantity | Use |
|---|---|
| `exp(B)` | Weight of a track as a taste seed; ranking in the Familiar pool |
| `q` | Gate: drop candidates with `q < 0.35` after ≥ 4 exposures |
| `q̃ ~ Beta(α, β)` (Thompson sample, date-seeded) | Ranking in the Rediscover and Unheard pools, so uncertain tracks get a fair first try |
| Last-play time | Satiation: excluded if played < 24 h ago; half score if < 72 h |

Satiation stays a separate rule because recency inside the activation formula would otherwise promote yesterday's obsession.

### 3.5 Context, co-play and the clock

- **Time of day:** per-track context is too sparse. Keep one small table per cluster (4 dayparts × weekday/weekend, with add-one smoothing) and use it only to order mixes on the home screen. The **output route** (Bluetooth vs wired) is a free extra context signal; log it from day one even though v0 ignores it.
- **Co-play:** track-level co-occurrence embeddings are not feasible for one listener (about 2.5 plays per track on average). Use co-play two cheaper ways: top-8 co-played tracks by positive PMI for the few hundred most-played tracks, and album-level PMI as a clustering signal. Ignore adjacent tracks of one album played in album order.
  - **Built in v0, at artist level** (`crates/dacos-rec/src/coplay.rs`). It was brought forward from v2 because a library built from a streaming history has no tags at all, and then nothing else links two artists (§7.5). Artist pairs replaced album pairs: one listener's album pairs are too sparse, and two albums by one artist are already close.
  - One pass over the log cuts it into **sessions** (half an hour of silence ends one) and counts the sessions that held both artists of a pair. Similarity is how far that count is above chance, as a share of how far it could be: `max(0, both − chance) / (√(n_a·n_b) − chance + 3)`, with `chance = n_a·n_b / N`. It is 0 for two artists who meet only as often as chance would have it (so an artist heard in every session is related to no one in particular) and approaches 1 for two always heard together. The `+ 3` pulls thin evidence towards zero.
  - **Confidence** grows with the number of sessions (full at a geometric mean of 8), and scales the weight co-play gets. An artist with fewer than 2 sessions says nothing.
  - **Which plays count:** heard for 30 s or half the track, and chosen by the listener. Plays from a Daily Mix, a radio, Discover or whole-library shuffle on the player are left out, because the recommender put those artists side by side and counting them would let it confirm its own grouping (§4.7). Imported history counts whatever its context.
  - **Bounded for the player:** only the 512 most active artists are tracked, two bytes a pair, about 260 KB. A session is closed at 32 artists so one long shuffle does not tie everything together.
  - Not built: the top-8 co-played tracks per track.
- **Clock:** decay needs trustworthy time. The V1 has Wi-Fi, so network time is available once Wi-Fi is brought up; before that the companion sets the clock at each sync. Whether the V1 keeps time across power-off is unknown, so when the clock is untrusted the engine falls back to counting "listening days".

---

## 4. Daily Mixes

### 4.1 Taste clusters: albums, not tracks

v0.1 clustered 500 individual tracks with randomly seeded k-means. That lets one replayed album become its own cluster, moves membership from day to day, and picks "the 400 tracks nearest the centroid", which are the most average tracks and the same ones every day. Spotify describes Daily Mix as clustering a listener's most-played *artists* into up to six mixes.

1. **Units:** the top 600 albums by activation (fall back to artists where album tags are poor).
2. **Similarity between albums** (*starting weights*):
   ```
   W(a,b) = 0.5·cos(audio_a, audio_b) + 0.3·cos(style_a, style_b) + 0.2·coplay_pmi(a,b)
   ```
   Missing components drop out and the rest are renormalised. In v0, `style` comes from file genre tags and there is no audio term.

   **What v0 computes.** Each kind of evidence that exists for a pair of albums is weighed, and the weights of the kinds that are missing drop out:

   | Evidence | Weight | There when |
   |---|---|---|
   | Same artist | 0.3 | always |
   | Genre tags (cosine) | 0.6 | both albums are tagged |
   | Release years (within 20 years) | 0.1 | both have a year, and both are tagged or neither is |
   | Played together (§3.5) | 0.4 × confidence | different artists, both heard in enough sessions |

   In a library without tags, two albums by different artists are as alike as their artists are played together, and two albums by one artist are fully alike. In a tagged library co-play refines what the genres say: two artists of one genre who are never heard in the same sitting drift apart, and genre still counts for more. Between a tagged album and an untagged one the release years are left out: with the genres missing they would be most of the evidence, and an untagged album would look like every tagged album of its decade.

   **Genre families.** Tags are compared as whole names, so on their own "Vocal Jazz" and "Jazz" have nothing in common, nor "Nu Metal" and "Progressive Metal". The last word of a genre name is nearly always the kind of music, so a genre of several words belongs to the family named by its last word, when that word is itself a genre in the library or ends another of its genres ("Music" is never a family). A track carries its family as a further tag where its three tag slots leave room. "Vocal Jazz" then scores 0.71 against "Jazz" on genre, and two metal sub-genres 0.5. A word that ends only one genre ("Hop" where the only such genre is "Trip Hop") relates it to nothing and is not used. Added after the first real library, where 21 genres on 62 albums left most albums the only one of their kind.
   **Of one kind only (2026-12-24).** An album is of the kind most of its songs are. Two albums of different kinds are never put together, whatever they share; two of one kind are at least 0.3 alike, and the rest is as above. The same holds when everything is grouped as well as it can be (point 4).
3. **Algorithm:** average-linkage agglomerative clustering, activation-weighted. Deterministic, no initialisation.
4. **Choosing K:** try each cut of the tree, dissolve clusters holding less than 8% of activation mass (see the next point for where their albums go), and keep the cut with 3…6 clusters that has the best **separation**: each album's similarity to its own cluster minus its similarity to the nearest other cluster, weighted by activation. (Within-cluster similarity alone always prefers the maximum six clusters, because sub-groups of one taste are tighter than the taste as a whole. Building v0 showed this.) **Pairs of albums by one artist are left out of this score.** They are always very alike, and counting them makes "one artist" look like the best-separated group there is; in a library without tags, where nothing else comes close, the clustering settled on one-artist groups until this was changed. A group of one artist now scores like a group of one album: it is not a taste.
   - **Nothing is forced into a cluster.** Two groups are merged, and an album from a dissolved cluster joins another, only if they are at least 0.12 alike on average: just above the most two albums can get for their release years alone. An album that is not that close to any cluster is **left out** of all of them, and its tracks are in no mix unless they pass the similarity floor against a mix's seeds on their own (an unclustered album by an artist of the mix does). Before this rule every album had to land somewhere: on the first real library, the albums that were the only one of their genre were shared out by release year, and "Israeli Rock" held Nina Simone, Tiësto and Stan Getz. An album left out scores zero in the separation, so a cut is not better for leaving more out.
   - **Free slots** (2026-12-24) go to kinds that are in no cluster and have at least 20 songs by 4 artists, counting no more of an artist than a mix may have. First come those that would fill a mix best and those that are played: a tenth of the listening is worth half a mix. A kind gets none if its songs are finished less than three quarters as often as the listener's usual, or if it was heard less than half as often as chance would have it, once that is well over 20 plays. Without those two conditions half of the songs in the trial were not liked.
   - **More unrelated tastes than slots:** the six heaviest get the slots and the others get no mix. Two unrelated tastes are not put in one.
   - **When holding to the rule would leave less than half the mass in any cluster,** it is dropped for that clustering and everything is grouped as well as it can be. That is the library with no tags and listening that shows no pattern: nothing is known to belong together, and a few loose mixes of the listener's music are worth more than a few tiny strict ones.
5. **Stability:**
   - Re-cluster **weekly**, or when more than 25% of activation mass sits in albums not seen at the last clustering. Albums that clustering looked at and left out are remembered (saved in `today.tsv` as `left_out`), so they do not count as unseen.
   - **Daily, only re-assign:** an album keeps yesterday's cluster unless another is better by a margin (hysteresis, e.g. 0.05). An album no cluster knows joins its best one only if it is at least 0.12 like it.
   - Match new clusters to old slots by brute force over at most 720 permutations. The Hungarian algorithm is unnecessary.
   - A slot keeps its number and colour until its cluster dies.
6. **Naming:** title = the one or two Discogs styles with the highest lift in the cluster, e.g. "Hard Bop · Modal". Subtitle = top three artists. Fallback: "Daily Mix N".
   - **As built (2026-12-24), a name has to be true of the day's songs.** A genre tag is the title only if at least 80% of them carry it; of several, the one that sets the mix apart most. If the kind is known, the tag must be an exact one of that kind. Otherwise the title is the kind, "Metal". (Before, a quarter of the listening was enough, and "Metal" stood over a mix that was half something else.)
   - **A title is at most 18 characters,** which is what fits a row of the 240-pixel screen. A second genre is added only if it too is on 80% of the songs and the pair fits; otherwise the first stands alone ("Folk", not "Folk · Singer-Son…").
   - Two clusters that come out with the same title are told apart by decade ("Rock · 70s", "Rock · 2010s") if the middle of their songs differs; otherwise the later slot is numbered.
   - With no usable tags and no kind the title is "Daily Mix N", or "Library Mix N" during cold start, numbered by slot so it stays put.
   - A slot keeps its title between weekly clusterings as long as it is true, so one album changing cluster does not rename a mix. The subtitle is rebuilt daily from the artists with the most picks.
7. Cutting the same tree one level deeper gives **sub-styles** for the calibration step below.

Not chosen: HDBSCAN (cluster count uncontrollable), mixture models (random starts), Leiden on a graph (randomised, no verified Rust implementation). No published evidence compares clustering methods on one person's library, so the hysteresis margin and name stability are things to measure in replay.

### 4.2 Building one mix (50 tracks)

v0.1 added similarity, familiarity and rediscovery terms that are not on comparable scales. The replacement is three pools with quotas.

| Pool | Membership | Score | Default share |
|---|---|---|---|
| **Familiar** | Activation above the cluster median | taste × activation × valuation | 55% |
| **Rediscover** | ≥ 3 exposures, `q ≥ 0.6`, not played for 60 days | taste × `q̃` × staleness (rises to 1 at 180 days) | 20% |
| **Unheard** | < 2 exposures, and never heard (no positive play) | taste × `q̃` | 25%, **never below 15%** |

```
for each cluster c, largest activation mass first:
  seeds     = top 60 tracks of c by exp(B)
  medoids   = 8 representative seeds (farthest-point sampling)
  shortlist = 1500 library tracks with the highest max-cosine to any medoid,
              minus hidden, played < 24 h ago, or used by an earlier mix today
  taste(t)  = Σ_s a_s · exp(κ·(cos(v_t, v_s) − 1)),   κ ≈ 8     # kernel density over the seeds

  pick 50, pool by pool:
      argmax [ score + τ·Gumbel(seed) − 0.3·max cosine to already-picked − λ·ΔKL(sub-style) ]
      caps: ≤ max(3, 15% of the planned 50) per artist, ≤ 2 per album
            ≤ 1 in 3 of the mix as it comes out per artist; under 5 tracks: no mix
      freshness: ≤ 40% overlap with this slot's last 3 mixes
  store a reason code and reference for every pick (§4.5)
  order (§4.3)
```

- **Kernel density instead of centroid distance** follows the real shape of the taste and stops the same "average" tracks winning daily.
- **A candidate must resemble at least one seed** (similarity to its closest seed ≥ 0.2 on tag similarity). Unrelated music is never used as padding.
- **It must be of the mix's kind (2026-12-24),** or could pass for it (§2.4), and it must fit the core: be at least 0.2 alike to 40% of the seeds, by their weight. For a song whose first kind is that of the mix, and where kinds are not known, 10% is enough. Before, one odd seed with 1% of the weight let in everything like itself. For this, two songs by one artist are compared by how they sound and not held alike for the name. A song that could pass for several mixes goes to the one it fits best. All of this holds for songs often played too.
- **A pool that cannot fill its quota is made up from known music first.** The shortfall is filled from the Familiar, Filler and Rediscover pools under the normal caps, then with twice as many tracks allowed per album (the artist cap stays). Only what is still missing comes from Unheard beyond its quota. For a thin taste the artist cap is doubled too, as a last resort, and after that the mix is simply shorter.
- **No artist has more than a third of the mix as it comes out** (rounded up; added 2026-12-19). The cap of 15% is a share of the planned 50 tracks, and a small library gives mixes of 10 to 25: on the owner's card 14 of 18 songs in the Rock mix were by one artist. What is beyond a third is taken out, the last picked first, which makes the mix shorter and not better filled: there is nothing else in that taste to put in. A duet counts towards the artist whose album it is on. A mix that ends with fewer than five tracks is not offered. If that leaves no mix at all (a listener of one artist, a handful of songs), neither rule is applied.
- **Tracks that fit several clusters equally well are shared out between them** by track id. With tag-only similarity such ties are common: where everything is tagged "Rock", an unplayed album is exactly as close to every rock cluster, and giving them all to one cluster left the other mixes with nothing unheard.
- **Heard and unheard tracks are shortlisted separately** (1,500 each). One shared shortlist fills with the tracks nearest the seeds, which are the ones already played, and starves the Unheard pool in a large library.
- **Date-seeded Gumbel noise** gives daily variety while staying reproducible: every random draw uses a generator seeded by `hash(date, slot, track)`, so regenerating after a reboot gives the identical mix.
- **Calibration** (Steck's re-ranking) keeps sub-styles in proportion to how much of each you play.
- **The Adventurousness setting** has three choices, Familiar, Balanced and Adventurous, and moves the quotas, but never the 15% Unheard floor: 75/10/15, 55/20/25 and 35/30/35. The quotas are shares of the planned 50, and a small library fills none of them: all that fits is taken, whatever they say (on the owner's 308 songs the three gave the same mixes, 2026-12-23). So the mix as it comes out is limited too: with Familiar no more than a quarter is unheard, with Adventurous no more than 65% heard. What is beyond that is taken out, the last picked first, but never below 10 songs. The mix gets shorter, not better filled. Balanced has no such limit, nor has a listener of whom nothing is known yet, nor the mix of new music. The choice is one of the inputs of a day's mixes: another one makes them again at once.
- The familiar-heavy default is supported by data: on Deezer about 84% of tracks in listening sessions are repeats. Unheard and forgotten tracks get their own pools because "discovery inside what you already own" is what a local library can do that streaming cannot.

### 4.3 Sequencing

```
cost(a → b) = 0.40·(1 − cos(v_a, v_b))
            + 0.20·tempo_dist(outro_a, intro_b)        # half / double time allowed
            + 0.15·|energy_out_a − energy_in_b|
            + 0.15·|energy_b − arc(position_b)|        # target energy curve
            + 0.10·camelot_dist(a, b)
hard rules: same artist ≥ 4 positions apart · never 3 Unheard in a row ·
            first 3 tracks are top-activation anchors · gapless-continuous pairs never split
method:     greedy chain → 2-opt → or-opt (single-track moves), n = 50
```

- **Outro → intro features:** a transition is heard at the boundary, not on whole-track averages.
- **A target energy arc** (gentle rise to about two-thirds, then ease off) stops pure smoothness from grouping near-identical tracks.
- **Key weight drops from 0.25 to 0.10:** harmonic mixing matters for beat-matched crossfades and little across a gap between whole tracks.
- These weights are *starting values* with no cited evidence; only listening tests can validate them.
- v0 has no audio features: three top-activation anchors by different artists open the mix, Unheard tracks are spread evenly through the rest, and artists are kept four positions apart (placing the artist with the most tracks left first).

### 4.4 Refresh and feedback during the day

- The `mixes` job is due when the local date has changed since its last success and local time is ≥ 04:00. It was planned as a short-lived `dacos rec` process at the next idle moment. As built, `dacos run` does it on a thread behind the music, at each start and, while it runs, within a second or so of 04:00 or of the clock being set (`crates/dacos/src/arrivals.rs`). A start with a clock that has lost the time keeps the last mixes until the clock is right. The interface takes the new mixes when nothing moves and no finger is down. What plays from yesterday's mix goes on.
- **A day runs from 04:00 to 04:00, and listening is scored as of the start of the day,** not as of the moment the job runs. Plays after that instant count from tomorrow. So the mixes of a day do not depend on when in the day they are built, and building them again gives the same mixes even after more listening. (Scoring as of "now" was tried first: built at noon and again at three, the mixes differed slightly.)
- **The result is saved** as `/.dacos/today.tsv` and used as it is until the day changes. It holds the mixes in play order with each pick's pool and reason, each slot's cluster, and the last three mixes of each slot for the limit on repeats. Clusters are saved as one track from each album, because album numbers change when the library changes and track ids do not. A file that cannot be read is replaced, not fatal.
- All of this is built and tested on the Mac in `crates/dacos-daily`. `dacos run` runs it. The `dacos rec` applet is not built.
- A **skip** or **like** updates the scores for tomorrow; today's mix keeps its order.
- **"Not for this mix"** removes the track from that queue now and adds a negative weight for that cluster only.
- **Hide** removes the track from every mix and queue, now; it stays in the library, greyed, and plays only when chosen.
- **v2, live adaptation:** after two consecutive skips, reorder only the unplayed tail (Familiar forward; the skipped artists and near neighbours back).

### 4.5 Explanations

Every pick stores `(reason code u8, reference id u24)`. The reference falls out of the scoring loop, so explanations are faithful to the computation.

| Code | Text shown |
|---|---|
| FAMILIAR | "On repeat lately" |
| REDISCOVER | "You played this a lot in March 2025" (v0 stores the last-played date instead: "Not played since March 2025") |
| UNHEARD_ARTIST | "Unplayed, from an artist you play a lot" |
| UNHEARD_SIMILAR | "Sounds like *track*" |
| COPLAY | "You often play this with *track*" |
| DISCOVER_SIMILAR | "Fans of *artist* also play this" |
| DISCOVER_GAP | "An album by *artist* you don't have" |
| DISCOVER_FRESH | "New release from *artist*" |

**What v0 shows.** Now Playing has one line of about 24 characters for the reason, so the texts are shorter: "On repeat lately" · "Not played since Mar" (the year instead of the month once it is more than eleven months ago) · "New · artist you play" · "New · like *track*" · "New to you" · "Fits this mix". "Like *track*" is given only when that track has been played and is not the pick itself; in a mix built with no listening to go on (a Library Mix), where the seeds are a sample of unplayed tracks, the line is "New to you". The line appears for a track started from a mix and not for the same track started from an album or from Songs. With tag-only similarity every same-genre track is equally close to every seed, so "like *track*" usually names the mix's strongest track; it becomes meaningful with audio similarity. Since 2026-12-24 the track named is the one most alike, and not the one that weighs most.

### 4.6 Cold start

- **Import history** with the companion (§7.1); imported events count at half weight.
- **No history at all:** "Library Mixes" from clustering the whole library at album level with uniform weights.
- **Ownership is a signal:** albums added in the last 30 days get a mix of their own (§4.9). A decaying activation bonus for them is not built.
- Switch from Library Mixes to personal mixes after about 30 completed plays, cluster by cluster.

### 4.7 Guarding against the recommender rewarding itself

A single-user recommender trained on its own output drifts toward itself.

1. An auto-advanced completion inside a mix counts 0.5; a track you chose counts 1.0.
2. Never less than 15% Unheard per mix.
3. Cluster shares are computed from **intentional** listening only, so a mix left running does not inflate its own cluster.
4. A track appears in mixes on at most 2 of the last 7 days unless it is in the top activation decile.
5. The 8% mass rule and square-root slot allocation keep small tastes alive.
6. After 90 minutes with no button press, completions count at reduced weight.

### 4.8 Extra playlists from the same engine (later)

On Repeat (top activation, 30 days) · Rewind (high valuation, not played in 90 days) · Deep Cuts (unheard tracks by top artists) · Track Radio and Album Radio from the neighbour graph · a "Bridge" playlist between two mixes.

### 4.9 New Music

The mixes above are tastes, so music unlike anything played yet is in none of them. One more mix, "New Music", asks only when a song came. Added 2026-12-23, after a downloaded album of 26 songs was in no mix.

- **In it:** songs added in the last 30 days, played or turned down less than twice, not resting, not hidden, not "not for this mix", and in no other mix of the day. The other mixes are built first and are the same with or without it.
- **When a song was added** is the date of its file: for a song DACOS downloaded, when it came. A file whose tags were edited counts as new again.
- **At most 25 songs, 10 of one artist, and at least 5.** Artists take turns, and each one's songs are spread evenly over the mix. The one-in-three rule does not apply, because new music comes an album at a time.
- **Which songs:** those not in its last three mixes first, then later added ones, with date-seeded chance so that the days differ.
- **None at all when more than half the library is new:** then the card has just been filled, and everything is.
- **Slot 6,** the first after the tastes, always, and last on Home. The reason line is "New · added 21 Dec".

---

## 5. Discovery

### 5.1 What changed in the outside world

- **ListenBrainz now needs a token.** Since 11 December 2025, LB Radio requires a login and API users must send an Authorization header (MetaBrainz attributed the change to AI scrapers). v0.1's anonymous default is gone. The new default is **a free account token with no listens submitted**.
- **Spotify is unusable for discovery.** Recommendations and audio features were removed for new apps in November 2024; in 2026 the hobby tier gained a Premium requirement and lost popularity and top-tracks. It remains useful only for importing your own history.
- **No official similar-artist dump exists**, so v0.1's "offline graph pack" option is impractical.

### 5.2 Where discovery runs

The V1 has 2.4 GHz Wi-Fi, so on-device discovery is possible. The companion still goes first.

| Consideration | Mac companion at sync | On the player over Wi-Fi |
|---|---|---|
| ListenBrainz token | Stored on the Mac | Stored on the player |
| TLS and HTTP | Trivial | `rustls` on MIPS is unconfirmed |
| Memory | Unlimited | A sibling device had about 13 MB available with Wi-Fi on |
| Power | Mains | 3–5 minutes of radio; charger only |
| Quality | Full-precision vectors | Metadata and co-listening scores only |
| Freshness | Only when you sync | Whenever a known network and charger are present |
| Cost to build | None beyond the companion that embeddings already require | Wi-Fi is the last hardware piece in the bring-up order |

**Decision:** build discovery in the companion first, around a **pool**, which is what makes the two paths compatible. The on-device path is later a second implementation of the `DiscoverySource` trait that refills the same pool. A phone link over Bluetooth LE is not worth its cost for one developer.

### 5.3 Companion pipeline (`dacos-sync discover`)

1. **Read from the card:** event log, wishlist, dismissed items, current clusters.
2. **Seeds:** top 40 artists by activation, at least 4 per cluster. Hidden artists are never seeds.
3. **Candidates:**
   - ListenBrainz Labs `similar-artists` and LB Radio artist mode per seed.
   - LB Radio tag mode with each cluster's top styles.
   - **Album gaps:** MusicBrainz release groups by owned top artists that are missing from the library.
   - **Fresh releases:** one call for the last 90 days, intersected locally (reveals nothing about the library).
4. **Filter:** owned (MBID → normalised artist + title → fuzzy), hidden, dismissed, shown in the last 8 weeks.
5. **Score** (*starting weights*):
   ```
   score(c) = Σ_seeds a_seed · sim_LB(seed, artist(c)) · (1 + 0.3·ln(distinct supporting seeds))
            + 0.3 · style_match(c, cluster)
            − 0.2 · popularity_percentile(c)
            − 1.0 · near_dismissed(c)
   ```
6. **Write a pool of 300–600 candidates** to `/.dacos/discover/pool.bin`: metadata, reason, cluster, score, link payload, and cover art already converted to RGB565.

- **The album is the unit of discovery.** People buying FLAC buy albums. Suggested mix of the 30: about 60% new artists, 25% missing albums by owned artists, 15% fresh releases.
- **Etiquette:** at most one call per second, a descriptive User-Agent with the project's URL (never the user's contact details), similar-artist results cached for 30 days. A run takes an estimated 3–5 minutes in the background while files copy.
- **Second source where ListenBrainz is thin:** Last.fm `artist.getSimilar` (non-commercial terms).

### 5.4 On the player

- **Weekly pick:** choose 30 unseen items from the pool, re-weighted by *current* cluster activation. Slots are shared across clusters by the square root of listening share, with at most 2 per artist and at least 60% new artists. A 500-item pool lasts 16 weeks without a sync.
- **Actions:** ♥ Save (wishlist) · ✕ Not for me · **Get it** (full-screen QR code to a MusicBrainz page or a store search). All are logged on the card and read at the next sync. The companion also lists the wishlist with clickable links, which is easier than scanning codes.
- When a suggested album later appears in the library it is marked **acquired**, the strongest positive signal.
- **Wi-Fi refresh (later).** v0.1's event-driven rule survives for it unchanged: run when ≥ 7 days have passed since the last success **and** the device is online, gated on charging, a known network and trusted time, with backoff on failure. Two cheaper uses of Wi-Fi come first: network time for the decay clock, and (opt-in only) submitting listens.

### 5.5 Privacy

| Mode | Leaves your machines | Stays local |
|---|---|---|
| **Default** (token, no listen submission) | Seed artist MBIDs, style tags, a User-Agent, the token | Play history, library contents, timestamps |
| **Account mode** (opt-in) | The above plus submitted listens, which are **public** on ListenBrainz. This is the only route to real collaborative filtering. | Unplayed library contents |
| **Offline** | Nothing | Everything; Daily Mixes are unaffected, Discover stops refreshing |

Seeds sent with a token are attributable to that account. Imported third-party history stays in the companion's data folder on the Mac; the card needs only the derived events. Once on-device refresh is enabled the player itself talks to the network; until then it never does.

### 5.6 Failure handling

| Situation | Behaviour |
|---|---|
| No sync for weeks | Daily Mixes keep working; Discover keeps drawing from the pool until it runs out |
| A source fails | Use the others; keep the old pool if too few new candidates come back (threshold to be chosen) |
| Rate limited (HTTP 429) | Honour the reset header; resume in the same session if short |
| ListenBrainz tightens access again | Token, proper User-Agent, 30-day cache, Last.fm as a second source |

---

## 6. Compute and storage budget (estimates)

Assumptions: 100–200 M scalar int8 multiply-adds per second and 10 MB/s sequential card reads. **The first is measured (2026-12-23, §2.3): 156 M a second in 1x1 convolutions. The second is not (spike 4).**

| Step on the player | Estimate |
|---|---|
| Re-scan the whole event log (365,000 events) | 0.5–1 s |
| Shortlists for six clusters in one pass over 50,000 vectors | 1–2 s |
| Kernel-density taste scores on the shortlists | 0.2–0.4 s |
| Weekly album clustering (600 albums) | < 1 s |
| Selection and sequencing, per mix | about 0.1 s |
| **Daily total** | **about 5–15 s** |
| Full neighbour graph for 50,000 tracks | 15–60 min on the player, so it is built on the Mac |

| Peak RAM for the daily job | Size |
|---|---|
| Per-track state (50,000 × 16 B) | 0.8 MB |
| Album aggregates and vectors | 0.4 MB |
| Album similarity matrix (weekly only) | 0.36 MB |
| Shortlist, co-play table, I/O buffers | about 0.5 MB |
| **Heap total** | **about 2–2.5 MB** |

**Rules that make this hold**
- Numbers live in **flat fixed-width files scanned sequentially in 64 KB chunks**; SQLite is for text and browsing. Per-row database overhead would turn a 0.1 s scan into seconds.
- Integer dot products for vectors; ordinary `f32` for everything touching fewer than about 100,000 values a day (the chip has an FPU).
- The job runs as its own short-lived process, so its memory returns when it exits.

---

## 7. Evaluation

> **Implementation status (2026-12-18).** `dacos-sync` has `scan`, `library-from-history`, `import`, `replay` and `report`. They are tested end to end on synthetic exports in all four formats. **They have not been run on a real export**, and the Last.fm, ListenBrainz and Music.app parsers follow those formats as documented, not as checked against real files. §7.5 has the commands and what the first synthetic replay showed.

### 7.1 Importing history (`dacos-sync import`)

| Source | Gives | Limits |
|---|---|---|
| Spotify extended streaming history | Timestamps, ms played, end reason, shuffle, skip flag | Another policy chose those tracks |
| Last.fm / ListenBrainz scrobbles | Play timestamps | Positives only |
| Music.app library | Play count, skip count, last played | Aggregates; one pseudo-event at "last played" |

Map to local files by ISRC and MBID, then normalised artist + title with duration within ±3 s, then fuzzy match. Unmatched events become "ghost" plays that still feed artist-level activation and are ground truth for Discover. **Report the match rate; below about 60% replay means little.**

As built:

- **Matching order:** identifier (ISRC or MusicBrainz recording id) → exact normalised artist + title → loose (edition notes such as "Remastered 2011" and "feat. X" dropped, leading "The" ignored) → fuzzy (same artist, title within a few typos). Several candidates are settled by album, then length, then lowest id.
- **Spotify has no ISRC in its export**, so Spotify plays match by name only. Looking ISRCs up needs the Web API and is not built.
- **What each source can say.** Spotify: listening time, why a stream ended, shuffle, and whether you picked the track. Last.fm and ListenBrainz: only that a track was heard, so each scrobble is imported as heard through. Music.app: totals only; each count becomes one play at its last date, or with `--spread-play-counts` that many plays spaced evenly since the track was added (which invents timestamps).
- **Ghosts** are written to a separate file (`--ghosts`), not to the event log, which can only refer to library tracks. They are not yet fed into artist-level activation.
- **No music files yet?** `library-from-history` builds a stand-in library from the plays themselves, so replay can run on real listening today. It contains only what was played (nothing owned-but-unheard), and has genre tags only where Music.app supplied them, so its mixes' themes are arbitrary.
- **The library index** is a tab-separated file with one line per track (`id, artist, album_artist, album, title, disc, track, duration_s, year, genres, isrc, mb_recording, path, size, mtime, missing`). `dacos-sync scan` writes it from a folder of music; any other tool can too.
- **Track ids survive rescans.** A file at a known path keeps its id whatever happens to its tags. A file at a new path whose tags match a track that has gone missing is that track, moved or renamed, and takes over its id. A track whose file is not found is kept and marked missing (and hidden from mixes), so it gets its id back if the file returns; `--forget-missing` drops it, and its id is still never reused.
- **A song stored twice is one track.** A card often holds a file under its artist and again in a playlist folder. Two index lines with the same artist, title, album, disc and track number, and the same length (within two seconds) or the same size, are copies. The one with the lowest id whose file is present is kept: the recommender sees only it, events naming a copy are counted for it, and the lists show it once. The same song on another album is still a separate track.
- **Scanning has only been tested on generated files** (small WAV and FLAC files tagged with the same library the scanner reads with). It has not been run on a real collection, so odd tagging from other programs is untested.

### 7.2 Offline replay: a regression test, not a taste test

```
for each week D in the last 12 months of history:
    fit everything on events before D
    generate the mixes for D
    compare with what was actually played in D … D+7
```

- **Metrics:** recall@50 and NDCG at track and artist level; calibration of `q` against what happened to tracks that *were* played; intra-list diversity; **mix stability** (day-to-day overlap of each slot's artists; share of days a slot keeps its name).
- **Baselines to beat:** random, all-time top played, most recent, activation alone.
- **What it cannot do:** the log came from a different policy, and unheard tracks can almost never score. **Do not tune the pool quotas on replay.** Use it to catch regressions, fit `d`, sanity-check valuation and measure stability.

### 7.3 Online tests with one listener

- **Interleaving for selection changes (preferred):** build a mix by alternately drafting from variant A's and B's rankings, tag each track with its variant id in the event log, and compare completion per variant within the same sessions.
- **Randomised alternate days** (in blocks of two) for whole-list changes such as sequencing.
- **Power:** detecting a skip-rate change from 25% to 20% needs about 1,100 presentations per arm, roughly 8 weeks of alternating days. One listener produces little data; change one thing at a time.

### 7.4 Metrics that matter, in order

1. Context-weighted early-skip rate inside mixes. **Target: under 25% after two weeks.**
2. Completion rate, and tracks played before leaving a mix.
3. Share of listening time spent in mixes.
4. Unheard-pool completion: is exploration finding music you finish?
5. Mix stability and library coverage.
6. Discover: save rate and acquired rate.

### 7.5 Running it

Keep exports and everything derived from them in `data/`, which git ignores.

```bash
# With music files: read their tags into a library index (rerun after adding music)
cargo run --release -p dacos-sync -- scan --music /path/to/music --library data/library.tsv

# No music files yet: build a stand-in library from the history itself
cargo run --release -p dacos-sync -- library-from-history --out data/library.tsv \
    --spotify data/spotify --lastfm data/lastfm.csv --listenbrainz data/listenbrainz --apple-music data/Library.xml
#   (use a different file name from a scanned library: scan refuses to write over a stand-in)

# Match history to the library and write an event log
cargo run --release -p dacos-sync -- import --library data/library.tsv --out data/history.log \
    --ghosts data/ghosts.tsv --utc-offset 2 --spotify data/spotify

# Replay the last year, weekly, and keep the numbers
cargo run --release -p dacos-sync -- replay --library data/library.tsv --events data/history.log --json data/replay.json

# Skip rates and listening time from any event log (later: the player's own)
cargo run --release -p dacos-sync -- report --events data/history.log

# Today's mixes as text, with the reason for every track; kept in today.tsv until tomorrow
cargo run --release -p dacos-sync -- mixes --library data/library.tsv --events data/history.log \
    --state data/today.tsv --utc-offset 2

# The same mixes on the simulated player (it reads and writes the same today.tsv)
cargo run --release -p dacos-sim -- --library data/library.tsv --events data/history.log
```

`mixes` and the simulator also take `--date YYYY-MM-DD` to look at another day without saving, and both run on an invented library and listener when given no `--library`.

`replay` prints three tables: how well the mixes and four baselines (activation only, most recent, top played, random) predicted the following week at track and artist level; how well valuation predicted whether played tracks were finished; and the mixes' own structure (pool shares, diversity, slot stability, library coverage).

**What the first synthetic replay showed, and what was changed.** The listener was invented (three genres, four known artists in each, a small set of favourites replayed for 300 days), so the numbers mean nothing about real listening. It still exposed two things about the engine.

| Observation | Cause | What was done | Result on the same replay |
|---|---|---|---|
| Valuation predicted worse than always guessing the average finish rate (log-loss 0.585 against 0.399). It said 97% where 86% was observed. | Scrobbles from Last.fm and ListenBrainz contain no skips, so they counted as "finished" evidence that nothing could contradict. | Scrobbles got their own play ending. They count for activation and not for valuation, and replay no longer scores valuation against them. | Log-loss 0.539 against 0.514. The bias is gone: predictions now spread from 55% to 86% around an observed 77–80%. It still does not beat the constant, and here it cannot: the invented listener finishes every track at the same 80% rate, so there is nothing per-track to learn. |
| Pools came out 39% familiar / 4% rediscover / 46% unheard / 12% filler, against a 55 / 20 / 25 target. | First reading: two tracks per album could not fill the Familiar quota. That was only part of it. | A shortfall is now made up from known music first, with twice as many tracks allowed per album, before Unheard goes past its quota. | **Unchanged**, because for this listener the limit is the artist cap: four known artists at seven tracks each is 28 known tracks in a mix of 50, whatever the album cap. A test with more known artists confirms the new order does fill the Familiar quota there. |

Whether 46% unheard is a fault is a product question, not a bug: a listener who knows four artists in a taste gets a mix that is half other artists of that taste. Real history will show how often that happens. The artist cap (`artist_cap_share`, 15%) is the setting that governs it.

A third change came out of writing the tests for these: tracks equally close to several clusters are now shared out between them (§4.2).

**A finding from putting the mixes on screen, and its fix: a library without genre tags got arbitrary clusters.** A stand-in library built from history has no genres and no years unless the history came from Music.app, and v0's only link between two different artists was a shared genre or decade. On the synthetic stand-in library (248 tracks, one of them with a genre) the day's mixes were one of 50 tracks drawn from 20 albums of every style and three of 8 tracks from 2 albums each.

Two changes fixed it. Similarity now includes how much two artists are played together (§3.5), and the choice of how many clusters to make no longer counts two albums by one artist as evidence of a taste (§4.1).

| Library | Listener | Before | After |
|---|---|---|---|
| Invented, all tags removed | Keeps to one taste per sitting (five tastes) | Arbitrary groups | Five mixes of 39–50 tracks, each 100% one taste |
| Invented, tagged | The same | Five mixes, one per genre | The same five mixes, the same pool counts |
| Synthetic stand-in, untagged | Picks a style at random for every play | 50 / 8 / 8 / 8 tracks | 32 / 36 / 32 tracks, still mixed in style |
| Synthetic tagged library (the replay above) | The same random listener | Recall 37.9%, pools 39 / 4 / 45 / 12 | Recall 38.3%, pools 39 / 4 / 45 / 12 |

The third row is the honest limit: co-play finds the pattern in the listening, and that listener has none (440 of its 614 sittings mix styles), so its mixes are even in size and still arbitrary in content. How much pattern real listening has is unknown until real history is imported.

**What an untagged library still cannot do:** reach music by artists never played (in a stand-in library there is none anyway, since it holds only what was played), and name its mixes (they are "Daily Mix N").

Recall for the mixes was well above random (38% against 14%) and well below ranking by activation alone (77%). For a listener who replays a few favourites that is expected: the mixes spend much of their length on music not heard before, which replay cannot credit (§7.2).

---

## 8. Roadmap

| | **v0: tags + history** | **v1: audio from the Mac** | **v2: graph, bandits, discovery** |
|---|---|---|---|
| Data | Event log (**first**), history import | Analyzer, sidecars, golden test | Co-play edges, album PMI |
| Scores | Activation + valuation + satiation | Neighbour priors for unheard tracks | Thompson sampling on pool quotas |
| Similarity | Metadata + artist co-play | 64-d int8 audio + styles | + track-level co-play |
| Clustering | Agglomerative on genre tags and artist co-play | Blended audio + style; style-based names | |
| Mixes | Three pools, caps, Gumbel, reason codes; ordering by artist spacing | Kernel-density taste, calibration, outro→intro sequencing with an energy arc | Live skip-aware reordering; "right now" shelf |
| Discovery | — | — | Companion pool, weekly pick, wishlist round trip; later Wi-Fi refresh |
| Evaluation | Replay harness and baselines | Recall test for quantisation | Interleaving harness |
| **Done when** | Replay beats the baselines at artist level; daily job < 15 s and < 3 MB on the device | int8 recall@20 ≥ 0.85; skip rate in mixes < 25% over two weeks; slot names stable on > 80% of days | Unheard completion within 10 points of Familiar; one interleaved experiment finished |

**First three recommender spikes**
1. On the player: int8 dot-product throughput, card read speed, event-log scan time.
2. On the Mac: Discogs-EffNet through `ort` on 200 tracks, the golden test, the quantisation recall test.
3. With real exports: import the owner's history, report the match rate, run the v0 replay.

---

## 9. What changed from v0.1

| v0.1 | v0.2 | Why |
|---|---|---|
| On-device embeddings via `tract-onnx`, "about 2 s per track" | Embeddings computed on the Mac, shipped as int8 sidecars | No model fits 64 MB; estimated 15–30 s per track on this CPU |
| 128-d int8 embedding + hashed metadata + DSP, concatenated | 64-d int8 Discogs-EffNet vector; styles and DSP kept as separate features | Cleaner similarity; styles name the mixes |
| One affinity score, 21-day exponential half-life, logistic squash | Activation (power law, d = 0.5) + valuation (hierarchical Beta) | Forgets too fast; mixes "how much" with "how well"; saturates |
| Skips discounted only in whole-library shuffle | Context-weighted skips; session ends are not skips | A skip's meaning depends on context |
| Weighted spherical k-means on 500 tracks, Hungarian matching | Deterministic agglomerative clustering of 600 albums, weekly, daily hysteresis, permutation matching | Stability; one album must not become a cluster |
| Candidates = 400 tracks nearest the centroid | Kernel density over the cluster's top seeds | Centroids pick the most average tracks |
| `0.45·sim + 0.35·familiar + 0.20·rediscover` | Three pools with quotas (55 / 20 / 25) | Terms were not on comparable scales; similarity alone predicts poorly |
| 70% familiar / 30% rediscovery | Familiar / Rediscover / **Unheard** with a 15% floor | Unplayed owned music deserves its own pool |
| Whole-track transition cost, key weight 0.25 | Outro → intro cost, energy arc, key weight 0.10 | Transitions are heard at the boundary |
| "Mix names from top artists" | Names from Discogs styles, artists as subtitle | Human-meaningful and stable |
| Anonymous ListenBrainz mode | Free token, no listens submitted | LB Radio has required a token since Dec 2025 |
| Discovery on the device over Wi-Fi | Companion first with a pool; Wi-Fi refresh later | Memory, TLS and bring-up order |
| Offline graph pack (option D) | Dropped | No official similarity dump |
| Essentia licence "CC BY-NC-ND" | CC BY-NC-SA 4.0 | Corrected |
| SQLite tables for features and mixes | Flat fixed-width files for numbers; SQLite for text | Scan speed on this CPU |
| Replay evaluation as the judge | Replay for regressions; interleaving for taste | The log came from a different policy |
| **Unchanged** | Product behaviour, on-device mixes, date-seeded determinism, artist/album caps, reason strings, event-driven discovery rule, QR "get it", cold-start Library Mixes, no telemetry | |

---

## 10. What v0 does and does not implement

Built and tested in `crates/dacos-rec` (93 unit and end-to-end tests on synthetic libraries) and, for the last three rows, `crates/dacos-daily` (34 tests on an invented library and listener):

| Part | State in v0 |
|---|---|
| Event rewards (§3.1) | Implemented, including flick, streak, "replaced", shuffle and imported weights, and scrobbles as activation-only evidence. The classifier streams the log with a five-play window. |
| Activation and valuation (§3.2–3.4) | Implemented. The intent multiplier applies to both. |
| Similarity (§2.4, §4.1) | Tags: same album 1.0, same artist 0.8, shared genre 0.3, same decade 0.1; albums weigh genre cosine 0.6, same artist 0.3, closeness in years 0.1. Plus artist co-play: up to 0.4 between tracks, weight 0.4 × confidence between albums. Evidence that is missing for a pair drops out and the rest is renormalised. Since 2026-12-23 also sound, where it is known (§2.4). |
| Co-play (§3.5) | Sessions cut at 30 minutes of silence; per artist pair, sessions together above chance; confidence from the number of sessions; the recommender's own mixes excluded; 512 artists tracked. |
| Clustering (§4.1) | Implemented with the separation criterion (scored without same-artist pairs), a minimum likeness for joining a cluster (albums like nothing else are left out), genre families, the 8% mass rule, slot matching by permutation, daily re-assignment with hysteresis, weekly re-clustering, and early re-clustering when 25% of activation is in unseen albums. |
| Mix building (§4.2) | Three pools with quotas, the 15% Unheard floor, Thompson sampling, date-seeded Gumbel noise, diversity penalty, artist/album caps, shortfalls made up from known music first, ties shared between clusters, the recent-overlap cap, the valuation gate, satiation, "not for this mix", hide. |
| Sequencing (§4.3) | Anchors, even spread of Unheard, artist spacing. No tempo, energy or key. |
| Cold start (§4.6) | Library Mixes below 30 positive plays. The switch to personal mixes is all at once, not cluster by cluster. |
| Reasons (§4.5) | Stored per pick: Familiar, Rediscover (last played), Unheard from a known artist, Unheard close to a seed, Fits. Shown as one short line on Now Playing. |
| Daily job (§4.4) | The day from 04:00, scored as of its start; yesterday's clusters and each slot's last three mixes carried forward; saved to a file and reused until the day or the inputs change. Run by `dacos run`, at each start and when the day turns. |
| Names (§4.1) | From genre tags: share × lift, at most 18 characters, decade to tell same-genre clusters apart, numbered when there are no tags. Kept per slot between clusterings. |
| Catalogue for the interface | Artists, albums and songs from the library index; compilations under album artist and guests; missing files left out. |

**Not in v0:** audio similarity and style-based names; calibration on sub-styles; track-level co-play (the top-8 co-played tracks per track); the neighbour prior for never-played tracks; the per-track cap of 2 mix appearances in 7 days; the 90-minute passive-listening guard (the log has no button-press signal); the "listening days" fallback (plays logged with an untrusted clock get a nominal age of 30 days); time-of-day tables; discovery; removing a hidden or "not for this mix" track from today's saved mix at once (it acts at the next build).

**Measured on the development Mac, not the player:** for a synthetic 50,000-track library with 365,000 events, scoring took about 40 ms, co-play about 30 ms and clustering plus the mixes about 220 ms (release build). This says the algorithms have the intended complexity; it says nothing yet about the player's CPU, where §6's estimates still stand until spike S4.

**Determinism caveat:** the random integer stream is identical on every platform, but the float maths (`ln`, `exp`, `powf`) goes through each platform's library. A mix regenerated on the same machine is identical; the Mac and the player may differ in a tie.

---

## Sources

- Relistening and repeat consumption: [Reiter-Haas et al. (ACT-R)](https://arxiv.org/abs/2108.02138) · [Tran et al., RecSys 2025 (REACTA, Deezer)](https://arxiv.org/abs/2507.17356)
- Skips in context: [Google Research on YouTube Music](https://research.google/blog/transformers-in-music-recommendation/) · [Meggetto et al.](https://strathprints.strath.ac.uk/78436/)
- Selection: [Steck, calibrated recommendations](https://dl.acm.org/doi/10.1145/3240323.3240372) · [Chapelle and Li, Thompson sampling](https://papers.nips.cc/paper/2011/hash/e53a0a2978c28872a4505bdb51db06dc-Abstract.html) · [Spotify on Daily Mix](https://newsroom.spotify.com/2018-05-18/how-your-daily-mix-just-gets-you/)
- Models and tools: [Essentia models](https://essentia.upf.edu/models.html) · [`ort` Core ML provider](https://docs.rs/crate/ort/latest/source/src/ep/coreml.rs) · [MERT](https://huggingface.co/m-a-p/MERT-v1-95M) · [MuQ](https://github.com/tencent-ailab/MuQ) · [LAION-CLAP](https://huggingface.co/lukewys/laion_clap) · [bliss-rs](https://github.com/Polochon-street/bliss-rs) · [embedding quantisation](https://huggingface.co/blog/embedding-quantization)
- Services: [MetaBrainz on the token requirement](https://blog.metabrainz.org/2025/12/11/we-cant-have-nice-things-because-of-ai-scrapers/) · [ListenBrainz API](https://listenbrainz.readthedocs.io/en/latest/users/api/) · [Labs similar-artists](https://labs.api.listenbrainz.org/similar-artists) · [Troi](https://github.com/metabrainz/troi-recommendation-playground) · [Spotify Feb 2026 changes](https://developer.spotify.com/blog/2026-02-06-update-on-developer-access-and-platform-security) · [Spotify data export guide](https://support.spotify.com/us/article/understanding-your-data/)
- Full research report with all citations: [reports/DACOS on TempoTec V1.md](../reports/DACOS%20on%20TempoTec%20V1.md)
