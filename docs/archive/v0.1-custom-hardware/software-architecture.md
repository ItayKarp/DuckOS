# DACOS: Software Architecture

Draft v0.1 · 2026-11-10 · Part of the [DACOS PRD](PRD.md)

**In one line:** a Linux LTS kernel (PREEMPT_RT) with a Rust-only userspace of four processes: `dacos-init`, `dacos-audiod`, `dacos-core` and `dacos-ui`. They talk over a typed Unix-socket bus. The UI is GPUI running on a custom e-ink platform backend.

---

## 1. Principles

1. **Audio is sacred.** The audio engine runs in its own process at real-time priority with pre-allocated, memory-locked buffers. It never waits on the UI, disk indexing or the network.
2. **Do nothing when nothing changes.** Everything is event-driven, with no polling loops. The e-ink panel is redrawn only when state changes.
3. **Bit-perfect by default.** Any processing of the signal (EQ, resampling) is opt-in and shown on screen.
4. **Rust everywhere we write code.** C stays only where it already exists and works (kernel, firmware, a few system daemons), and §14 lists each case.
5. **Small.** One binary per service, a read-only compressed root filesystem, no package manager, and no shell in release builds.
6. **Offline-first.** Every feature except discovery and OTA works without a network.

---

## 2. Why Linux + a Rust userspace

| Option | What it means | Pros | Cons | Verdict |
|---|---|---|---|---|
| **A. Linux kernel + Rust-only userspace** | Buildroot image; our PID 1, services and UI are Rust | Drivers already exist for USB audio, BT, Wi-Fi, MMC, ALSA SoC and e-ink controllers. GPUI needs `std`, threads and GPU APIs, all available. | The kernel is C. New drivers (DAC codec, EPD tweaks) can be written in Rust where Rust-for-Linux bindings allow. | **Chosen** |
| B. A Rust kernel (Redox, Hubris, Tock, Theseus) | Everything in Rust | Pure Rust | No A2DP/LE Audio, Wi-Fi, USB audio or e-ink drivers, and GPUI isn't ported. Years of driver work. | Rejected for v1; revisit later |
| C. Bare-metal MCU (Embassy) | `no_std` firmware only | Tiny, very low power | GPUI can't run (needs `std` + GPU). No hi-res BT stack. Hard to handle large libraries. | Used only for the **M33 co-processor** firmware |
| D. Android / AOSP | Standard DAP approach | Everything exists | Huge. The audio stack resamples by default. Not Rust and not small. | Rejected |

Option A still produces a Rust OS in the sense that matters: Linux supplies the drivers, but everything above the kernel is ours, in Rust.

---

## 3. Layered architecture

```mermaid
flowchart TB
    subgraph APPS["Apps (GPUI views, Rust)"]
        NP["Now Playing"]
        LIB["Library"]
        MIX["Mixes"]
        DISC["Discover"]
        SET["Settings"]
    end
    subgraph UIP["dacos-ui process"]
        SHELL["App shell + router + design system"]
        GEPD["gpui-epd platform<br/>render → dither → waveform → panel"]
    end
    subgraph SVC["Services (Rust)"]
        AUD["dacos-audiod<br/>decode · output · volume · routing"]
        CORE["dacos-core<br/>library · recommender · scheduler<br/>net · bt · updates · settings"]
    end
    INIT["dacos-init (PID 1)<br/>supervision · watchdog · ordered shutdown"]
    subgraph SYS["Existing system components (C)"]
        BLUEZ["BlueZ"]
        BALSA["BlueALSA"]
        IWD["iwd"]
        MTP["umtprd"]
    end
    subgraph KER["Linux LTS + PREEMPT_RT"]
        ALSA["ALSA SoC (SAI + DAC codec)"]
        DRM["EPDC/EBC DRM driver"]
        EVDEV["evdev (touch, buttons)"]
        GADGET["USB gadget (UAC2, MTP)"]
        RPMSG["RPMsg (M33, DSP)"]
    end
    M33["M33 firmware (Rust, no_std)<br/>buttons · power · wake"]

    APPS --> SHELL --> GEPD
    SHELL <-->|dacos-ipc| CORE
    SHELL <-->|dacos-ipc| AUD
    CORE <-->|dacos-ipc| AUD
    CORE <-->|D-Bus via zbus| BLUEZ
    CORE <-->|D-Bus via zbus| IWD
    AUD --> ALSA
    AUD --> BALSA
    GEPD --> DRM
    EVDEV --> SHELL
    M33 --> RPMSG --> EVDEV
    INIT -.supervises.-> AUD
    INIT -.supervises.-> CORE
    INIT -.supervises.-> UIP
```

---

## 4. Processes

| Process | Role | Scheduling | If it crashes |
|---|---|---|---|
| `dacos-init` (PID 1) | Mounts filesystems, starts and supervises services, feeds the hardware watchdog, shuts down in order (mute DAC → stop audio → sync → power off), marks a boot healthy for OTA rollback | Normal | Watchdog reboots |
| `dacos-audiod` | Decode, buffer, output routing, DAC volume and mute, clock selection, gapless, BT and USB outputs, AVRCP commands | `SCHED_FIFO`, `mlockall`, no allocation in the hot path | Restarts in under 1 s and resumes at the saved position |
| `dacos-core` | Library scanner and DB, art cache, recommender (features, mixes, discovery), job scheduler, Wi-Fi/BT control, OTA, settings store | Normal / `nice` for background jobs | Restarts; audio keeps playing |
| `dacos-ui` | GPUI shell and apps, e-ink output, touch and button input | Normal | Restarts; audio keeps playing; the panel keeps its last image |

**Why four processes.** Audio has to survive a UI crash (FR-PB-9), so it can't share a process with the UI. Going finer than this, one process per service, costs RAM and adds IPC without much benefit. Inside `dacos-core` each service is a task on a single async runtime, and CPU-heavy work (feature extraction) runs on a low-priority worker thread.

---

## 5. IPC

- **`dacos-ipc` crate:** Unix domain sockets (`SOCK_SEQPACKET`) carrying `serde` enums encoded with `postcard`. It supports request/response and publish/subscribe topics. All processes share the one schema crate, so a mismatched message fails at compile time.
- **D-Bus via `zbus`** is used only at the boundary with BlueZ and iwd.
- Audio samples never travel over IPC. `dacos-audiod` opens files itself.

```rust
// crates/dacos-ipc/src/lib.rs (sketch)
#[derive(Serialize, Deserialize)]
pub enum PlayerCommand {
    PlayQueue { tracks: Vec<TrackId>, start: usize },
    PlayMix { mix: MixSlot },
    Toggle, Next, Previous, Seek { ms: i64 },
    SetVolume { db: f32 }, SetOutput { output: Output },
}

#[derive(Serialize, Deserialize)]
pub enum Topic {
    PlayerState(PlayerState),          // track, position (coarse), format, output, codec
    LibraryChanged { generation: u64 },
    MixesUpdated { day: Date },
    DiscoveryUpdated { week: IsoWeek },
    Network(NetState), Battery(BatteryState), Bluetooth(BtState),
}
```

---

## 6. Workspace layout

The repository is a single crate today (`src/main.rs`). Phase M0 turns it into a Cargo workspace:

```
DACOS/
├── Cargo.toml              # [workspace]
├── crates/
│   ├── dacos-ipc/          # message schema + transport
│   ├── dacos-init/         # PID 1
│   ├── dacos-audiod/       # audio engine binary
│   ├── dacos-audio-dsp/    # EQ, dither, resampler wrappers (pure, unit-testable)
│   ├── dacos-core/         # service host binary
│   ├── dacos-library/      # scanner, tags, SQLite schema, art cache
│   ├── dacos-rec/          # features, embeddings, daily mixes, discovery
│   ├── dacos-net/          # iwd control, connectivity checks, HTTP client
│   ├── dacos-bt/           # BlueZ via bluer + QCC module control
│   ├── dacos-update/       # A/B OTA
│   ├── dacos-ui/           # GPUI app shell + apps
│   ├── dacos-ui-model/     # renderer-agnostic view models (fallback insurance)
│   ├── gpui-epd/           # GPUI platform backend for e-paper
│   ├── epd-pipeline/       # dithering, colour-filter mapping, damage tracking, waveform choice (pure)
│   └── dacos-sim/          # desktop simulator: runs dacos-ui with an e-ink emulator
├── firmware/m33/           # no_std Rust firmware for the Cortex-M33
├── os/                     # Buildroot external tree, kernel config, device trees, rootfs overlay
└── docs/
```

---

## 7. Crate choices

| Need | Crate | Notes |
|---|---|---|
| Decode FLAC / ALAC / WAV / AIFF (+ MP3, AAC, Vorbis) | `symphonia` | Pure Rust |
| ALSA output | `alsa` | Bindings to alsa-lib; opens `hw:` devices directly |
| Tags | `lofty` | |
| Database + search | `rusqlite` (bundled SQLite, FTS5) | Alternative: `redb` (pure Rust, but no full-text search) |
| FFT / DSP features | `rustfft`, `realfft` | |
| Loudness | `ebur128` | EBU R128 |
| Resampling (Bluetooth only) | `rubato` | |
| ML inference | `tract-onnx` | Pure-Rust ONNX runtime; alternative `candle` |
| Audio fingerprint | `rusty-chromaprint` | Pure-Rust Chromaprint port (in progress, so verify) |
| Async runtime | `tokio` (current-thread) | Or `smol` for a smaller binary |
| HTTP | `ureq` + `rustls` | Small; runs on a worker thread |
| D-Bus | `zbus` | Pure Rust |
| BlueZ | `bluer` | Official BlueZ Rust bindings |
| Input | `evdev` | |
| Config / IPC encoding | `serde`, `toml`, `postcard` | |
| OTA signatures | `ed25519-dalek`, `sha2` | |
| Time | `jiff` | Time zones + RFC 3339 |
| Logging | `tracing` with a RAM ring buffer | |
| NTP | `ntpd-rs` | Memory-safe NTP daemon |
| UI | `gpui` (pinned git revision) | See §9 |
| Images | `image` + our own dithering in `epd-pipeline` | |

---

## 8. Audio engine (`dacos-audiod`)

```mermaid
flowchart LR
    F["FLAC / ALAC / WAV file"] --> DEC["symphonia decode<br/>(burst, then CPU sleeps)"]
    DEC --> BUF["PCM ring buffer<br/>whole track or ≥ 30 s, locked RAM"]
    BUF --> R{"Output router"}
    R -->|bit-perfect| W["ALSA hw: I2S → ES9039Q2M"]
    R -->|bit-perfect| UO["ALSA hw: USB digital out"]
    R -->|PCM at source rate| QCC["USB audio → QCC5181<br/>(aptX Lossless / Adaptive / LDAC / LC3)"]
    R -->|PCM| BA["BlueALSA PCM<br/>(LDAC / aptX HD / AAC / SBC)"]
    VOL["Volume, mute, clock select"] -.ALSA controls / GPIO.-> W
```

**Bit-perfect rules**
- Open the `hw:` device directly: no `plug`, `dmix` or `softvol`.
- Match the source's sample rate exactly. Pass samples in an S32 container (16/24-bit samples padded with zeros, values unchanged).
- If a format can't be played natively (e.g. above the DAC's maximum rate), don't convert silently. Resample only after the user agrees, and show **DSP active**.

**Sample-rate changes:** soft-mute the DAC → drain → switch the XO (44.1k/48k family) → set `hw_params` again → unmute. No pops.

**Gapless**
- The next track is decoded ahead.
- With matching formats, samples are written continuously. FLAC has no encoder padding, so concatenation is enough.
- For MP3 and AAC, encoder delay and padding are trimmed using the LAME / iTunSMPB metadata.

**Volume**
- Volume uses the DAC's 32-bit attenuator in 0.5 dB steps, set through an ALSA control or I2C, so the samples stay untouched.
- Volume changes are ramped to avoid zipper noise. There is a maximum-volume cap and a remembered volume for each output.

**ReplayGain:** applied as an attenuation offset in the DAC. It only ever attenuates, so it can't clip.

**Optional EQ:** 64-bit float biquads with TPDF dither back to the output bit depth. Off by default.

**Efficiency**
- A large ALSA buffer (0.5–2 s) gives few wake-ups. Tracks are decoded in bursts, then the CPU idles at its lowest frequency.
- On the 8ULP, spike S5 tests handing steady-state playback to the Fusion DSP so the A35 cluster can sleep between buffer refills.

**Clock:** the XO is the timing master (see [Hardware §3.3](hardware.md#33-clocks)). No SoC PLL sits in the audio clock path.

**Bluetooth**
- **QCC module path:** PCM goes out over USB audio at the source rate, and the module negotiates the codec and handles any resampling. A control channel (UART/HID vendor commands) handles pairing, the device list and codec/bitrate status. Its driver is `dacos-bt::qcc`.
- **Host path:** BlueZ plus **BlueALSA**, which exposes Bluetooth as an ALSA PCM, so `dacos-audiod` uses one ALSA code path for everything. It is leaner than PipeWire. Switch to PipeWire only if LE Audio on the host stack becomes a requirement; PipeWire's LC3 support is still experimental and off by default.
- **Codec preference:** aptX Lossless > LDAC 990 > aptX Adaptive > LC3 > aptX HD > AAC > SBC. The *Stable* setting reverses the order to favour robust codecs.
- **AVRCP:** BlueZ's media-player interface (through `bluer`/`zbus`) turns headphone buttons into player commands.

**USB DAC mode:** the Linux USB gadget (configfs) `f_uac2` function appears as an ALSA capture device on DACOS. `dacos-audiod` routes it to the DAC bit-perfect, following the host's sample rate. Check asynchronous feedback-endpoint support in the chosen kernel version.

---

## 9. Display stack: GPUI on e-ink

**Background.** GPUI is Zed's GPU-accelerated Rust UI framework. Its platform layer currently covers macOS, Windows and Linux (Wayland/X11). In **February 2026 Zed replaced the Blade renderer on Linux with a wgpu renderer** (PR #46758). GPUI is pre-1.0, its crates.io releases are infrequent, and community forks exist (`gpui-ce`, Open GPUI). **Decision:** depend on a pinned Zed git revision and keep every e-ink-specific change inside our own `gpui-epd` crate.

### 9.1 The `gpui-epd` platform

```mermaid
flowchart LR
    EV["Input / state change"] --> G["GPUI layout + paint"]
    G --> OFF["wgpu render to off-screen texture<br/>(Vulkan / GLES / CPU fallback)"]
    OFF --> RB["Read back RGBA"]
    RB --> DMG["Damage diff<br/>32×32 tile hashes vs last frame"]
    DMG --> CLS["Classify regions<br/>text/UI vs image"]
    CLS --> COL["Colour processing for Kaleido 3<br/>gamma · saturation · colour-filter mapping"]
    COL --> DTH["Dither<br/>ordered for UI · error diffusion for art"]
    DTH --> WF["Choose waveform per region<br/>fast mono · greyscale · full colour"]
    WF --> CO["Coalesce for 30–80 ms"]
    CO --> SUB["Submit to EPDC/EBC<br/>(DRM ioctl + update marker)"]
    SUB --> GH{"N partial updates<br/>or screen change?"}
    GH -->|yes| FULL["Full refresh to clear ghosting"]
```

- **Window:** one full-screen surface. The panel is 1648×824 and is used in portrait (824×1648). The scale factor (about 2.0–2.5) is chosen so text sizes suit 300 ppi.
- **Renderer:** GPUI's wgpu renderer pointed at an off-screen texture. On the 8ULP that means the vendor Vulkan 1.1 or GLES driver; on the RK3566, Mesa Panfrost or PanVK. **Fallback:** Mesa lavapipe (CPU Vulkan). E-ink needs only a few frames per second, so CPU rendering is acceptable.
- **No frame loop:** frames are produced only after input or a state change. There is no vsync-driven animation, and our components never animate.
- **Colour:** Kaleido 3 colour comes from mapping RGB onto the panel's colour filter array. E Ink supplies reference image processing; we implement or license it inside `epd-pipeline`. Text stays pure greyscale at 300 ppi; colour is used for album art and accents at 150 ppi.
- **Waveforms:**
  - fast mono for touch feedback and selection highlights (inversion)
  - greyscale for text pages
  - full-colour quality for album art
  - a full refresh after N partial updates (user-tunable through the Fast/Clean setting) or on a screen change
- **Input:**
  - Touch arrives as evdev events and becomes GPUI pointer events. A small gesture recogniser in `gpui-epd` handles tap, long-press and horizontal swipe (page turn).
  - **Buttons become GPUI keystrokes** on virtual keys (`f13`–`f20`). GPUI's keymap and action system, with contexts, then delivers remappable buttons almost for free (FR-BTN-3).

### 9.2 E-ink UX rules ("Ink" design system)

- **Pages, not scrolling.** Lists show a fixed number of rows per page (e.g. 8).
- **No animation.** The progress bar redraws on interaction or about every 30 s with the fast waveform. Elapsed time appears when the screen is touched.
- Touch targets of at least 9 mm. Black text on white. Colour only for album art and small accents (Kaleido colour is muted).
- Show selection by **inversion**, because it's the fastest thing to redraw.
- Keep layouts fixed so updates touch small regions.
- **Sleep screen:** album art plus title in colour. It stays visible at zero power.

### 9.3 Desktop simulator (`dacos-sim`)

`dacos-sim` runs the same GPUI app on macOS (Metal) or Linux with a "virtual e-ink" pass. It quantises to the active panel profile (§9.5): 16 greys and 4096 colours at 150 ppi for Kaleido, or greys only for the greyscale panel. It simulates refresh latency, flashing and ghosting. Keyboard keys stand in for the device buttons. Run it with `--panel kaleido-6.13` or `--panel mono-4`, or switch panels live with a key, to compare both prototypes side by side. **Most UI work can happen on a Mac in RustRover before hardware exists.**

### 9.4 Fallback

All screens read from `dacos-ui-model`, plain Rust view models with no GPUI types. If gate G1 shows GPUI can't work on the target, **Slint**, which has an embedded software renderer, can render the same models. Only the view layer would be rewritten.

### 9.5 Panel profiles

Two display prototypes are being built: Kaleido 6.13" colour and ~4" greyscale ([PRD §8.1](PRD.md#81-display-evaluation-two-prototypes)). The OS and apps must not care which panel is attached, so everything panel-specific lives in one `PanelProfile` value, loaded at boot from the device tree / a config file and passed to `gpui-epd`, `epd-pipeline` and the app shell.

```rust
// crates/epd-pipeline/src/panel.rs (sketch)
pub struct PanelProfile {
    pub name: &'static str,             // "kaleido-6.13", "mono-4"
    pub size_px: (u32, u32),            // native resolution, before rotation
    pub rotation: Rotation,             // portrait on both prototypes
    pub ppi: u16,                       // greyscale resolution
    pub color: ColorMode,               // Cfa { ppi: 150, colors: 4096 } | Greyscale { levels: 16 }
    pub waveforms: WaveformSet,         // which fast / greyscale / colour / full modes exist
    pub partial_ghosting_limit: u16,    // partial updates before a full refresh (Clean/Fast scale it)
    pub touch: Option<TouchConfig>,     // evdev device, axis mapping
    pub front_light: Option<LightConfig>,
    pub transport: Transport,           // Drm { device } (EPDC/EBC) | Spi { bus, cs, busy_gpio } (SPI modules)
}
```

**What reads the profile**

| Component | What it uses |
|---|---|
| `epd-pipeline` | Colour on (CFA mapping + error diffusion for art) or off (greyscale dither only); waveform choice; ghosting limit |
| `gpui-epd` | Window size, scale factor (from `ppi`), touch mapping, and the `Transport` backend: DRM for EPDC/EBC panels, SPI for the prototype-B module |
| App shell (`dacos-ui`) | **Layout density** exposed as a GPUI global: rows per list page (e.g. 8 on 6.13", 5 on 4"), art size, font scale, whether Now Playing shows art + metadata side by side or stacked |
| `dacos-sim` | Emulates the chosen profile on the desktop |

**Rules for app code**
- Never hard-code pixel sizes. Ask the shell for `rows_per_page`, `art_size` and spacing tokens.
- Treat colour as an enhancement. Every screen must still read well in greyscale, so the greyscale variant never looks broken.
- Keep the `Transport` difference inside `gpui-epd`. The SPI path is slower, so the pipeline coalesces more aggressively when `Transport::Spi` is active.

Adding a third panel later means writing one new profile, not changing app code.

---

## 10. Input and button mapping

- The **M33 firmware** reads buttons, the encoder and the hold slider. It decides between short, long and double presses (configurable timings) and sends events over RPMsg. A small kernel driver exposes them as the evdev device `dacos-buttons`.
- **Mappings** live in `/data/config/buttons.toml`, which the Settings app edits:

```toml
# context: any | unlocked | locked | screen_off
[[binding]]
button = "action"
press = "short"
context = "any"
action = "library.like_current"

[[binding]]
button = "action"
press = "long"
context = "screen_off"
action = "mixes.play_next"

[[binding]]
button = "next"
press = "long"
action = "player.seek_forward_10s"

[hold]
allow = ["volume_up", "volume_down"]
```

- Actions form one Rust enum in `dacos-ipc`, shared by the UI and core. Invalid bindings are rejected when the config loads, and the device falls back to defaults.

---

## 11. Power management

| State | What's on | Entered when | Leaves on |
|---|---|---|---|
| Interactive | A35, GPU (briefly), panel updates | Touch / button | 30 s idle |
| Playing, screen static | Audio path (+ DSP); A35 mostly idle | Idle while playing | Touch / button / end of queue |
| Suspend-to-RAM | M33, RTC, DDR self-refresh | Paused for more than N minutes | Button, jack, USB, RTC alarm |
| Off | Nothing | Power menu / critical battery | Power key |

- The panel holds its image at 0 W, and the EPD PMIC is off between updates.
- The CPU frequency governor is `schedutil`. Audio decodes in bursts.
- **Wi-Fi is off unless needed.** The BT radio turns off after N minutes with nothing connected.
- **Heavy background jobs** (audio feature extraction) run only when charging, or idle with battery > 50%.
- **RTC alarms** wake the device for the daily mix refresh. Discovery is event-driven, as described in [Recommendations §4.1](recommendation-engine.md#41-when-it-runs).

---

## 12. Storage, boot and updates

| Partition | Filesystem | Size | Contents |
|---|---|---|---|
| boot A / B | FIT image | ~16 MB each | Signed kernel + device tree |
| rootfs A / B | EROFS (read-only, compressed) | ≤ 96 MB each | OS |
| data | ext4 (or f2fs) | Rest of eMMC | Config, SQLite DB, art cache, features, logs |
| microSD | exFAT | User | Music |

- **Boot chain:** ROM → TF-A → U-Boot (verified boot, FIT signatures) → kernel → `dacos-init`. The panel still shows the last image from shutdown, so the device looks instantly on. Target: playable UI in ≤ 6 s.
- **OTA (`dacos-update`):**
  1. Download a signed bundle over HTTPS.
  2. Verify its ed25519 signature and SHA-256.
  3. Write it to the inactive slot and switch.
  4. Use a boot counter: if `dacos-init` doesn't mark the new boot healthy, the device rolls back.
- **Build:**
  - The Buildroot external tree lives in `os/`.
  - Services are built for `aarch64-unknown-linux-musl`, fully static.
  - `dacos-ui` is built for `aarch64-unknown-linux-gnu`, because it loads GPU drivers dynamically.
  - Release profile: LTO, `panic = "abort"` for services, stripped binaries. `opt-level = 3` for audio and recommendation hot paths, `"s"` for everything else.

---

## 13. Security and privacy

- Verified boot, signed updates, and no listening ports by default. The Wi-Fi upload page is LAN-only, needs a PIN, and must be turned on explicitly.
- TLS through `rustls` with bundled root certificates.
- No telemetry. Listening history stays in the local DB. What discovery sends in each privacy mode is listed in [Recommendations §4.6](recommendation-engine.md#46-privacy).
- The ListenBrainz token (account mode) is stored on the data partition with tight file permissions. A factory reset wipes the data partition.

---

## 14. Non-Rust components

| Component | Why it stays | Path to replacing it |
|---|---|---|
| Linux kernel + drivers | Hardware support | Write new drivers (DAC codec, EPD tweaks) in Rust where Rust-for-Linux allows |
| TF-A, U-Boot | Boot | — |
| Wi-Fi / BT / DSP firmware blobs | Vendor-only | — |
| BlueZ | No mature Rust Bluetooth host stack | — |
| BlueALSA | A2DP codecs on the host path | Our own A2DP media endpoint in Rust (BlueZ D-Bus + libldac via FFI) |
| iwd | Wi-Fi supplicant with built-in DHCP | — |
| alsa-lib, SQLite, libldac | Mature and small | `redb` instead of SQLite if full-text search isn't needed |
| GPU userspace driver (Mesa / vendor) | Used by wgpu | CPU rendering |
| umtprd | MTP responder | A Rust MTP responder (P2) |

---

## 15. Testing

| What | How |
|---|---|
| Pure logic (`epd-pipeline`, `dacos-rec`, `dacos-audio-dsp`, `dacos-ipc`) | `cargo test` on the host; property tests for dithering and the mix rules |
| Bit-perfect output | Play test FLACs (random noise, 16/24/32-bit, every rate) → USB digital out or an ALSA loopback in CI → capture → compare hashes |
| E-ink pipeline | Golden-image tests of dithered frames and damage regions |
| UI | `dacos-sim` screenshot tests |
| Stability | 24 h soak: playback + indexing + UI. Zero xruns, flat memory use. |
| Power | Joulescope/Otii run for each release against the [budget](hardware.md#8-power) |
| Recommendations | Offline replay evaluation (see [Recommendations §5](recommendation-engine.md#5-evaluation)) |
