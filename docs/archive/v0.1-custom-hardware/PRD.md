# DACOS: Product Requirements Document

| | |
|---|---|
| **Product** | DACOS: a Rust operating system and app suite for a portable hi-fi DAC/player with a colour, touch e-ink screen |
| **Status** | Draft v0.1, for review |
| **Date** | 2026-11-10 |
| **Owner** | ItayKarp |
| **Design docs** | [Hardware](hardware.md) · [Software architecture](software-architecture.md) · [Recommendation engine](recommendation-engine.md) |

---

## 1. Summary

DACOS is a pocket digital audio player (DAP) that plays local hi-res FLAC bit-perfect. It has a colour E Ink touchscreen and physical buttons you can remap. It builds Spotify-style **Daily Mixes** on the device from the music you already own. Once a week, when it has been at least 7 days since the last run and the device is online, it also suggests music you **don't** own.

Linux provides the hardware drivers. Everything we write (init, audio engine, library, recommender, network services and UI) is Rust, and the UI and apps use **GPUI** with a custom e-ink backend.

### Key decisions

| Area | Decision | Why | Details |
|---|---|---|---|
| OS base | Linux LTS kernel (PREEMPT_RT) plus a Rust-only userspace | A from-scratch Rust kernel would need its own USB, Bluetooth, Wi-Fi, storage and e-ink drivers. That is years of work before the first song plays. Linux supplies those drivers, and everything above it is ours, in Rust. | [Software §2](software-architecture.md#2-why-linux--a-rust-userspace) |
| UI framework | GPUI with a custom "EPD" platform backend | Requirement. GPUI's Linux renderer moved to wgpu in Feb 2026, which makes off-screen rendering for e-ink practical. | [Software §9](software-architecture.md#9-display-stack-gpui-on-e-ink) |
| Display | **Open, decided by two prototypes in M0.** Variant A: E Ink **Kaleido 3** colour, 6.13", 1648×824, on-cell touch, front light (phone-sized). Variant B: a **~4" greyscale** E Ink panel (pocket-sized). | Kaleido 3 is the smallest fast colour E Ink panel shipping today (Boox Palma 2 Pro). Smaller colour e-paper refreshes too slowly for a UI. A small device therefore means greyscale. | [§8.1](#81-display-evaluation-two-prototypes) · [Hardware §4](hardware.md#4-display-touch-and-light) |
| Application processor | **NXP i.MX 8ULP** as the production target (decided at gate G1). **Rockchip RK3566** for prototyping and as the fallback. | The 8ULP has an on-chip e-ink controller, low-power audio DSPs and an always-on Cortex-M33. The RK3566 has a proven e-ink pipeline (PineNote). | [Hardware §2](hardware.md#2-application-processor) |
| DAC and amp | ESS **ES9039Q2M**, OPA1622 headphone amps, a dedicated low-jitter clock for each sample-rate family | Current ESS 2-channel flagship for portable use. Its differential outputs suit a balanced design. | [Hardware §3](hardware.md#3-audio-chain) |
| Wired outputs | 4.4 mm balanced, 3.5 mm single-ended / line out, USB-C DAC mode, USB-C digital out | Covers IEMs, full-size headphones, home systems and phone or PC use. | [Hardware §3.5](hardware.md#35-outputs) |
| Bluetooth | Qualcomm **QCC5181-class** transmitter module (aptX Lossless, aptX Adaptive, LDAC, LC3/LE Audio, BT 6.0), plus a Wi-Fi/BT combo chip on the host | No Linux host stack can encode aptX Lossless or Adaptive. A dedicated module can. LDAC through the open host stack is the baseline. | [Hardware §6.2](hardware.md#62-bluetooth-audio-highest-quality) |
| Daily Mixes | Fully on-device: audio features + listening history → taste clusters → 3–6 mixes refreshed daily | Works offline and keeps listening history private. | [Recommendations §3](recommendation-engine.md#3-daily-mixes) |
| Weekly discovery | Event-driven job: runs when ≥ 7 days have passed **and** the device is online. Taste seeds → open music graph (ListenBrainz/MusicBrainz) → on-device ranking → "Discover Weekly". | No account needed, and only anonymous seed IDs leave the device. | [Recommendations §4](recommendation-engine.md#4-weekly-discovery-online) |

---

## 2. Problem and vision

Phones play music well enough, but they resample, interrupt and distract. Dedicated hi-res players fix the sound but run heavy, laggy Android builds with glaring LCDs and weak music discovery. Streaming apps are great at discovery, but they only recommend from their own catalogue, and the songs you've collected in FLAC never get the same treatment.

**DACOS is a calm, single-purpose player.** It has an ink screen you can read in sunlight that uses no power while the picture stays still. It has buttons you can use without looking. Its sound path doesn't touch the bits. The software is small enough to start in seconds and run for days, and it is smart enough to make your own library feel fresh every morning.

---

## 3. Goals and non-goals

### Goals

| # | Goal | Measure |
|---|---|---|
| G1 | Reference-grade wired sound | Bit-perfect up to 32-bit/384 kHz. Meets the analog targets in §6.1. |
| G2 | Best Bluetooth audio available | aptX Lossless (CD-quality lossless) and LDAC 990 kbps work with compatible headphones. The active codec is always shown. |
| G3 | Daily Mixes from the owned library | 3–6 mixes refreshed daily. Skip rate inside mixes stays below 25% after 2 weeks of use. |
| G4 | Weekly discovery outside the library | About 30 new suggestions within one online session after each 7-day window. |
| G5 | Efficient | ≥ 24 h of wired FLAC playback with the screen static. Cold boot to a playable UI in ≤ 6 s. |
| G6 | Small | ≤ 165 × 85 × 16 mm and ≤ 250 g. OS image ≤ 96 MB compressed. |
| G7 | Calm and private | No telemetry. Listening history stays on the device unless the user opts in. |

### Non-goals (v1)

- Streaming-service apps (Spotify, Tidal, Qobuz streaming), video, web browsing, or a general app store.
- MQA decoding.
- Cellular connectivity or a voice assistant.
- Animation-heavy UI. The e-ink design deliberately avoids it.
- Third-party apps. The app framework is internal in v1.

---

## 4. Users and core stories

**Personas**

- **The collector**: 5k–50k FLAC tracks, many in 24-bit, carefully tagged. Wants a library that scales and sounds right.
- **The commuter**: IEMs, often Bluetooth. Wants to press play in a pocket and get something good without looking.
- **The digital minimalist**: wants music without a phone's notifications, and a screen that doesn't glow.

**User stories**

| ID | As a… | I want to… | So that… |
|---|---|---|---|
| US-1 | collector | copy FLACs to a microSD card and see them indexed with album art | my library just appears |
| US-2 | commuter | press the side "play" button with the screen off and hear today's Daily Mix 1 | I never need to look at the device |
| US-3 | listener | see 3–6 mixes each morning, each with a clear flavour ("Radiohead, Portishead and more") | my own music feels curated |
| US-4 | listener | skip or "not for this mix" a track | tomorrow's mixes learn from it |
| US-5 | explorer | get ~30 suggestions of music I don't own each week, with a reason ("because you play Massive Attack") | I can find new music to buy |
| US-6 | explorer | scan a QR code for a suggestion | I can buy the FLAC on my phone |
| US-7 | BT user | pair my headphones and see "aptX Lossless 16/44.1" or "LDAC 990 kbps" | I know I'm getting the best link |
| US-8 | audiophile | plug in 4.4 mm balanced headphones and play 24/192 bit-perfect | nothing alters my files |
| US-9 | desk user | connect DACOS to a laptop over USB-C and use it as a DAC | it doubles as my desktop DAC |
| US-10 | power user | remap the "Action" button (long press = like the current track) | the device fits my habits |

---

## 5. Functional requirements

Priority key: **P0** = must ship in v1, **P1** = should ship in v1, **P2** = later.

### 5.1 Playback

| ID | Requirement | Pri |
|---|---|---|
| FR-PB-1 | Play FLAC (16/24/32-bit, 44.1–384 kHz) **bit-perfect** to the DAC on the wired outputs: no resampling, mixing or software volume. | P0 |
| FR-PB-2 | Also play ALAC, WAV and AIFF. Decode MP3, AAC and Vorbis for legacy files. | P1 |
| FR-PB-3 | Gapless playback between tracks with the same format. Click-free transitions when the sample rate changes. | P0 |
| FR-PB-4 | Queue, album-aware shuffle and repeat. Resume the exact position after a reboot. | P0 |
| FR-PB-5 | Hardware volume in 0.5 dB steps using the DAC's own attenuator, with a max-volume limit and a remembered volume for each output. | P0 |
| FR-PB-6 | ReplayGain (track/album), applied through the DAC attenuator so the data stream stays bit-perfect. Off by default. | P1 |
| FR-PB-7 | Optional parametric EQ (64-bit float, dithered). Off by default. The UI shows **Bit-perfect** or **DSP active**. | P2 |
| FR-PB-8 | DSD (DSF/DFF) through DoP or native mode. | P2 |
| FR-PB-9 | Playback continues if the UI process crashes or restarts. | P0 |

### 5.2 Library

| ID | Requirement | Pri |
|---|---|---|
| FR-LIB-1 | Index internal storage and microSD (exFAT). Rescan incrementally when a card is inserted or files change. | P0 |
| FR-LIB-2 | Browse by artist, album artist, album, genre, year and folder. Search with prefix matching that ignores diacritics. | P0 |
| FR-LIB-3 | Read tags including MusicBrainz IDs and embedded or folder art. Pre-render art for e-ink. | P0 |
| FR-LIB-4 | Favourites (♥). "Hide" a track or artist so it never appears in mixes. | P0 |
| FR-LIB-5 | User playlists (create and edit, M3U8 import). | P1 |
| FR-LIB-6 | USB file transfer (MTP) from a computer. | P1 |
| FR-LIB-7 | Wi-Fi file transfer (upload page on the local network, off by default). | P2 |

### 5.3 Display and touch

| ID | Requirement | Pri |
|---|---|---|
| FR-UI-1 | Colour e-ink touch UI built with GPUI. | P0 |
| FR-UI-2 | Screens: Now Playing, Library, Mixes, Discover, Queue, Settings. | P0 |
| FR-UI-3 | Paginated navigation: swipe or tap turns the page. No scroll animations. | P0 |
| FR-UI-4 | Sleep screen: album art and title of the current or last track stay on the panel at zero power. | P0 |
| FR-UI-5 | Front light with brightness and warmth control, plus auto-off. | P1 |
| FR-UI-6 | Refresh preference: **Fast** (more ghosting) or **Clean** (more full refreshes). | P1 |
| FR-UI-7 | Large-text and high-contrast modes. | P1 |

### 5.4 Physical buttons

| ID | Requirement | Pri |
|---|---|---|
| FR-BTN-1 | Controls: power key plus hold (lock) slider, volume wheel, play/pause, previous, next, and one assignable **Action** button. | P0 |
| FR-BTN-2 | All buttons work with the screen off and while the main CPU sleeps. They are handled by the always-on co-processor. | P0 |
| FR-BTN-3 | Remappable: each button × {short, long, double} press × context {unlocked, locked, screen off} maps to an action. Mappings are stored as TOML and editable in Settings. | P0 |
| FR-BTN-4 | The hold switch disables every button except the ones the user whitelists (default: volume). | P0 |
| FR-BTN-5 | Action library, e.g. like the current track, "not for this mix", play Daily Mix N, next mix, toggle BT, cycle output, toggle front light, seek ±10 s. | P1 |

### 5.5 Wired audio

| ID | Requirement | Pri |
|---|---|---|
| FR-WO-1 | 4.4 mm balanced headphone output. | P0 |
| FR-WO-2 | 3.5 mm single-ended headphone output, with a line-out mode (fixed level). | P0 |
| FR-WO-3 | Two gain settings (low for IEMs, high for full-size headphones). | P0 |
| FR-WO-4 | Pop-free power on/off, plug/unplug and sample-rate changes. | P0 |
| FR-WO-5 | Auto-pause when headphones are unplugged. | P0 |
| FR-WO-6 | **USB DAC mode**: DACOS appears as a USB Audio Class 2.0 DAC to a phone or PC, bit-perfect. | P1 |
| FR-WO-7 | **USB digital out**: send bit-perfect PCM to an external USB DAC. | P1 |

### 5.6 Bluetooth

| ID | Requirement | Pri |
|---|---|---|
| FR-BT-1 | Source codecs: **aptX Lossless, aptX Adaptive, LDAC**, aptX HD, AAC, SBC. | P0 |
| FR-BT-2 | LE Audio **LC3**. | P1 |
| FR-BT-3 | Automatic codec choice (best the headphones support), with a user preference: Quality / Balanced / Stable connection. | P0 |
| FR-BT-4 | Now Playing shows the active codec, bit depth, sample rate and bitrate. | P0 |
| FR-BT-5 | AVRCP: headphone buttons control playback, with absolute volume. | P0 |
| FR-BT-6 | The Bluetooth audio radio sits on a replaceable module footprint, so a later hardware revision can adopt Bluetooth HDT-era lossless audio. | P1 |
| FR-BT-7 | Auracast broadcast (share to several headphones). | P2 |
| FR-BT-8 | Receiver mode (phone → DACOS over LDAC/AAC → wired out). | P2 |

### 5.7 Wi-Fi and network

| ID | Requirement | Pri |
|---|---|---|
| FR-NET-1 | Wi-Fi 6 at 2.4 and 5 GHz, WPA2/WPA3-Personal, with a list of known networks. | P0 |
| FR-NET-2 | Wi-Fi stays off by default. It switches on only for a user action or a due background job (see FR-DISC-1), ideally while charging. | P0 |
| FR-NET-3 | Time sync (NTP) whenever online. | P0 |
| FR-NET-4 | Signed A/B over-the-air updates with automatic rollback. | P0 |
| FR-NET-5 | Captive-portal and metered-network detection. Background jobs never run on either. | P1 |

### 5.8 Daily Mixes (on-device)

| ID | Requirement | Pri |
|---|---|---|
| FR-MIX-1 | Generate 3–6 **Daily Mixes** of about 50 tracks each from the library and listening history. Each mix represents a distinct taste cluster. | P0 |
| FR-MIX-2 | Refresh once a day, at the first idle moment after 04:00 local time. Mixes stay stable through the day, even across a reboot. | P0 |
| FR-MIX-3 | Each mix is about 70% familiar favourites and 30% rediscovery (similar tracks played rarely or long ago). An **Adventurousness** setting adjusts the ratio. | P0 |
| FR-MIX-4 | Diversity rules: no artist back-to-back, at most 3 tracks per artist and 2 per album, and no track in two mixes on the same day. | P0 |
| FR-MIX-5 | Smooth ordering based on tempo, key and energy. | P1 |
| FR-MIX-6 | Each mix is named after its top artists and gets a colour cover. Each mix keeps its identity day to day ("Mix 2 is still the jazz one"). | P1 |
| FR-MIX-7 | Feedback (skip, like, "not for this mix", hide) shapes the next refresh. "Not for this mix" takes effect immediately. | P0 |
| FR-MIX-8 | Works fully offline and with zero history (cold start). | P0 |
| FR-MIX-9 | Extra generated playlists: On Repeat, Rewind (forgotten favourites), Deep Cuts, Decades. | P2 |
| FR-MIX-10 | "Why this track?" explanation. | P2 |

### 5.9 Weekly discovery (online)

| ID | Requirement | Pri |
|---|---|---|
| FR-DISC-1 | Run the discovery job when **at least 7 days have passed since the last successful run AND the device is online**. This is event-driven, not a fixed weekly schedule. | P0 |
| FR-DISC-2 | Guard conditions: battery ≥ 30% or charging, a trusted (NTP-synced) clock, and an unmetered, non-captive network. Retry with backoff on failure. | P0 |
| FR-DISC-3 | Produce **Discover Weekly**: about 30 tracks that are not in the library, each with artist, title, album, art and a reason. | P0 |
| FR-DISC-4 | Actions on each suggestion: **Save** to wishlist, **Not for me**, **Get it** (full-screen QR code to a store page). | P0 |
| FR-DISC-5 | Privacy modes: **Anonymous** (default; only seed IDs leave the device) and **ListenBrainz account** (opt-in scrobbling and personalised recommendations). | P1 |
| FR-DISC-6 | A manual "Refresh now" button. | P1 |
| FR-DISC-7 | Discovery feedback, plus noticing when a suggested track later appears in the library, shapes next week's run. | P1 |
| FR-DISC-8 | 30-second previews, only if a legally usable preview source is configured. They are labelled lossy. | P2 |

### 5.10 System

| ID | Requirement | Pri |
|---|---|---|
| FR-SYS-1 | Boot back to the last state: queue, position, output, volume. | P0 |
| FR-SYS-2 | Settings for outputs, gain, BT codec preference, Wi-Fi, buttons, display, mixes, discovery and privacy, storage, and About. | P0 |
| FR-SYS-3 | USB-C PD charging, battery percentage and time-remaining estimate, and an optional 80% charge limit. | P1 |
| FR-SYS-4 | Factory reset that wipes user data. | P1 |
| FR-SYS-5 | Diagnostics export with no personal data. | P2 |

---

## 6. Non-functional requirements

### 6.1 Audio quality (targets, to be verified with an audio analyser at EVT)

| Metric | 4.4 mm balanced | 3.5 mm single-ended |
|---|---|---|
| Digital path | Bit-perfect, ≤ 32-bit/384 kHz | Bit-perfect, ≤ 32-bit/384 kHz |
| Dynamic range (A-weighted) | ≥ 125 dB | ≥ 120 dB |
| THD+N, 1 kHz, 32 Ω | ≤ 0.0005% | ≤ 0.0008% |
| Output power, 32 Ω, high gain | ≥ 300 mW | ≥ 120 mW |
| Output impedance | < 1 Ω | < 1 Ω |
| Output noise, low gain (IEM-safe) | ≤ 2 µV | ≤ 2 µV |
| Crosstalk, 1 kHz | ≤ −110 dB | ≤ −80 dB |
| Frequency response, 20 Hz–20 kHz | ±0.1 dB | ±0.1 dB |
| Glitches | 0 xruns in a 24 h soak test while indexing, recommending and using the UI | same |

### 6.2 Power and battery (targets)

| Scenario | Target |
|---|---|
| Wired FLAC 16/44.1, screen static, radios off | ≥ 24 h |
| Wired FLAC 24/96 | ≥ 18 h |
| Bluetooth (LDAC or aptX Lossless) | ≥ 18 h |
| Standby (suspend-to-RAM) | ≥ 30 days |
| Static e-ink image | 0 mW |
| Charge to 80% | ≤ 90 min |

The power budget is in [Hardware §8](hardware.md#8-power).

### 6.3 Physical

| Item | Target |
|---|---|
| Envelope | ≤ 165 × 85 × 16 mm |
| Weight | ≤ 250 g |
| Display | Variant A: 6.13" Kaleido 3 colour · Variant B: ~4" greyscale (chosen in §8.1) |
| Envelope, variant B | ~110 × 70 × 14 mm, ~160 g |
| Ports | 4.4 mm, 3.5 mm, USB-C, microSD |

### 6.4 Software footprint and performance

| Item | Target |
|---|---|
| OS image (kernel + root filesystem), compressed | ≤ 96 MB |
| RAM in use during idle playback | ≤ 400 MB (1–2 GB fitted) |
| Cold boot → playable UI | ≤ 6 s |
| Button press → audio starts (from suspend) | ≤ 1 s |
| Play → sound (device awake) | ≤ 300 ms |
| Touch → visible feedback (fast waveform) | ≤ 150 ms |
| Page change | ≤ 400 ms |
| Album art in colour | ≤ 1 s |
| Tag scan of 10k tracks from microSD | ≤ 2 min |
| Daily Mix generation for a 50k-track library | ≤ 10 s |
| Audio feature extraction | Background only, while charging or idle |

### 6.5 Reliability, security, privacy

- The audio process is isolated (real-time priority, pre-allocated, memory-locked). Indexing, UI and network can never starve it.
- The root filesystem is read-only. The data partition is journalled. A power cut never corrupts the OS.
- Verified boot and signed updates.
- No telemetry. Listening history never leaves the device unless the user opts into ListenBrainz.
- No listening network ports by default.

---

## 7. System overview

```mermaid
flowchart TB
    subgraph Device["DACOS device"]
        direction TB
        subgraph SW["Software (Rust unless noted)"]
            UI["dacos-ui<br/>GPUI apps + e-ink backend"]
            CORE["dacos-core<br/>library · mixes · discovery · net · BT · updates"]
            AUD["dacos-audiod<br/>bit-perfect audio engine"]
            INIT["dacos-init (PID 1)"]
            K["Linux LTS + PREEMPT_RT (C)"]
        end
        subgraph HW["Hardware"]
            SOC["i.MX 8ULP<br/>A35 + M33 + DSP + EPDC"]
            DAC["ES9039Q2M + OPA1622"]
            EPD["Kaleido 3 colour e-ink<br/>+ touch + front light"]
            BT["QCC5181 BT module"]
            WIFI["Wi-Fi 6 + BT combo"]
            BTN["Buttons + volume wheel"]
        end
    end
    UI <-->|IPC| CORE
    UI <-->|IPC| AUD
    CORE <-->|IPC| AUD
    AUD -->|I2S| DAC
    AUD -->|USB audio| BT
    UI -->|EPD updates| EPD
    BTN -->|M33 → evdev| UI
    CORE -->|weekly, when online| NET[("ListenBrainz · MusicBrainz<br/>Cover Art Archive")]
```

---

## 8. Release plan

There are no calendar dates yet, because team size and budget are open questions. Each phase ends at a gate.

| Phase | Scope | Exit criteria (gate) |
|---|---|---|
| **M0: Spikes** | S1: GPUI renders off-screen and pushes frames to an e-ink panel on a dev kit. S2: Rust plays FLAC bit-perfect over I2S to an ES9039Q2M board. S3: aptX Lossless through a USB QCC5181 dongle, and LDAC through BlueZ. S4: audio embedding speed on the target CPU. S5: playback power on the i.MX 8ULP EVK. **S6: two display prototypes**, colour Kaleido 6.13" versus ~4" greyscale (see §8.1). | **G1**: display variant chosen (§8.1); production SoC chosen; GPUI-on-e-ink is viable or the fallback is triggered; the power budget is plausible. |
| **M1: Dev-kit alpha** | All P0 software on the dev kit, plus the desktop e-ink simulator. | **G2**: P0 features work; 24 h soak passes; Daily Mixes beat a shuffle baseline in offline evaluation. |
| **M2: EVT** | First custom board: audio, display, power, radios. | **G3**: audio targets in §6.1 met on the bench; battery life ≥ 80% of target. |
| **M3: DVT** | Enclosure, antennas, thermal, pre-certification scans, BT SIG qualification. | **G4**: all P0/P1 features done; certification pre-scans pass. |
| **M4: PVT / launch** | Pilot production, OTA infrastructure, docs. | **G5**: yield and quality targets met; launch. |

### 8.1 Display evaluation (two prototypes)

Size and screen are the one trade-off specs can't settle: a fast colour e-ink screen makes the device phone-sized, and a pocket-sized device means greyscale. Spike S6 builds both and decides by use.

| | Prototype A: colour | Prototype B: greyscale |
|---|---|---|
| Panel | E Ink Kaleido 3, 6.13", 1648×824, 4096 colours | ~4" E Ink greyscale with fast partial refresh |
| Device size (est.) | ~160 × 82 × 14 mm, ~230 g (large-phone footprint) | ~110 × 70 × 14 mm, ~160 g (iPod-classic-like) |
| Album art | Colour (150 ppi) | Greyscale, dithered |

**Two steps, cheapest first**

1. **Feel (days):** carry 3D-printed shells of both sizes in your usual pockets. Hold a shipping device with the Kaleido 3 panel (Boox Palma 2 Pro) to judge its colour and speed.
2. **Function (weeks):** run the same DACOS build on both panels. The software treats the screen as a swappable panel profile ([Software §9.5](software-architecture.md#95-panel-profiles)), so the only differences are layout density and colour.

**Decision tests (the same on both)**

| Test | Pass if |
|---|---|
| Find a track and start it | ≤ 10 s, without frustration |
| Tap or page-turn response | Feels immediate (feedback ≤ 150 ms, page ≤ 400 ms) |
| Album art | Good enough that you'd keep it on screen |
| Pocket fit | Comfortable in the pockets you actually use, for a week |
| Ghosting after an hour of use | Not distracting at the chosen refresh setting |
| Readability outdoors and with the front light at night | Comfortable |

**Outcome:** pick one variant for EVT, or keep both as two product variants that share the board design apart from the panel connector, front light and enclosure. The audio chain is identical in both.

---

## 9. Risks

| Risk | Impact | Likelihood | Mitigation |
|---|---|---|---|
| GPUI is a desktop framework (pre-1.0, API churn, no e-ink or embedded target) | High | Medium | Pin a git revision. Isolate all e-ink code in the `gpui-epd` platform crate. Keep view models renderer-agnostic (`dacos-ui-model`) so Slint can take over if gate G1 fails. |
| The GPU driver on the chosen SoC doesn't work well with wgpu | Medium | Medium | E-ink needs only a few frames per second, so a CPU rendering path (Mesa lavapipe or a software rasteriser) is acceptable. Try the GLES backend. |
| Small-quantity supply of Kaleido 3 panels and their waveform files | High | Medium | Talk to E Ink distributors in M0. Design around the 6.13" panel already in mass production. |
| The e-ink controller driver isn't in mainline Linux (RK3566 EBC) or its Kaleido support is unproven (8ULP EPDC) | Medium | Medium | Gate G1 tests the real panel. Carry the driver out-of-tree if needed. |
| aptX Lossless requires a Qualcomm licence and a QCC5181 module that supports the source role | High | Medium | LDAC through the open host stack is the guaranteed baseline. Keep the module on a daughterboard footprint. |
| E-ink high-voltage rails, Wi-Fi or BT couple noise into the analog path | High | Medium | Separate supplies and a shielded analog island. Keep the EPD PMIC off between updates. Scan noise in each EVT build. |
| Licensing of the embedding model (e.g. Essentia models are non-commercial) | Medium | High (if commercial) | v1 uses DSP features plus metadata. Embeddings are pluggable. Train our own model or license one for a commercial launch. |
| Third-party data terms (Last.fm is non-commercial; AcoustID has commercial plans) | Medium | High (if commercial) | Default to ListenBrainz/MusicBrainz open data. Sign agreements before a commercial launch. |
| Battery-life targets missed | Medium | Medium | Measure power in M0. Burst decoding, DSP offload and opportunistic Wi-Fi. |

---

## 10. Open questions

1. **Q1, size versus colour.** Kaleido 3 colour panels start at about 6", which makes this a phone-sized device. Being answered by the two display prototypes in §8.1. Also still open: whether E Ink would make a custom smaller Kaleido size at a viable minimum order.
2. **Q2, commercial or personal/open source?** This decides the licensing for aptX, Last.fm, AcoustID and the embedding model.
3. **Q3, storage.** Internal storage of 32 GB (OS + cache) or 128 GB+ (music too)? One or two microSD slots?
4. **Q4, volume control.** A detented wheel or +/− buttons?
5. **Q5, companion phone app.** Should the wishlist, file transfer and settings sync to a phone, or is a QR code enough?
6. **Q6, target retail price and BOM budget.**
7. **Q7, streaming.** Ever (e.g. Qobuz)? If so, keep a hook for it in the architecture.

---

## 11. Glossary

| Term | Meaning |
|---|---|
| DAP / DAC | Digital audio player / digital-to-analog converter |
| E Ink, e-paper | Electrophoretic display ("magnetic ink"): charged pigment particles moved by an electric field. The image stays with no power. |
| Kaleido 3 | E Ink's colour filter array (CFA) over a greyscale Carta panel. Up to 4096 colours. |
| EPDC / EBC | The SoC's e-paper display controller (NXP) / e-book controller (Rockchip) |
| Waveform | Voltage sequence that drives the ink. Fast waveforms leave ghosting; full ones flash. |
| Bit-perfect | The DAC receives exactly the samples stored in the file |
| A2DP / LE Audio | Classic Bluetooth audio profile / Bluetooth Low Energy audio (LC3 codec, Auracast) |
| aptX Lossless / LDAC | Qualcomm's CD-quality lossless BT codec / Sony's up-to-990 kbps hi-res BT codec |
| HDT | Bluetooth High Data Throughput (up to 7.5 Mbps on LE), the expected basis for future standard lossless BT |
| UAC2 | USB Audio Class 2.0 |
| MBID | MusicBrainz identifier (artist, recording, release) |
| Embedding | A numeric vector describing how a track sounds. Similar tracks have nearby vectors. |
| MMR | Maximal Marginal Relevance: picks items that are relevant but not redundant |

---

## 12. References

- GPUI Linux renderer moved to wgpu: [zed commit af8ea0d (PR #46758), Feb 2026](https://git.secluded.site/zed/commit/af8ea0d6c26192c45f44f473c0d4a7d6f72ed018)
- [E Ink Kaleido 3](https://www.eink.com/brand/detail/Kaleido3) · [Boox Palma 2 Pro review (6.13" Kaleido 3)](https://www.techradar.com/tablets/ereaders/onyx-boox-palma-2-pro-review)
- [NXP i.MX 8ULP](https://www.nxp.com/products/i.MX8ULP) · [PineNote development (RK3566 EBC)](https://pine64.org/documentation/PineNote/Development/)
- [FiiO BT11 (QCC5181, aptX Lossless/Adaptive, LDAC)](https://www.fiio.com/bt11) · [FiiO Air Link (QCC5181, BT 6.0, LC3)](https://fiio.com/airlink)
- [Bluetooth 6.2 (CNX Software)](https://www.cnx-software.com/2025/11/05/bluetooth-6-2-gets-more-responsive-improves-security-usb-communication-and-testing-capabilities) · [Bluetooth SIG adopts HDT (audioXpress)](https://audioxpress.com/news/bluetooth-sig-adopts-high-data-throughput-setting-the-stage-for-standardized-lossless-wireless-audio)
- [Spotify Web API changes, 27 Nov 2024](https://developer.spotify.com/blog/2024-11-27-changes-to-the-web-api)
- [ListenBrainz API: core](https://listenbrainz.readthedocs.io/en/latest/users/api/core.html) · [recommendations](https://listenbrainz.readthedocs.io/en/latest/users/api/recommendation.html)
- [Last.fm API terms](https://www.last.fm/api/tos) · [Essentia licensing](https://essentia.upf.edu/licensing_information.html)

Further sources are listed in each design doc.
