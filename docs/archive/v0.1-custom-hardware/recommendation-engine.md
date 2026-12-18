# DACOS: Recommendation Engine

Draft v0.1 · 2026-11-10 · Part of the [DACOS PRD](PRD.md)

**In one line:** Daily Mixes are built entirely on the device. Each track gets a "sound + metadata" vector, listening history becomes an affinity score, and the top tracks are clustered into 3–6 tastes. Each taste becomes a ~50-track mix of familiar and rediscovered tracks, ordered for smooth flow. Weekly discovery runs when **≥ 7 days have passed and the device is online**. It sends anonymous taste seeds to open music-graph services (ListenBrainz/MusicBrainz), ranks the candidates on the device, and shows ~30 suggestions with QR "get it" links.

Everything lives in the `dacos-rec` crate, inside the `dacos-core` process.

---

## 1. Overview

```mermaid
flowchart LR
    subgraph Offline["On device, always (offline)"]
        LIB["Library index<br/>(tags, MBIDs)"] --> FX["Feature extraction<br/>(while charging)"]
        FX --> VEC["Track vectors"]
        HIST["Listening events<br/>(plays, skips, likes)"] --> AFF["Affinity scores"]
        VEC --> CL["Taste clusters"]
        AFF --> CL
        CL --> DM["Daily Mixes ×3–6<br/>(refresh daily)"]
    end
    subgraph Online["When ≥ 7 days have passed and online"]
        CL --> SEEDS["Taste seeds<br/>(artist/recording MBIDs)"]
        SEEDS --> API["ListenBrainz / MusicBrainz<br/>Cover Art Archive"]
        API --> RANK["On-device ranking<br/>+ filtering"]
        RANK --> DW["Discover Weekly ×30"]
    end
    DM -->|feedback| HIST
    DW -->|feedback| HIST
```

---

## 2. Data

### 2.1 Signals

| Signal | Source | Notes |
|---|---|---|
| Metadata | Tags (`lofty`) | Artist, album artist, album, genre, year, duration, format, MusicBrainz IDs (if tagged with Picard), ReplayGain, BPM tag |
| Play events | `dacos-audiod` | Start time, ms listened, end reason (completed / skipped / stopped), context (mix N, album, search, shuffle, discover) |
| Explicit feedback | UI and buttons | ♥ like, hide track/artist, "not for this mix", "not for me" (discover) |
| DSP features | Computed on device | Tempo, key/mode, loudness (EBU R128), dynamic range, spectral centroid/flatness, onset density, MFCC statistics |
| Audio embedding (optional, pluggable) | Small neural model through `tract-onnx` | 128-d, int8, about 128 bytes per track |

### 2.2 Schema (SQLite, sketch)

```sql
CREATE TABLE track (
  id INTEGER PRIMARY KEY, path TEXT UNIQUE, mtime INTEGER,
  title TEXT, artist TEXT, album TEXT, album_artist TEXT, genre TEXT, year INTEGER,
  duration_ms INTEGER, sample_rate INTEGER, bit_depth INTEGER,
  mb_recording_id TEXT, mb_artist_id TEXT, mb_release_id TEXT
);
CREATE TABLE play_event (
  id INTEGER PRIMARY KEY, track_id INTEGER, started_at INTEGER,
  listened_ms INTEGER, end_reason TEXT,      -- completed | skipped | stopped
  context TEXT                               -- mix:3 | album | search | shuffle | discover
);
CREATE TABLE feedback (track_id INTEGER, artist TEXT, kind TEXT, scope TEXT, at INTEGER);
CREATE TABLE track_features (
  track_id INTEGER PRIMARY KEY, model_version INTEGER,
  embedding BLOB,                            -- 128 × i8, NULL if no model
  bpm REAL, camelot INTEGER, loudness_lufs REAL, energy REAL, dsp BLOB
);
CREATE TABLE mix (id INTEGER PRIMARY KEY, day TEXT, slot INTEGER, title TEXT, centroid BLOB, hue INTEGER);
CREATE TABLE mix_track (mix_id INTEGER, position INTEGER, track_id INTEGER, reason TEXT);
CREATE TABLE job_state (name TEXT PRIMARY KEY, last_success_at INTEGER, last_attempt_at INTEGER,
                        failures INTEGER, next_retry_at INTEGER);
CREATE TABLE suggestion (
  id INTEGER PRIMARY KEY, week TEXT, mb_recording_id TEXT, mb_artist_id TEXT,
  title TEXT, artist TEXT, release TEXT, art_path TEXT, reason TEXT,
  state TEXT                                 -- new | saved | dismissed | acquired
);
```

### 2.3 Feature extraction

- **When:** new tracks join a queue. The queue runs only while charging, or while idle with battery above 50%, at `nice 19`. It can be paused and resumed.
- **What:**
  1. Decode three 10 s windows (at 25%, 50% and 75% of the track).
  2. Downmix to mono and resample to the model's rate.
  3. Compute a log-mel spectrogram.
  4. From the same audio, compute tempo (onset autocorrelation), key (chroma + key profiles, mapped to the Camelot wheel), loudness (`ebur128`) and spectral statistics.
- **Budget:** about 2 s per track on the target CPU (measured in spike S4). At that rate, 10k tracks take about 5.5 h on the charger, done once.
- **Embedding model options**

| Option | Quality | Licence | Use |
|---|---|---|---|
| **DSP features + metadata only** | Good for tempo/energy/genre flow; weaker on "sounds like" | No risk | **v1 default**; always available |
| Essentia Discogs-EffNet / similar MTG models | Strong music-style embeddings | **Non-commercial** (Essentia states CC BY-NC-ND 4.0; proprietary licence on request) | Personal / non-commercial builds |
| Our own model (contrastive training on Creative Commons music, e.g. FMA, checking each track's licence) | Good, and fully ours | Ours | Commercial launch |

### 2.4 Track vector

```
v(t) = normalize( concat( a · e_audio(t),          // 128-d embedding (zeros if no model)
                          b · e_meta(t),           // genre tokens hashed to 32-d + decade one-hot
                          c · z(dsp(t)) ) )        // ~12 standardized DSP features
initial weights: a = 1.0, b = 0.5, c = 0.3  (tuned in offline evaluation)
```

Similarity is the cosine of two vectors. A 50k-track library is about 7.5 M multiply-adds per query, which is milliseconds, so no approximate-nearest-neighbour index is needed.

---

## 3. Daily Mixes

### 3.1 Affinity: how much you like a track right now

```
affinity(t) = Σ_events  w(e) · 0.5^((now − time(e)) / H)      H = 21-day half-life

w(completed ≥ 80%)        = +1.0
w(partial 30–80%)         = +0.4
w(early skip < 30 s/20%)  = −0.8   (−0.4 if the skip happened in whole-library shuffle)
w(chosen on purpose)      = +0.5   (album/search/manual play: an intent bonus)
like (♥)                  = +3.0   (no decay)
hide                      → excluded everywhere
```

The score is squashed to `[0, 1]` with a logistic curve to give `aff(t)`. Artist affinity is the log-sum of that artist's track affinities, so one obsessively replayed song doesn't dominate.

### 3.2 Taste clusters (what makes Mix 1 differ from Mix 2)

1. **Seed set S:** tracks with positive affinity in the last 90 days, capped at the 500 strongest. If |S| < 40, use cold-start mode (§3.6).
2. **Clustering:** weighted spherical k-means++ on `v(t)`, with weight = affinity. Try k = 3…6 and choose the k with the best silhouette, penalising clusters smaller than max(12 tracks, 8% of S).
3. **Stable identity:**
   - Start from yesterday's centroids.
   - Match new clusters to old ones with the Hungarian algorithm on cosine distance.
   - "Daily Mix 2" therefore stays the jazz one. A cluster that disappears frees its slot.
4. **Upgrade (v2):** build a kNN graph over the whole library, with edges weighted by cosine similarity plus a co-play boost for tracks heard in the same session. Run Leiden community detection and intersect the communities with affinity. This captures "things I play together", not just "things that sound alike".

### 3.3 Building one mix (target ≈ 50 tracks)

For each cluster `c` with centroid `μ_c`:

1. **Candidate pool:** the 400 library tracks closest to `μ_c`, excluding hidden tracks and tracks already placed in a higher-priority mix today.
2. **Score each candidate:**

```
familiar(t)    = aff(t)
rediscover(t)  = sim(t, μ_c) · (1 − aff_recent(t)) · staleness(t)   // staleness grows with days since last play, capped at 180 d
score(t)       = 0.45·sim(t, μ_c) + 0.35·familiar(t) + 0.20·rediscover(t)
                 − 0.5·skip_rate(t) − recent(t)                        // recent: 1.0 if played < 24 h ago, 0.3 if < 72 h
```

3. **Select with quotas and diversity (MMR):**
   - Fill ~70% from the familiar pool (`aff ≥ 0.3`) and ~30% from the rediscovery pool.
   - Each pick is `argmax_t [ score(t) − 0.3 · max_{s∈picked} cos(v_t, v_s) ]`.
   - Hard limits: ≤ 3 per artist, ≤ 2 per album, no track in two mixes on the same day.
   - The **Adventurousness** setting moves the split between 85/15 and 50/50.
4. **Order for flow:**
   - Open with 2–3 top-affinity "anchor" tracks so the mix is recognisable at once.
   - Then chain greedily by lowest transition cost, and improve the chain with 2-opt (cheap at n = 50):

```
cost(a, b) = 0.35·tempo_dist(a,b) + 0.25·key_dist(a,b) + 0.20·|energy_a − energy_b|
           + 0.20·(1 − cos(v_a, v_b)) + ∞·[same artist]
tempo_dist = min(|ln(b/a)|, |ln(2b/a)|, |ln(b/2a)|) / ln(1.25), capped at 1   // allows half and double time
key_dist   = Camelot-wheel steps / 6
```

   - Finally, never place more than 2 rediscovery tracks in a row.
5. **Name and cover:**
   - Title: "Daily Mix N", subtitle "Artist A, Artist B and more" (the top artists by affinity contribution).
   - Cover: a 2×2 album-art mosaic plus a colour band whose hue is the dominant colour of the cluster's art, mapped to the e-ink palette.
6. **Determinism:** every tie-break uses an RNG seeded with `hash(date, slot)`. Regenerating after a reboot gives the identical mix.

### 3.4 Refresh

- The `mixes` job is due when the local date has changed since its last success **and** local time is ≥ 04:00.
- It runs at the next idle moment, or at the first wake after 04:00. An RTC alarm can wake the device for it while charging.
- It takes under 10 s, so it may run on battery.

### 3.5 Feedback during the day

- A **skip** or **like** updates affinity immediately. The current mix keeps its order (as on Spotify), and the change shows up tomorrow.
- **"Not for this mix"** removes the track from that mix's queue now and adds a negative weight for that cluster only.
- **Hide** removes the track everywhere, now.

### 3.6 Cold start

- With no history, the whole library is clustered with uniform weights into 4–6 **Library Mixes** (by sound and genre).
- Optional onboarding asks the user to pick 3 favourite artists, which gives those artists +3 affinity.
- After 30 or more completed plays, the engine switches to personal mode.

### 3.7 Extra generated playlists (P2, same engine)

| Playlist | Rule |
|---|---|
| On Repeat | Top affinity in the last 30 days |
| Rewind | High affinity 6–24 months ago, not played in 90 days |
| Deep Cuts | Never-played tracks by your top artists |
| Decades | Per-decade mixes over the clusters |
| Time of day | Clusters weighted by your hour-of-day listening pattern |

---

## 4. Weekly discovery (online)

### 4.1 When it runs

The rule: **run if at least 7 days have passed since the last successful run AND the device is online.** It is not a fixed weekly schedule, so if the device was offline for 3 weeks, it runs the moment it connects.

```rust
const PERIOD: Duration = Duration::from_secs(7 * 24 * 3600);

/// `now` is None until the wall clock is trusted (NTP synced since the last RTC reset).
fn discovery_due(st: &JobState, now: Option<UtcTime>) -> bool {
    let Some(now) = now else { return false };
    match st.last_success_at {
        None => true,                        // never ran
        Some(last) if now < last => true,    // clock went backwards: run and reset
        Some(last) => now - last >= PERIOD,
    }
}

/// Called on: NetworkOnline, ChargerConnected, Wake, DailyTick, UserRequestedRefresh.
async fn on_event(ev: SystemEvent, cx: &Ctx) {
    let st = cx.jobs.get("discovery");
    let forced = matches!(ev, SystemEvent::UserRequestedRefresh);
    let now = cx.clock.trusted_utc();

    if !forced && !discovery_due(&st, now) { return; }
    if !forced && st.next_retry_at.is_some_and(|t| cx.clock.now() < t) { return; }
    if !(cx.power.charging() || cx.power.battery_pct() >= 30) { return; }

    if !cx.net.online_unmetered_noncaptive() {
        // Wi-Fi is normally off: while charging, look for a known network now and then.
        if cx.power.charging() { cx.net.request_opportunistic_connect(); }
        return;
    }

    match run_discovery(cx).await {
        Ok(list) if list.len() >= 20 => {
            cx.store.save_suggestions(&list);
            cx.jobs.mark_success("discovery", now.unwrap());
        }
        Ok(_) | Err(_) => cx.jobs.mark_failure_with_backoff("discovery"), // 15 min → 1 h → 4 h → 12 h → 24 h cap
    }
}
```

**Opportunistic Wi-Fi.** Wi-Fi is off by default to save power. When discovery (or an OTA check) is due and the device is charging, `dacos-net` turns Wi-Fi on and looks for known networks for up to 60 s. If it finds none, it tries again every 2–4 h while still charging. On battery, discovery only uses Wi-Fi that is already on for another reason. Setting: *Background Wi-Fi: on charger only (default) / always / never.*

**Trusted time.** The RTC can drift or reset. Discovery only runs online, so the clock is NTP-synced (`ntpd-rs`) first. If NTP is blocked, the `Date` header of an HTTPS response is used instead.

### 4.2 Solution options

| | Option | How it works | Pros | Cons | Recommendation |
|---|---|---|---|---|---|
| **A** | **Open music graph, anonymous** | The device sends only seed artist/recording MBIDs to ListenBrainz (LB Radio similar-artists and tag endpoints) and MusicBrainz, then ranks and filters locally | No account; free and open data; listening history stays on the device | Less personal than collaborative filtering over your full history; similarity data is still growing | **v1 default** |
| **B** | **ListenBrainz account (opt-in)** | The device submits ("scrobbles") listens to the user's LB account in batches. The weekly run fetches LB's collaborative-filtering recommendations and its weekly exploration playlist. | Real collaborative filtering at scale; free | Listening history is shared with ListenBrainz and public there; the CF endpoint is marked experimental | **v1 opt-in** |
| **C** | **DACOS cloud service** | The device uploads a compact taste vector (cluster centroids). The server does nearest-neighbour search over a large catalogue of embeddings plus CF. | Best "sounds like" discovery | Running costs; catalogue audio rights; privacy policy; operations | Only for a commercial launch at scale |
| **D** | **Offline graph pack** | Weekly download of a compressed artist-similarity graph (e.g. 300k artists × top-20 neighbours ≈ 30 MB), built from open MusicBrainz/ListenBrainz data dumps. All matching is local. | Maximum privacy: nothing about your taste leaves the device | Large download; we build and host the graph; check dump licences | v2 "privacy max" mode |
| ✗ | Spotify Web API | — | — | Since **27 Nov 2024**, new apps can't use Recommendations, Related Artists, Audio Features or preview URLs | Not usable |

The code defines a `DiscoverySource` trait, so B, C and D plug in next to A without touching ranking or UI.

### 4.3 Recommended pipeline (Option A, plus B when enabled)

```mermaid
flowchart TB
    S1["1. Seeds<br/>top artists per taste cluster<br/>+ liked tracks"] --> S2["2. Identify<br/>MBIDs from tags → else AcoustID fingerprint<br/>→ else MusicBrainz text search"]
    S2 --> S3["3. Candidates<br/>LB Radio: similar artists + tags<br/>(+ LB CF recs in account mode)"]
    S3 --> S4["4. Enrich<br/>MusicBrainz metadata · Cover Art Archive"]
    S4 --> S5["5. Filter<br/>owned · hidden · suggested in last 8 weeks"]
    S5 --> S6["6. Rank on device<br/>similarity · taste fit · novelty · diversity"]
    S6 --> S7["7. Discover Weekly<br/>30 tracks + reasons"]
    S7 --> S8["8. User actions<br/>save · not for me · get it (QR)"]
    S8 -->|feedback| S1
```

1. **Seeds**
   - The top 25 artists by affinity over 90 days, **stratified** so every taste cluster contributes at least 3, plus up to 10 liked tracks.
   - Hidden artists are never seeds.
2. **Identify**
   - Use MusicBrainz IDs from tags first.
   - If a file has none, compute a Chromaprint fingerprint (`rusty-chromaprint`) and look it up with AcoustID. Note that AcoustID is free for non-commercial use and has commercial plans.
   - Fall back to MusicBrainz text search.
   - Results are cached forever, so each track is identified once.
3. **Candidates (ListenBrainz API, documented endpoints)**
   - `GET /1/lb-radio/artist/{seed_artist_mbid}` with `mode`, `max_similar_artists`, `max_recordings_per_artist`, `pop_begin`, `pop_end`. Returns similar artists with recordings and listen counts. Set `pop_begin`/`pop_end` to favour mid- and low-popularity tracks, which makes for better discovery.
   - `GET /1/lb-radio/tags` with `tag` (repeatable), `operator`, `pop_begin`, `pop_end`, `count`. Takes the top genre tags of each taste cluster.
   - Account mode: `GET /1/cf/recommendation/user/{user}/recording`. It is experimental and returns 204 until LB has generated recommendations. The user's LB weekly exploration playlist comes from the playlist endpoints.
   - Etiquette: **at most 1 request per second**, and a descriptive User-Agent `DACOS/<version> ( <project URL> )`. The contact is the project's URL, never the user's.
   - Optional, licence permitting: Last.fm `artist.getSimilar` / `track.getSimilar`. Last.fm data is **non-commercial only** unless you sign a commercial agreement.
4. **Enrich:** release, year and art from MusicBrainz and the Cover Art Archive (1 request/s). Art is dithered for e-ink and cached.
5. **Filter**
   - Drop anything already owned: MBID match first, then normalised artist + title.
   - Drop anything hidden, marked "not for me", or suggested in the last 8 weeks.
6. **Rank on device**

```
score(c) = Σ_seeds w_seed · sim_source(seed, c)        // normalised per source
         + 0.3 · tag_cos(c, cluster_tags)              // fits one of your tastes
         + 0.2 · novelty(c)                            // new artist 1.0 · known artist, new track 0.5
         − 0.3 · popularity_z(c)                       // prefer mid/low popularity
         − 1.0 · near_dismissed(c)                     // similar to "not for me" items
```

   Then apply MMR for diversity:
   - at most 2 tracks per artist
   - at least 60% of artists new to the library
   - 30 tracks, shared across taste clusters in proportion to listening time

   **Optional audio re-rank (v1.1):** if a legally usable preview source is set up, download up to 60 previews over Wi-Fi. Compute the same embedding as for the library, score each against the cluster centroids, and drop the worst half. This adds "sounds like your mixes" on top of "fans also listen to". Check the preview provider's terms first.
7. **Present:** the Discover screen shows 30 cards across about 5 pages. Each card has art, title, artist, album and year, plus a reason like *"Because you play Portishead"*.
8. **Actions:**
   - **♥ Save:** adds the track to the wishlist.
   - **✕ Not for me:** negative feedback for next week.
   - **Get it:** a full-screen **QR code** to the MusicBrainz page or a store search (Bandcamp / Qobuz / HDtracks; choose the store in Settings), so you can buy the FLAC on your phone.
   - **▶ Preview:** only if previews are configured, and labelled lossy.
   - When a suggested track later appears in the library (MBID or fingerprint match), it is marked **acquired**, which is the strongest positive signal.

### 4.4 Wishlist

- **Anonymous mode:** the wishlist screen offers a QR code per item and **Export** (a text/CSV file on the USB volume).
- **Account mode:** the wishlist is also synced to a ListenBrainz playlist.

### 4.5 Failure handling

| Situation | Behaviour |
|---|---|
| Offline for weeks | Nothing happens. Daily Mixes keep working. Discovery runs on the first unmetered connection. |
| One source fails (e.g. Last.fm) | Use the others. Success if ≥ 20 suggestions. |
| Every source fails | Keep last week's list. Back off (15 min → 24 h). |
| Rate limited (HTTP 429) | Honour `X-RateLimit-Reset-In`; resume in the same session if under 10 minutes. |
| Captive portal / metered network | Don't run. |

### 4.6 Privacy

| Mode | Leaves the device | Never leaves |
|---|---|---|
| Anonymous (default) | Seed artist/recording MBIDs, tag names, Chromaprint fingerprints (for untagged seeds only), with a generic User-Agent | Play history, library contents, times, device identity |
| ListenBrainz account | All of the above, plus listens (track, time) submitted to the user's LB account | Library contents beyond what was played |
| Offline graph pack (v2) | Only the download request | Everything about your taste |

---

## 5. Evaluation

**On device** (a debug page in Settings; numbers never leave the device):

- Skip rate inside mixes. Target: < 25% after 2 weeks.
- Completion rate, and the share of listening time from mixes.
- Discover: save rate, and the rate at which suggestions become **acquired**.

**Offline** (on a developer machine, with the developer's own exported history):

- **Replay test:** train on events before day D, generate the mixes for D, and measure recall@50 against tracks actually played in D…D+7. Compare with a shuffle baseline and with a "top played" baseline.
- **Diversity:** average intra-list distance, plus artist and album repetition.
- **Novelty:** the share of rediscovery tracks that you then complete.
- **Single-user A/B:** run alternate algorithm versions on alternating days (config flag) and compare skip rates.

---

## 6. Compute and storage budget

| Item | Size / time |
|---|---|
| Features per track | ≈ 128 B embedding + ≈ 64 B DSP features |
| 50k-track library features | ≈ 10 MB |
| Feature extraction | ≈ 2 s/track, once, on the charger *(to measure in spike S4)* |
| Daily Mix generation (50k tracks, k = 6) | < 10 s |
| Discovery run | ≈ 100–300 API calls at ≤ 1/s ≈ 2–5 min, mostly waiting on the network |
| Discovery art cache | ≈ 30 images × 50 KB dithered ≈ 1.5 MB per week, pruned after 8 weeks |

---

## Sources

- [ListenBrainz API: core (LB Radio endpoints, rate limits)](https://listenbrainz.readthedocs.io/en/latest/users/api/core.html) · [recommendations (CF)](https://listenbrainz.readthedocs.io/en/latest/users/api/recommendation.html) · [misc (`/1/explore/lb-radio`)](https://listenbrainz.readthedocs.io/en/latest/users/api/misc.html) · [API index (auth, User-Agent)](https://listenbrainz.readthedocs.io/en/latest/users/api/index.html)
- [Spotify Web API changes, 27 Nov 2024](https://developer.spotify.com/blog/2024-11-27-changes-to-the-web-api)
- [Last.fm API Terms of Service](https://www.last.fm/api/tos)
- [Essentia licensing](https://essentia.upf.edu/licensing_information.html) · [Essentia models](https://essentia.upf.edu/models.html)
- [Chromaprint](https://github.com/acoustid/chromaprint) · [rusty-chromaprint](https://crates.io/crates/rusty-chromaprint)
