# DACOS: Product Requirements Document

| | |
|---|---|
| **Product** | DACOS: a Rust operating system and music player for the TempoTec Variations V1, with an Apple-style interface and Daily Mixes built from your own library |
| **Status** | Draft v0.2, for review |
| **Date** | 2026-12-18 (v0.1: 2026-11-10) |
| **Owner** | ItayKarp |
| **Design docs** | [Target hardware](hardware.md) · [Software architecture](software-architecture.md) · [Recommendation engine](recommendation-engine.md) |
| **Status** | [PRD-status.md](PRD-status.md): what is built, what is not, and what is planned, kept current with development |
| **Research** | [reports/DACOS on TempoTec V1.md](../reports/DACOS%20on%20TempoTec%20V1.md) |
| **Previous design** | [archive/v0.1-custom-hardware](archive/v0.1-custom-hardware/PRD.md) (custom i.MX 8ULP board, colour e-ink, GPUI) |

> **What changed in v0.2.** DACOS no longer designs its own hardware. It replaces the stock HiBy OS on an existing player, the **2025 TempoTec Variations V1**, and its interface follows Apple's conventions (modern iOS look and motion, iPod-classic simplicity) instead of an Android-style one. This is a **personal, non-commercial project by one developer** working on a Mac. Device facts come mostly from small hobby repositories and nothing has been measured on the owner's unit yet; see the caveats in each design doc.

---

## 1. Summary

DACOS turns an $89 pocket player into a calm, single-purpose music device. It plays local FLAC bit-perfect through the V1's two CS43131 DACs. Its interface feels like an iPod crossed with Apple Music: drill-down lists you move through by touch, with smooth iOS-style motion, and buttons that are always about the music. Each morning it builds **Daily Mixes** on the device from the music you already own, and each week it suggests about 30 albums you **don't** own.

The stock vendor Linux kernel and its drivers stay. Everything above them is Rust: one binary running as an audio process and a UI process, plus a companion tool on the Mac that analyses the music and fetches discovery candidates.

### Key decisions

| Area | Decision | Why | Details |
|---|---|---|---|
| Target device | **2025 TempoTec Variations V1** (Ingenic X1600E, 64 MB RAM, 240×320 touch LCD, 2× CS43131, Wi-Fi + Bluetooth) | The owner's device. Unsigned firmware, an active modding scene, and replacement players already running on it. | [Hardware](hardware.md) |
| OS base | **Stock vendor Linux 4.4.94 + its driver modules**, Rust-only userspace | Every driver already works. A new kernel is new risk on a device whose last-resort unbrick route is unverified. | [Software §2](software-architecture.md#2-os-base-stock-kernel-rust-on-top) |
| Safety | Write only the `kernel` and `rootfs` partitions, only via the stock update path; run from the microSD first | Keeps the bootloader and recovery OS intact, so the device can always be restored | [Software §3](software-architecture.md#3-flashing-recovery-and-the-rules-that-never-bend) |
| Toolchain | Nightly Rust, `-Zbuild-std`, `mipsel-unknown-linux-gnu` (hard-float) | MIPS is Tier 3. Soft-float targets decode audio roughly 9× slower on this chip. | [Software §4](software-architecture.md#4-toolchain) |
| Processes | One multi-call binary: `audiod` + `shell`, and a short daily `rec` job; about 30 MB | 64 MB of RAM. Audio must survive a UI crash. | [Software §6](software-architecture.md#6-processes-and-memory) |
| UI framework | **Slint software renderer** + a small RGB565 compositor we own. Fallback: LVGL 9 | GPUI needs a GPU. Slint was already v0.1's named fallback. | [Software §10](software-architecture.md#10-ui-stack-apple-feel-without-a-gpu) |
| UI style | Apple conventions, own assets: Inter typeface, open icon set, original accent colour | The feel comes from motion, typography and button discipline. Apple's fonts, symbols, sounds and names are off-limits. | [Software §10.7](software-architecture.md#107-legal-line-a-risk-summary-not-legal-advice) |
| Input | **Buttons first**, touch as an accelerator | The 2-inch touchscreen is too small to be the main control | [Software §11](software-architecture.md#11-input-and-button-mapping) |
| Bluetooth | BlueZ + BlueALSA with SBC, LDAC and aptX through C libraries; late feature | No Rust A2DP stack exists. One BCM43438 radio. | [Software §9](software-architecture.md#9-bluetooth-and-wi-fi) |
| Audio analysis | **On the Mac**, in the `dacos-sync` companion; about 14 MB of sidecar files per 50,000 tracks | No embedding model fits the player | [Recommendations §2.3](recommendation-engine.md#23-audio-analysis-happens-on-the-mac) |
| Daily Mixes | On the player: activation + valuation scores → album clusters → three pools (familiar / rediscover / unheard) → sequenced mix | Works offline; keeps history on the card; follows current research on relistening | [Recommendations §3–4](recommendation-engine.md#3-two-scores-replace-one) |
| Weekly discovery | Companion builds a pool of 300–600 candidates at sync; the player picks 30 a week. On-device Wi-Fi refresh later. | ListenBrainz now needs a token; the companion must exist anyway | [Recommendations §5](recommendation-engine.md#5-discovery) |

---

## 2. Problem and vision

Budget players sound good but run laggy, Android-flavoured firmware with weak music discovery. Streaming apps are great at discovery, but only inside their own catalogue; the FLAC collection you built never gets the same treatment. And a phone interrupts.

**DACOS is a calm, single-purpose player.** It has buttons you can use without looking and an interface that responds instantly and gets out of the way. Its sound path doesn't touch the bits. It is small enough to start in seconds, and smart enough to make your own library feel fresh every morning, including the albums you bought and never played.

The research inverted the project's centre of gravity. On this device the kernel, drivers, firmware format and recovery path already exist in other people's work. The largest body of original engineering is the recommender, and most of it can be built and tested on the Mac before a single byte is flashed.

---

## 3. Goals and non-goals

### Goals

| # | Goal | Measure |
|---|---|---|
| G1 | Never brick the device | Stage 0 done before any change; a deliberate stock restore has succeeded; only `kernel`/`rootfs` ever written |
| G2 | Bit-perfect wired playback | No conversion layer in the path at any rate the hardware accepts; **Bit-perfect** indicator is truthful |
| G3 | Feels like an Apple product, not an Android one | The music worked from the buttons on every screen, without looking; pressed-state feedback within one frame; full-screen transitions at ≥ 30 fps |
| G4 | Daily Mixes worth pressing play on | 3–6 mixes daily. Context-weighted skip rate inside mixes < 25% after 2 weeks. Slot names stable on > 80% of days. |
| G5 | Weekly discovery outside the library | About 30 album suggestions a week with reasons, for 16 weeks between syncs |
| G6 | Fits the device | About 30 MB of RAM for DACOS; daily mix job < 15 s and < 3 MB |
| G7 | Battery life no worse than stock | Within 10% of stock on the same unit and files (stock: 12.5 h on 3.5 mm) |
| G8 | Private | No telemetry. Listening history stays on the card. Only seed artist IDs and style tags leave your machines, sent with a token you created. A source the listener signs in to (FR-LIB-8) sees what is fetched from it, as it does on a phone. |

### Non-goals

- Streaming-service apps, video, web browsing, an app store, third-party apps. (Downloading song files from places the listener already gets them is in: FR-LIB-8.)
- MQA; DSD (until the hardware's native support is understood).
- A commercial product. Several components are licensed for non-commercial use only (§9).
- Designing hardware. The v0.1 board is archived.
- Replacing the bootloader or recovery OS, verified boot, or signed firmware. (Updates of DACOS itself over Wi-Fi are to be signed: FR-SYS-8.)
- aptX Lossless / Adaptive, LC3 / LE Audio, HiBy UAT.
- Copying Apple's assets or trade dress: no SF fonts, SF Symbols, Apple sounds, or on-screen click wheel.
- The 2019 TempoTec V1 and V1-A. They are different machines.

---

## 4. Users and core stories

There is one user: the owner. Three hats.

- **The collector**: thousands of FLAC tracks, carefully tagged, copied from the Mac.
- **The commuter**: IEMs in, device in pocket, buttons only.
- **The developer**: wants to measure whether an algorithm change made the mixes better.

| ID | As a… | I want to… | So that… |
|---|---|---|---|
| US-1 | collector | copy FLACs to the microSD from my Mac and have the companion analyse them while they copy | the library and its mixes just appear |
| US-2 | commuter | wake the device and press Play to hear today's first mix | I rarely need to look at the screen |
| US-3 | commuter | navigate every screen with Previous / Next / Play | it works with gloves, in a pocket, or one-handed |
| US-4 | listener | see 3–6 mixes each morning, each named for its style ("Hard Bop · Modal") | my own music feels curated |
| US-5 | listener | find tracks in a mix that I own but have never played | my collection gets explored, not just replayed |
| US-6 | listener | skip, like, or mark "not for this mix" | tomorrow's mixes learn from it |
| US-7 | listener | tap a track and see why it was picked | I trust the mixes |
| US-8 | explorer | get about 30 album suggestions a week with a reason and a QR code | I can find music to buy |
| US-9 | audiophile | plug into the 4.4 mm output and play 24/96 with a truthful bit-perfect indicator | nothing alters my files |
| US-10 | touch user | swipe back, scroll with momentum, and see blurred art behind Now Playing | it feels like a modern Apple interface |
| US-11 | developer | run the recommender against my imported Spotify and Last.fm history on the Mac | I can catch regressions before they reach the device |
| US-12 | developer | reboot into the stock firmware at any time | experiments are never risky |
| US-13 | listener | fetch songs from my own Telegram chats on the player itself | I need no computer to add music |

---

## 5. Functional requirements

Priority key: **P0** = needed for daily use, **P1** = soon after, **P2** = later.

### 5.1 Safety and installation

| ID | Requirement | Pri |
|---|---|---|
| FR-SAFE-1 | A partition-dump script that saves all seven partitions with hashes over ADB. | P0 |
| FR-SAFE-2 | A rescue `v1.upt` built from the unit's own dump, tested once through the stock recovery. | P0 |
| FR-SAFE-3 | DACOS runs from the microSD through a hook; if it exits within 15 s the stock player starts. | P0 |
| FR-SAFE-4 | DACOS never writes `uboot`, `kernel2`, the recovery rootfs or the `ota` flag. | P0 |
| FR-SAFE-5 | A `.upt` packer for DACOS's own root filesystem. | P1 |

### 5.2 Playback

| ID | Requirement | Pri |
|---|---|---|
| FR-PB-1 | Play FLAC **bit-perfect** on the wired outputs at every rate the hardware accepts: no resampling, mixing or software volume. | P0 |
| FR-PB-2 | Also play ALAC, WAV, AIFF, MP3, AAC and Vorbis. | P1 |
| FR-PB-3 | Gapless playback between tracks of the same format. Click-free transitions on rate change. | P0 |
| FR-PB-4 | Queue, shuffle, repeat. Songs put in by hand (Up Next) play before the rest of what was started. Resume the exact position after a reboot. | P0 |
| FR-PB-5 | Hardware volume through the DAC's own attenuator, with a max-volume limit and a remembered level per output. | P0 |
| FR-PB-6 | Output selection (3.5 mm / 4.4 mm) as a setting, since no jack-detect signal is known. | P0 |
| FR-PB-7 | Playback continues if the UI process crashes or restarts. Transport and volume keys keep working. | P0 |
| FR-PB-8 | Every play is appended to the event log, from the first day. | P0 |
| FR-PB-9 | UI shows **Bit-perfect** or **DSP active**. ReplayGain and parametric EQ are opt-in. | P2 |
| FR-PB-10 | USB digital out to an external DAC. USB-DAC mode. | P2 |

### 5.3 Library

| ID | Requirement | Pri |
|---|---|---|
| FR-LIB-1 | Index the microSD. Rescan incrementally. Track ids stay stable across rescans. | P0 |
| FR-LIB-2 | Browse by artist, album, genre and folder. Prefix search that ignores diacritics. | P0 |
| FR-LIB-3 | Read tags including MusicBrainz IDs and embedded or folder art; pre-scale art to RGB565. | P0 |
| FR-LIB-4 | Favourites (♥). Hide a track or artist: it never comes up by itself again, and stays in the library, greyed, to be chosen or shown again (the owner, 2026-12-20). | P0 |
| FR-LIB-5 | Correct display of non-Latin tags (Hebrew, Cyrillic, CJK as present in the owner's library). | P1 |
| FR-LIB-6 | USB mass-storage file transfer. | P0 |
| FR-LIB-7 | Playlists (M3U8 import). | P2 |
| FR-LIB-8 | Add Music: a page of sources from which songs are downloaded to the microSD over Wi-Fi. Checked, filed by artist and album, and in the library without a restart. ([Plan](add-music-plan.md)) | P1 |
| FR-LIB-9 | Telegram as the first source: sign in with a QR code or a phone number, and choose songs from any of the listener's own chats. | P1 |
| FR-LIB-10 | A cover for every added song, if there is one to be had. | P1 |
| FR-LIB-11 | New songs of a chosen chat downloaded by themselves; off at first. | P2 |
| FR-LIB-12 | Further sources: a browser on the same Wi-Fi, a music server, podcasts, online storage. | P2 |

### 5.4 Interface

| ID | Requirement | Pri |
|---|---|---|
| FR-UI-1 | Screens: Home (mixes), Library, Now Playing, Queue, Discover, Settings. | P0 |
| FR-UI-2 | Every screen is fully operable by touch. The buttons never move in a list or choose from one (the owner, 2026-12-23; before that every screen was to be operable from the buttons, with a focus bar). | P0 |
| FR-UI-3 | Pressed-state feedback on touch-down or key-down within one frame. | P0 |
| FR-UI-4 | Drill-down lists with remembered scroll positions; a Now Playing row reachable from everywhere. | P0 |
| FR-UI-5 | Finger-tracked scrolling with momentum and rubber-band overscroll. | P1 |
| FR-UI-6 | Push/pop transitions with swipe-back, from the left edge; elsewhere a swipe right on a song puts it into Up Next; mini-player rising into a Now Playing sheet. On Now Playing, a swipe left skips to the next track and a swipe right to the previous one, the old track's screen sliding off the way the finger went; the same on the mini-player, which then slides alone. A swipe always goes to the neighbour; where there is none it gives a little and the music goes on. | P1 |
| FR-UI-7 | Now Playing with large rounded art over a pre-blurred, darkened art background. | P1 |
| FR-UI-8 | The typography and spacing scale in [Software §10.4](software-architecture.md#104-design-scale-dacos-scale-pixels); dark by default; one accent colour at a time, which the owner can choose, as well as the size of the text. | P0 |
| FR-UI-9 | Compact row mode for button-only use; large-text mode. | P2 |
| FR-UI-10 | A macOS simulator running the same UI at 240×320. | P0 |
| FR-UI-11 | A panel pulled down from the top edge of any screen, holding quick controls: Bluetooth and Wi-Fi (a tap switches, holding opens their pages in Settings), play and pause, Settings, brightness and volume. Frosted glass over the screen under it, following the finger down and up. | P1 |
| FR-UI-12 | A start-up film: the DACOS logo (the owner's six-petal flower) drawn petal by petal for as long as DACOS takes to start, then completed, held for a moment, and Home showing through it. Never shorter than one drawing of every petal (about three seconds). | P1 |
| FR-UI-13 | Always-on song: when the screen goes off while a song plays, by itself or with Power, the cover, the title, the artist and the battery stay on it at a low light, over the cover's own colours running into each other. One picture a song and nothing else: no time, no progress, no play state. Power takes it smoothly into the screen it covered, with the light coming up to the brightness that is set. A finger going up or down on the right edge, marked by a faint line that does not move, changes how bright the song is; that is a level of its own, which is remembered, and starts at the lowest. Off unless switched on in Settings → Display. | P1 |

### 5.5 Buttons

| ID | Requirement | Pri |
|---|---|---|
| FR-BTN-1 | Default mapping as in [Software §11](software-architecture.md#11-input-and-button-mapping): volume keys always volume; Previous, Next and Play are the music's on every screen, and with the screen off; long-press Play goes back a page. | P0 |
| FR-BTN-2 | Short Power turns the screen off and locks touch; buttons stay live, or only the volume or only Power, as chosen in Settings. | P0 |
| FR-BTN-3 | Short, long, double and repeat presses detected in software. | P0 |
| FR-BTN-4 | Remappable: button × press type × context → action, stored as TOML. | P1 |

### 5.6 Daily Mixes (on the player)

| ID | Requirement | Pri |
|---|---|---|
| FR-MIX-1 | Generate 3–6 Daily Mixes of about 50 tracks, each a distinct taste cluster of albums. | P0 |
| FR-MIX-2 | Refresh once a day after 04:00 local time. Mixes are identical if regenerated the same day. | P0 |
| FR-MIX-3 | Each mix draws from three pools: Familiar (55%), Rediscover (20%), Unheard-but-owned (25%, never below 15%). An **Adventurousness** setting moves the split. | P0 |
| FR-MIX-4 | Caps: ≤ max(3, 15%) per artist, ≤ 2 per album, no track in two mixes on the same day, same artist ≥ 4 positions apart. | P0 |
| FR-MIX-5 | Works with tags and history only, before any audio analysis exists (v0). | P0 |
| FR-MIX-6 | Works with zero history: Library Mixes from the whole collection. | P0 |
| FR-MIX-7 | Feedback (skip, like, "not for this mix", hide) shapes the next refresh; "not for this mix" and hide act immediately. | P0 |
| FR-MIX-13 | The listener can say what kind of music a song or an artist is. It goes before what DACOS works out, holds for good, and changes the day's mixes at once. | P1 |
| FR-MIX-8 | With sidecars present: audio similarity, style-based mix names, and sequencing by tempo, energy arc and key. | P1 |
| FR-MIX-9 | Each mix keeps its slot and name day to day. | P1 |
| FR-MIX-10 | "Why this track?" explanation from the stored reason code. | P1 |
| FR-MIX-11 | Extra playlists: On Repeat, Rewind, Deep Cuts, Track Radio. | P2 |
| FR-MIX-12 | A mix of new music: songs added in the last 30 days and hardly played, whatever kind they are. | P1 |

### 5.7 Mac companion (`dacos-sync`)

| ID | Requirement | Pri |
|---|---|---|
| FR-SYNC-1 | `import`: turn Spotify extended history, scrobbles and Music.app counts into events; report the match rate. | P0 |
| FR-SYNC-2 | `replay` / `report`: run the same recommender crate over history and print the evaluation tables. | P0 |
| FR-SYNC-3 | `analyze`: embeddings, style labels and DSP features for new or changed files; write the sidecars. | P1 |
| FR-SYNC-4 | Set the player's clock and back up the event log at each sync. | P1 |
| FR-SYNC-5 | `discover`: build the candidate pool from ListenBrainz and MusicBrainz with a user token. | P1 |
| FR-SYNC-6 | Show the wishlist with clickable store links. | P2 |

### 5.8 Discovery

| ID | Requirement | Pri |
|---|---|---|
| FR-DISC-1 | The player picks about 30 unseen suggestions a week from the pool, with art and a reason. | P1 |
| FR-DISC-2 | Actions: **Save**, **Not for me**, **Get it** (full-screen QR code). All logged for the next sync. | P1 |
| FR-DISC-3 | A suggestion that later appears in the library is marked **acquired**. | P1 |
| FR-DISC-4 | Default privacy mode: token, no listens submitted. Account mode is opt-in. | P1 |
| FR-DISC-5 | On-device pool refresh over Wi-Fi when ≥ 7 days have passed, charging, on a known network with trusted time. | P2 |

### 5.9 Radios and system

| ID | Requirement | Pri |
|---|---|---|
| FR-SYS-1 | Boot back to the last state: queue, position, output, volume. | P0 |
| FR-SYS-2 | Battery percentage; screen timeout; power menu. A charge limit in Settings, off at first: 80%, or 80% but for the time before the listener usually listens. Left alone with no music, the player turns itself off after a time chosen in Settings, 30 minutes at first, or never. | P0 |
| FR-SYS-3 | Radios off by default; their daemons run only while the radio is on. | P0 |
| FR-BT-1 | Bluetooth A2DP source with SBC; then LDAC and aptX. Active codec shown; never labelled bit-perfect. | P1 |
| FR-BT-2 | AVRCP: headphone buttons control playback. | P1 |
| FR-NET-1 | Wi-Fi (2.4 GHz) with known networks; network time sync. | P1 |
| FR-SYS-4 | Suspend-to-RAM when paused, if reliable. | P1 |
| FR-SYS-5 | DACOS's own root filesystem with a Rust PID 1, shipped as a `.upt`. | P1 |
| FR-SYS-6 | Date, time and time zone, set by hand in Settings; every zone comes with DACOS. Hours to 24, or to 12 with AM and PM. | P1 |
| FR-SYS-7 | First-time setup after installing: Wi-Fi, only to set the clock, with a way to go on without it; then the language; then the time zone. Without Wi-Fi the time is set by hand. | P1 |
| FR-SYS-8 | With Wi-Fi connected, look for a newer DACOS, say so once, and install it from Settings with nothing plugged in. Signed; never unasked; a version that does not work is replaced by the one before. ([Plan](update-plan.md)) | P1 |

---

## 6. Non-functional requirements

All targets are to be confirmed by the spikes; none is measured yet.

### 6.1 Footprint and performance

| Item | Target |
|---|---|
| RAM used by all DACOS processes, radios off | ≤ 30 MB |
| Root filesystem image | ≤ 45 MiB (the partition size) |
| Play → sound | ≤ 300 ms |
| Key or touch → visible feedback | ≤ 1 frame (≤ 33 ms) |
| Full-screen redraw | ≤ 25 ms |
| Full-screen transitions | ≥ 30 fps, without objectionable tearing |
| UI process resident memory | ≤ 10 MB |
| Daily mix job, 50,000-track library | ≤ 15 s, ≤ 3 MB heap |
| Audio underruns in a 24 h soak (playback + scan + UI) | 0 |
| Cold boot → playable UI | No worse than stock |

### 6.2 Battery

| Scenario | Target |
|---|---|
| Wired FLAC 16/44.1, screen off | Within 10% of stock (stock: 12.5 h on 3.5 mm, 10 h on 4.4 mm) |
| Paused | Suspend-to-RAM if reliable |

### 6.3 Reliability and privacy

- The device can always be returned to stock firmware.
- The audio process is isolated at real-time priority with locked memory and is never restarted in normal operation.
- The event log is append-only, with a periodic backup off the card.
- No telemetry and no listening ports.

---

## 7. System overview

```mermaid
flowchart TB
    subgraph MAC["Mac"]
        SYNC["dacos-sync<br/>analyze · discover · import · replay"]
        SIM["dacos-sim<br/>UI simulator"]
    end
    SD[("microSD<br/>music + /.dacos/")]
    NET[("ListenBrainz · MusicBrainz<br/>Cover Art Archive")]
    SYNC <-->|USB mass storage| SD
    SYNC -->|user token| NET

    subgraph V1["TempoTec Variations V1"]
        subgraph RUST["dacos (one Rust binary)"]
            SH["shell<br/>Slint UI · library · settings"]
            AU["audiod<br/>bit-perfect engine · event log"]
            RC["rec<br/>daily mixes · weekly pick"]
        end
        K["Stock Linux 4.4.94 + vendor modules (C)"]
        HW["X1600E · 64 MB · ST7789 LCD + touch · 6 keys<br/>2× CS43131 · BCM43438 Wi-Fi/BT"]
    end
    SH <-->|IPC| AU
    SH -->|spawns daily| RC
    AU --> SD
    RC --> SD
    RUST --> K --> HW
    SH -.->|"later, on charger"| NET
```

---

## 8. Release plan

No calendar dates: this is one developer's spare time. Two tracks run in parallel: **Mac-side work that carries no hardware risk**, and **device bring-up that goes only as far as each spike proves safe**.

| Stage | Scope | Done when |
|---|---|---|
| **0. Safety net** | Confirm SoC, firmware version and module names on the unit. Root ADB. Dump and hash all seven partitions. Build a rescue package the unit's recovery accepts. Rehearse Power + Volume Up recovery. | A deliberate stock reflash through recovery has succeeded |
| **1. Mac foundations** *(parallel with 0 and 2)* | Cargo workspace. Event-log format frozen. `dacos-rec` v0 (activation, valuation, clustering on tags, three pools). History import and replay. Slint UI in the 240×320 simulator with a fake player. | Replay beats the baselines; core screens navigable |
| **2. Spikes on the stock system** | Toolchain, framebuffer, input, ALSA, decode and dot-product measurements over ADB. Nothing flashed. | The estimates in the design docs are replaced by measurements |
| **3. DACOS from the microSD** | The hook (the one `rootfs` write). `audiod`, `shell`, library scan, event logging and v0 mixes running from the card with fallback to stock. | Daily use for music, with stock one reboot away |
| **4. Audio intelligence** | Companion analyzer, sidecars, audio-based clustering, style names, kernel-density selection, sequencing. | int8 recall ≥ 0.85; mix skip rate < 25% over two weeks; slot names stable on > 80% of days |
| **5. Own system and radios** | Squashfs with Rust PID 1 and stock modules as a `.upt`. Bluetooth. Wi-Fi time sync. Companion discovery with the pool; then Wi-Fi pool refresh. Adding music over Wi-Fi, Telegram first. | The stock userland is no longer needed for daily use |
| **6. Optional** | Rebuilt 4.4.94 kernel with zram. USB-DAC mode. A mainline-kernel track based on the HiBy R1 patches. Bandits and live skip-aware reordering. | Only if wanted |

### 8.1 First spikes

| # | Spike | Where | Pass criteria |
|---|---|---|---|
| S1 | **Identity and backup.** Read the facts in [Hardware §7](hardware.md#7-unknowns-to-resolve-on-the-unit) from the unit; get ADB through the "About" tap test mode before resorting to a repacked firmware; dump everything; look for the boot-ROM USB device. | Device | Stage 0 exit |
| S2 | **Toolchain.** Cross-build hello-world for hard-float `mipsel` glibc on nightly and run it over ADB; a float-and-atomics test; compile-check `symphonia`, bundled `rusqlite`, `alsa`, `ring` + `rustls`, Slint. | Mac → device | All run or have a named substitute |
| S3 | **Hardware interfaces.** Draw to `/dev/fb0`; read touch and keys; stop `hiby_player` and play a sine wave through ALSA; list accepted rates and formats; learn what codec set-up the stock player was doing. | Device | Pixels, input events and clean audio without the stock player |
| S4 | **Budgets.** Decode CPU per format; int8 dot-product throughput; sequential card read speed; event-log scan time. | Device | Audio and recommender budgets confirmed or revised |
| S5 | **UI stack.** Slint with the custom platform: full redraw time, snapshot slide frame rate and tearing, a title with the scripts in the owner's library, resident memory. | Device | Redraw ≤ 16–25 ms; slide ≥ 30 fps; RSS ≤ 10 MB; text acceptable. Otherwise switch to LVGL. |
| S6 | **Embeddings.** Discogs-EffNet through `ort` on 200 tracks; golden test against Essentia; quantisation recall test. | Mac | Cosine > 0.99 vs Essentia; recall@20 ≥ 0.85 |
| S7 | **History.** Import the owner's exports; report the match rate; run the v0 replay. | Mac | Match rate ≥ 60%; replay beats baselines |
| S8 | **Radios** (later). BlueZ + BlueALSA against the 4.4 kernel with the stock patch file; an authenticated ListenBrainz call from the device with memory recorded while Wi-Fi is up. | Device | A2DP SBC plays; HTTPS works within the memory budget |
| S9 | **Telegram** (later). Sign in by QR code, list the songs of one chat, fetch one of 30 MB and a cover, beside a run with music. | Mac → device | It runs on the player, the music does not stutter, memory and speed recorded |

---

## 9. Risks

| Risk | Impact | Mitigation |
|---|---|---|
| Device facts come from single-owner hobby repositories | Any detail may differ on this unit or firmware revision | Stage 0 re-reads every fact from the device |
| USB boot-ROM unbrick route unverified on the V1; its tool has no macOS build | A damaged bootloader may be permanent | Never write `uboot`, `kernel2`, recovery rootfs or `ota`; run from the card; delay kernel changes |
| Firmware 1.3's recovery refuses the only stock file TempoTec publishes (1.2) | No rescue package | Build the rescue package from the unit's own dump first |
| Closed audio stack: codec set-up, port switching, the 8 MiB contiguous buffer, no jack detect | Playback may need reverse-engineering; restarts may fail | Open the device once at boot; study the native C player and Rockbox target; accept no auto-pause |
| Rust Tier 3 on an unmaintained LLVM backend | Silent miscompilation or crate breakage | Pinned nightly; tests run on the device; C fallbacks behind traits |
| 64 MB of RAM with radios on | Out-of-memory under Wi-Fi or Bluetooth | Two processes, bounded buffers, radios off by default, zram only with a rebuilt kernel |
| Slint unproven on MIPS; western-script text limit | The UI stack may fail its spike | LVGL 9 fallback, already proven on this panel; `fontdue` path for non-Latin text |
| Tearing-effect signal unknown | Horizontal slides may tear | Back buffer, clock-driven motion, vertical and fade transitions |
| Bluetooth in 64 MB | The stock system runs BlueZ + BlueALSA on the 4.4 kernel (seen on the unit 2026-12-19), but the memory left beside DACOS is small and the LDAC CPU cost is unknown | Drive the stock daemons over D-Bus from inside DACOS; SBC first; measure |
| Battery life and suspend under a custom userspace | Could fall short of stock | Idle frame loop, large audio periods, measure against stock early |
| Recommender budgets are arithmetic; single-user methods are unvalidated | Budgets or mix quality may miss | Spike S4; replay for regressions; interleaving for taste |
| ListenBrainz access rules keep tightening; similarity data is sparse for obscure artists | Discovery quality or availability may drop | Token, proper User-Agent, 30-day caching, Last.fm as a second source |
| Telegram's rules for apps, or an unaudited library for its protocol | The source is cut off, or the listener's account is at risk | Its rules kept, but for its ads, which are only a mark until touched ([add-music-plan.md](add-music-plan.md) §7), the sign-in in the player's own memory only, one song at a time, no messages sent; the queue and the other sources do not depend on it |
| Licences, if the project is ever published | GPLv3 (Slint, bliss-rs), CC BY-NC-SA (Essentia models), aptX patents, redistribution of vendor kernel modules | **Decided 2026-12-20: DACOS is GPLv3 or later**, which is what Slint on a device needs; bliss-rs and the Essentia models are not used; the release still needs the notices of the other libraries ([update-plan.md §11](update-plan.md#11-before-duckos-becomes-public)) |

---

## 10. Open questions

1. **Q1, button mapping.** Answered by the owner on 2026-12-23: Previous and Next do not move in lists, they are "purely for songs". Lists are for the finger.
2. **Q2, sharing.** Will DACOS ever be published? **Yes** (the owner, 2026-12-20); what that asks for is in [update-plan.md §11](update-plan.md#11-before-duckos-becomes-public). It is public, under GPLv3 or later (the owner, 2026-12-20).
3. **Q3, scripts.** Which non-Latin scripts appear in the library's tags (Hebrew, Cyrillic, CJK)? This decides how much the text path costs and may decide Slint vs LVGL.
4. **Q4, history sources.** Which exports exist to bootstrap from: Spotify extended history, Last.fm, ListenBrainz, Music.app?
5. **Q5, ListenBrainz.** Token-only, or opt into submitting listens for collaborative-filtering recommendations (listens become public)?
6. **Q6, kernel.** Stay on the stock kernel indefinitely, or pursue a mainline port once the userspace is stable?
7. **Q7, clock.** Does the V1 keep time across power-off? If not, the "listening days" fallback matters more.

---

## 11. Glossary

| Term | Meaning |
|---|---|
| DAP / DAC | Digital audio player / digital-to-analog converter |
| HiBy OS | The stock Linux-based firmware on the V1 |
| X1600E | Ingenic's MIPS system-on-chip in the V1, with 64 MB of RAM in the package |
| `.upt` | The V1's firmware update file: kernel + root filesystem, MD5-checked, unsigned |
| Bit-perfect | The DAC receives exactly the samples stored in the file |
| RGB565 | The LCD's 16-bit pixel format |
| Slint / LVGL | The chosen UI toolkit (Rust, software renderer) / the fallback (C) |
| Compositor | The small DACOS-owned layer that slides and blends pre-rendered screens |
| Companion | `dacos-sync`, the Rust tool on the Mac that analyses music and fetches discovery candidates |
| Sidecar | A compact file of per-track data written by the companion and read by the player |
| Embedding | A numeric vector describing how a track sounds. Similar tracks have nearby vectors. |
| Activation | How much you want a track now: a power-law sum over past plays |
| Valuation | How likely you are to finish a track when it plays |
| Pool | One of the three sources a mix draws from: Familiar, Rediscover, Unheard |
| MBID | MusicBrainz identifier (artist, recording, release group) |
| A2DP / AVRCP | Bluetooth audio streaming profile / remote-control profile |
| Interleaving | Testing two algorithm variants inside one mix and comparing them within the same sessions |

---

## 12. References

- Research report with all citations: [reports/DACOS on TempoTec V1.md](../reports/DACOS%20on%20TempoTec%20V1.md); raw notes in `research_notes/DACOS on TempoTec V1/`
- Device: [multitool hardware notes](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md) · [Sonix player](https://github.com/mr-f0xx/sonix-player-tempotec-v1) · [multiboot hook](https://github.com/SunKun1145/tempotec-v1-multiboot) · [hiby-r1-linux](https://github.com/mgcrea/hiby-r1-linux) · [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- Toolchain and UI: [Rust platform support](https://doc.rust-lang.org/nightly/rustc/platform-support.html) · [Slint renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/) · [Apple fonts licence](https://developer.apple.com/fonts/) · [Inter](https://github.com/rsms/inter)
- Recommender: [Reiter-Haas et al.](https://arxiv.org/abs/2108.02138) · [Tran et al.](https://arxiv.org/abs/2507.17356) · [Steck](https://dl.acm.org/doi/10.1145/3240323.3240372) · [Essentia models](https://essentia.upf.edu/models.html) · [MetaBrainz on the token requirement](https://blog.metabrainz.org/2025/12/11/we-cant-have-nice-things-because-of-ai-scrapers/)

Further sources are listed in each design doc.
