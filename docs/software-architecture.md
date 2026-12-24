# DACOS: Software Architecture

Draft v0.2 · 2026-12-18 · Part of the [DACOS PRD](PRD.md)

> **What changed in v0.2.** The target is now the TempoTec Variations V1 ([hardware](hardware.md)): 1 GHz MIPS, 64 MB RAM, no GPU, a 240×320 LCD. GPUI, the e-ink pipeline, the four-process layout, `tokio`, whole-track RAM buffering and the custom A/B boot chain are gone. The v0.1 architecture is kept in [archive/v0.1-custom-hardware](archive/v0.1-custom-hardware/software-architecture.md).

> **Numbers on this page are estimates** unless a source is named. None was measured for DACOS on this device. The first spikes in [PRD §8.1](PRD.md#81-first-spikes) replace them with measurements.

**In one line:** the stock vendor Linux 4.4.94 kernel and its driver modules stay; above them runs one Rust multi-call binary, `dacos`, as two long-lived processes (audio, and UI + core) plus a short daily recommender job, in about 30 MB. The UI is Slint's software renderer on the framebuffer with a small compositor DACOS owns. A Rust companion on the Mac, `dacos-sync`, does the heavy analysis.

---

## 1. Principles

1. **Audio is sacred.** The audio engine is its own process at real-time priority with pre-allocated, locked buffers. It never waits on the UI, the library scan or the network, and it handles transport and volume keys itself.
2. **Never write what you cannot restore.** Only the `kernel` and `rootfs` partitions are ever written, only through the stock update path, and the root filesystem long before the kernel (§3).
3. **Do nothing when nothing changes.** Event-driven everywhere. The frame loop stops completely when nothing moves; decoding happens in bursts.
4. **Bit-perfect by default.** Any processing of the signal is opt-in and shown on screen.
5. **Rust everywhere we write code.** C stays where it already exists and works (kernel, vendor modules, Bluetooth and Wi-Fi daemons, codec libraries); §15 lists each case.
6. **Small.** Memory is the governing constraint: one binary, two processes, bounded buffers, radios off by default.
7. **Offline-first.** Everything except discovery refresh and time sync works with no network.
8. **The Mac does the heavy lifting.** Anything that needs neural inference, the whole-library neighbour graph or many network calls runs in the companion, not on the player.

---

## 2. OS base: stock kernel, Rust on top

| Option | What it means | Pros | Cons | Verdict |
|---|---|---|---|---|
| **A. Stock vendor kernel 4.4.94 + its `.ko` drivers + Rust userspace** | Replace only what runs above the kernel | Display, touch, keys, ALSA, PMIC, fuel gauge and radios already work through standard interfaces (`/dev/fb0`, evdev, ALSA card 0, sysfs). Every existing V1 custom firmware works this way. | 2017-era kernel; closed modules whose behaviour is learned by observation; glibc 2.22 ABI wherever a stock library is reused; no zram; no UAC2 feedback endpoint | **Chosen** |
| B. Mainline kernel (HiBy R1 7.3 port, or the one-tester 7.4 tree) | New kernel + device tree for the V1 | Modern kernel, zram, proper UAC2 gadget, suspend numbers measured on the R1 | The V1 needs new work for the 8080-bus panel and the dual-DAC path; evidence is one tester; a bad kernel boot-loops until recovered by key combination | Optional, late (stage 6) |
| C. Rockbox (native X1600 port exists for the R1) | Single-address-space C firmware | Mature player, good driver reference | No process model, no Bluetooth or Wi-Fi; none of DACOS maps onto it | Reference only |
| D. A Rust kernel or bare-metal firmware | Everything in Rust | Pure Rust | Every driver from scratch on an undocumented board | Rejected |

Option A still gives a Rust OS in the sense that matters for this project: Linux and the vendor modules supply the drivers, and everything above them is ours.

**Development order:** first run from the microSD under the stock init (a hook replaces `hiby_player.sh`; if DACOS exits within 15 s, the stock player starts). Much later, ship DACOS's own squashfs root filesystem with a Rust PID 1 as an ordinary `v1.upt`.

---

## 3. Flashing, recovery and the rules that never bend

**How the stock update works.** The stock player finds `v1.upt` on the card, writes `ota:kernel2` into the `ota` partition and reboots. A separate recovery OS (in `kernel2` + the recovery rootfs) verifies the file's MD5 chain, writes only `kernel` and `rootfs`, then sets the flag back. The update file never contains the bootloader, the recovery OS or `userdata`, and the slot pointer is written last, so an interrupted flash leaves recovery intact.

**`v1.upt` format (2025 device):** an ISO 9660 image holding `xImage` and `rootfs.squashfs` (lzo), split into MD5-chained 512 KiB chunks. **No signature, MD5 only.** From firmware 1.3 the recovery also requires an `ota_compatibility.in` file reading `tempotec_v1_x1600_auto`.

**Rules**

1. DACOS writes **only `kernel` (mtd1) and `rootfs` (mtd2)**, and only by placing a `.upt` on the card. It never writes `uboot`, `kernel2`, the recovery rootfs or the `ota` flag by hand.
2. **Before the first write:** enable root ADB, dump all seven partitions with hashes, and keep the dumps off the device.
3. **Keep a rescue package the unit's own recovery accepts.** TempoTec's page only offers firmware 1.2; a unit whose recovery is 1.3 refuses it. Build the rescue `.upt` from the unit's own dump.
4. **Rehearse recovery first.** Do one deliberate stock reflash with Power + Volume Up before changing anything.
5. **Root filesystem long before kernel.** No bootloader fallback counter was found; a kernel that panics boot-loops until recovered by key combination.
6. **Do not count on the USB boot ROM.** It is unverified on the V1 and its tool has no macOS build ([Hardware §6](hardware.md#6-recovery-options-weakest-last)).

For a long time the only flash write the project needs is installing the run-from-microSD hook into `rootfs`.

**Access during development:** root ADB over USB (the "About" tap test mode, or renaming `T90adb` to `S90adb` in a repacked rootfs).

---

## 4. Toolchain

| Item | Choice | Why |
|---|---|---|
| Target | **`mipsel-unknown-linux-gnu`** (MIPS32r2, hard-float, glibc) | Rust's built-in `mipsel-unknown-linux-musl` is soft-float. On the same SoC the HiBy R1 project measured MP3 decoding at **16.5× real time hard-float vs 1.9× soft-float**. |
| Compiler | Pinned nightly (`nightly-2026-12-17`: rustc 1.102, LLVM 23.1.8) + `-Zbuild-std=std,panic_abort` | All MIPS targets are Tier 3: no prebuilt `std`, no upstream testing |
| C library | Stock glibc 2.22 while running under the stock rootfs; DACOS's own newer glibc once it ships its own rootfs | Rust documents its floor for this target as kernel 4.4 / glibc 2.23, so the stock system sits at the edge |
| Linker / sysroot | For Rust binaries: **`zig cc`** on the Mac, targeting `mipsel-linux-gnueabihf` with glibc 2.22 (`os/toolchain/zig-cc-mipsel`). For the kernel and rootfs later: a `mipsel-linux-gnu` GCC toolchain in a Linux container | zig brings its own C library stubs for any glibc version, so no sysroot or container is needed to link. Kernel and rootfs builds still need a case-sensitive filesystem |
| Profile | `panic = "abort"`, LTO, `codegen-units = 1`, **`opt-level = 3`** (since 2026-12-19). The first plan was `"s"` with single hot crates raised to `3`, but most of what runs is hot. Measured on the player against `"s"`: the daily job 26% faster, a list step 13% faster, the executable 8.5 MB against 7.6. | Speed, at a cost in size the 45 MiB system image can afford |

**The first build (2026-12-18, spike S2), and its first run on the player the same day.** `os/build-mips.sh` builds everything meant for the player; `os/build-mips.sh check` only compile-checks it.

| Question | Answer |
|---|---|
| Does `std` build for the target? | Yes, from source with `-Zbuild-std`. |
| Do the DACOS crates compile? | All seven on-device crates do, test code included: event log, recommender, library scanner (with `lofty`), daily job, view models, the Slint interface, the `dacos` binary. No 64-bit-atomics problem appeared in this dependency set. |
| Does LLVM generate MIPS code for them? | Yes, optimised, with LTO. |
| Does it link? | Yes: `dacos` is a 7.5 MB stripped executable (ELF 32-bit little-endian, MIPS32r2, O32, position-independent, hard-float FP32, legacy NaN). |
| Which C library does it need? | `libc`, `libm`, `libpthread`, `libdl`, with symbol versions up to **glibc 2.18**. The stock system has 2.22, so the documented floor of 2.23 for this Rust target does not bite this binary. |
| Does it run? | **Yes, on the owner's player (2026-12-18).** `dacos selftest`, pushed to the RAM disk over ADB with the stock system running: exit 0, and the mixes, the home frame and the mix frame have the same checksums as on the Mac. The home frame was also pulled back and is identical pixel for pixel. So the recommender's arithmetic and the renderer behave the same on the MIPS processor with glibc 2.22 as on the Mac. |
| How fast, how big? | Daily job on the invented library (1,411 tracks, 3,011 plays): 348 ms, against 13.7 ms on the Mac, about 25 times slower. Start-up plus first frame: 52 to 74 ms. A slide frame: 2.8 ms on average (the first, which draws both screens, 40 ms). A list step with its redraw: 15.5 ms. Peak memory for recommender and interface in one process: 7.4 MB. All off-screen: pushing frames to the panel is not in these numbers. |
| Does it draw on the panel? | **Yes (2026-12-18).** The framebuffer is 240×320 in 16-bit 5-6-5 with two pages, exactly what the interface renders, so a frame is copied as it is and shown with a page flip. `dacos fbdemo` ran the scripted interface on it: 6.5 ms to render a changed frame on average, 0.9 ms to copy it, and **16.8 ms for the flip, every time**, so 24.2 ms a frame; 16% of frames went over 33 ms (the first frame of a slide, which draws both screens, and list steps). Since 2026-12-19 a thread of its own does the flips and the next frame is drawn meanwhile, so a frame made within 16.8 ms follows the last one without a gap: 60 a second. |
| What made it faster? | (2026-12-19) Building for speed instead of size; not copying the finished frame on each draw; and holding 16 list rows instead of 48 with one row rewritten per scroll step. On the player a list step with redraw went 15.5 → 10.2 ms and the daily job 348 → 258 ms; on the panel the tour went from 24.2 to 21.4 ms a frame and from 16% to 7% of frames late. A profile on the Mac put a list step at roughly 37% text (mostly blending glyphs), 19% finding what changed, 13% rounded and shaded rectangles. What is still late is the first frame of a slide: 27 ms to draw a whole new screen. |

Three things had to be worked out:

- **Slint wants fontconfig on Linux.** Its run-time text rendering looks up system fonts through that C library, and the cross-build has no copy of it for MIPS. `dacos-ui` now turns on the font crate's `fontconfig-dlopen` feature for Linux targets, so the library is looked for when the program starts. Seen on the player (2026-12-19): the library is absent, the system font list is empty, and the only fonts are the ones DACOS carries, Inter and Noto Sans Hebrew.
- **The fallback of pre-rendered glyphs does not build as the interface stands.** Slint without its `std` feature (bitmap glyphs made at build time, no system fonts at all) has no vector `Path` element, and the six icons are drawn as paths. Taking that route would mean shipping the icons as images.
- **rustc asks the linker for `libgcc_s`,** which zig does not have. The wrapper redirects that to zig's `libunwind`.

`dacos selftest` exists to be the first thing run on the player. It needs no hardware: it runs the daily job on the invented listener, renders the interface off-screen, times a slide and a list step, reports peak memory, and prints three checksums to compare with the same command on the Mac.

**Known friction**

- **No 64-bit atomics** on 32-bit MIPS. Crates using `AtomicU64` need `portable-atomic`.
- **LLVM's MIPS backend had no maintainer** as of a 2024 review. Pin the toolchain and keep an on-device test suite; a miscompilation can arrive in any nightly.
- **No SIMD.** All DSP and dot products are scalar.
- **Run on the player:** Slint 1.19 with its software renderer (off-screen). **Compiles and links, not yet exercised there:** `lofty` (the self-test reads no files).
- **Runs on the player (2026-12-19):** `symphonia` 0.5, decoding FLAC bit-exactly at 46 times playing speed and MP3 at 14 times. The system's `libasound` is used by loading it at run time (`dlopen`), so nothing has to be linked against it and no `alsa` crate is needed.
- **Unconfirmed on this target:** bundled `rusqlite`, `rustls`. `ring` 0.17.7 is reported to compile for `mipsel`. Each is compile-checked with `os/build-mips.sh check` when it is first added.

---

## 5. Layered architecture

```mermaid
flowchart TB
    subgraph MAC["Mac companion: dacos-sync (Rust)"]
        AN["analyze<br/>embeddings + DSP features"]
        DI["discover<br/>ListenBrainz / MusicBrainz"]
        IM["import · replay · report"]
    end
    SDC[("microSD<br/>music · /.dacos/ sidecars · event log")]
    MAC <-->|USB mass storage| SDC

    subgraph DEV["Player: one binary (dacos)"]
        subgraph SHELL["dacos shell (process)"]
            UI["Slint screens + view models"]
            COMP["Platform glue + RGB565 compositor"]
            CORE["Library · settings · scheduler · net/bt control"]
        end
        AUD["dacos audiod (process)<br/>decode · output · volume · transport keys"]
        REC["dacos rec (short-lived job)<br/>daily mixes · weekly discover pick"]
        INIT["dacos init (PID 1, stage 5 onward)"]
    end

    subgraph SYS["Existing components (C)"]
        BLUEZ["BlueZ + BlueALSA<br/>(only when BT is on)"]
        WPA["wpa_supplicant<br/>(only when Wi-Fi is on)"]
        BB["BusyBox init + stock module scripts<br/>(until stage 5)"]
    end

    subgraph KER["Stock Linux 4.4.94 + vendor modules"]
        FB["/dev/fb0 (ST7789)"]
        EV["evdev (touch, keys)"]
        ALSA["ALSA card 0 (2× CS43131)"]
        NET["cywdhd Wi-Fi · BT UART"]
    end

    UI --> COMP --> FB
    EV --> COMP
    EV --> AUD
    SHELL <-->|dacos-ipc| AUD
    SHELL -->|spawns| REC
    REC --> SDC
    AUD --> SDC
    AUD --> ALSA
    AUD --> BLUEZ
    CORE <-->|D-Bus| BLUEZ
    CORE --> WPA
    BLUEZ --> NET
    WPA --> NET
```

---

## 6. Processes and memory

One multi-call binary whose applets share text pages (four separately linked Rust binaries would each duplicate `std` and allocator overhead).

| Applet | Lifetime | Role | Scheduling | If it crashes |
|---|---|---|---|---|
| `dacos audiod` | Long-lived | Decode, buffering, ALSA output, DAC volume, output selection, transport and volume keys, play-event logging | `SCHED_FIFO`, `mlockall`, no allocation in the hot path | It should not: re-opening the audio device may fail until reboot (8 MiB contiguous buffer quirk). Written to not need restarting. |
| `dacos shell` | Long-lived | UI, library scanner and DB, art cache, settings, job scheduler, Wi-Fi/BT control. Threads, not processes. | Normal | Restarts; **audio keeps playing** |
| `dacos rec` | Seconds, daily | Activation/valuation, clustering, mix building, weekly discover pick | `nice 19` | Yesterday's mixes stay; retried later |
| `dacos init` | PID 1, from stage 5 | Mount, load vendor modules, start and supervise, ordered shutdown | Normal | — |

**The daily job is already built** as a library (`dacos-daily`, tested on the Mac): library index, event log and the last saved result in; today's named mixes out, saved as `today.tsv` so they stay the same until 04:00 tomorrow. `dacos rec` will be a thin wrapper around it. See [recommendation-engine.md §4.4](recommendation-engine.md#44-refresh-and-feedback-during-the-day).

**Why two long-lived processes.** Playback has to survive a UI crash, so audio cannot share a process with the UI. Going finer costs RAM for no benefit. The recommender is a child process so that its memory returns to the system when it exits.

**Memory budget (planning figures, unmeasured)**

Reference points from other people's measurements: about 27 MB free on the V1 with the stock player idle; Sonix runs its whole LVGL player on the V1 in 15–18 MB; a sibling device had about 13 MB available with Wi-Fi on.

| Consumer | Planning figure |
|---|---|
| `audiod`: compressed read-ahead ring | 4–8 MB (shrinks when radios are on) |
| `audiod`: PCM ring, code, heap | 3–5 MB (2 s of 24/192 in 32-bit words ≈ 3 MB) |
| `shell`: frame buffers, caches, atlases, code | 4–8 MB |
| SQLite page cache | 1–2 MB (capped with `PRAGMA cache_size`, no `mmap`) |
| `rec` (transient) | 2–2.5 MB |
| **DACOS total** | **about 30 MB** |
| Bluetooth / Wi-Fi daemons, only when on | 8–10 MB more |

The stock kernel has no swap or zram; do not assume either.

**Measured on the player 2026-12-23** (both radios on, nothing playing, no stock player): 56.9 MB in all, 24.5 available; `dacos run`, which is all of DACOS in one process, held 10.9 MB and had held 18.1. What DACOS has freed is given back to the system while the screen is off (`crates/dacos/src/memory.rs`), and BlueZ and its helpers run only while Bluetooth is on, or was in the last minute (`crates/dacos-bt/src/services.rs`).

**Music is read with `O_DIRECT`** (2026-12-19). DACOS runs from the card, so its code can be dropped from memory whenever the system wants room for its cache, and is then read again in the middle of a frame. Songs read the usual way caused exactly that. Anything else that reads much from the card while the interface runs should go past the cache too. Locking the program in memory (`mlockall`) also works, but costs about 8 MB.

---

## 7. IPC

- **`dacos-ipc` crate:** one Unix domain socket (`SOCK_SEQPACKET`) between `audiod` and `shell`, carrying `serde` enums encoded with `postcard`. Request/response plus published state topics. Both ends share the schema crate, so a mismatch fails at compile time.
- **No async runtime.** Threads and blocking I/O.
- **D-Bus** only at the boundary with BlueZ, through DACOS's own small client (§9), not `zbus`.
- Audio samples never travel over IPC. `audiod` opens files itself.
- `shell` talks to `rec` through files on the card (inputs are the event log and sidecars; output is the day's mix files).

```rust
// crates/dacos-ipc/src/lib.rs (sketch)
#[derive(Serialize, Deserialize)]
pub enum PlayerCommand {
    PlayQueue { tracks: Vec<TrackId>, start: usize, context: PlayContext },
    PlayMix { slot: MixSlot },
    Toggle, Next, Previous, Seek { ms: i64 },
    SetVolume { half_db: i16 }, SetOutput { output: Output },   // Output: SingleEnded | Balanced | Bluetooth
}

#[derive(Serialize, Deserialize)]
pub enum Topic {
    PlayerState(PlayerState),          // track, coarse position, format, output, bit-perfect flag
    Battery(BatteryState), Network(NetState), Bluetooth(BtState),
    LibraryChanged { generation: u64 },
    MixesUpdated { day: Date },
}
```

---

## 8. Audio engine (`dacos audiod`)

```mermaid
flowchart LR
    F["File on microSD"] --> RD["Reader thread<br/>bursts into a 4–8 MB ring<br/>of COMPRESSED data"]
    RD --> DEC["Decoder thread<br/>symphonia (FLAC → integers,<br/>no float stage)"]
    DEC --> PCM["Lock-free PCM ring<br/>0.5–2 s"]
    PCM --> OUT["Output thread (SCHED_FIFO)<br/>large ALSA periods"]
    OUT -->|bit-perfect| HW["ALSA hw: → 2× CS43131"]
    OUT -->|PCM| BA["BlueALSA PCM (when BT is on)"]
    VOL["Volume, mute, port select"] -.ALSA controls.-> HW
    OUT --> LOG["Play events → event log"]
```

**Why not whole tracks in RAM.** 24-bit/192 kHz stereo in 32-bit words is 1.5 MB per second; a five-minute track would be about 460 MB decoded. The engine buffers *compressed* data instead.

**Bit-perfect rules (unchanged from v0.1)**
- Open the `hw:` device directly: no `plug`, `dmix` or `softvol`.
- Request the source's exact sample rate. Never convert silently; if a format cannot be played natively, resample only after the user agrees and show **DSP active**.
- Volume is set in the DAC's own registers through ALSA controls, ramped to avoid zipper noise, with a maximum-volume cap and a remembered level per output. There are two outputs with a level of their own (2026-12-23): the sockets, which the driver does not tell apart, and Bluetooth, whichever device it is. The playback thread holds both (`Service::spawn_routed`), and the keys, the bar and the number shown are those of the one that is heard, or would be. The sockets stay at their own level until the headphones have taken the sound, so that connecting changes nothing in them. Both are kept in `.dacos/last`; a record from before has one, which both begin at. The cap is Volume Limit in Settings, Sound (2026-12-23): none, or 90 down to 20 in tens. It is held by the playback thread (`Volume::limit`), so it is the same for the keys, the bar on the panel, the sockets and Bluetooth; put lower, it brings the level down at once, and nothing makes the level go up by itself. DACOS begins at the level it was left at or at a chosen one (Starting Volume, 2026-12-23), under the cap, and above 40 of 100 in neither case: other headphones may be in it by then. Only when it starts itself again, without anyone noticing, does it keep the level as it is.
- **The DAC's own filter** is chosen in Settings, Sound (2026-12-23): fast or slow roll-off, each with low latency or phase compensated. It works in the DAC, after the samples, so playing stays bit-perfect with any of them. The interface leaves the choice where the playback thread sees it, and that thread, which has the card open, gives it to the driver between two blocks. **NOS**, the DAC without oversampling, is a switch beside it and goes the same way. The driver waits 150 ms before it changes that, longer than the 100 ms of sound the card holds, so the sound is muted meanwhile: a short silence when it is switched during a song.
- **Balance** (Settings, Sound; 2026-12-23) turns one side down and never the other up, so it cannot get past the volume limit. Ten steps to each side: 1 to 5 dB, 7, 10, 14, 20, and off (`Balance::quieter`). It goes to the playback thread as a request, like the volume, and is given with the level (`Output::set_balance`). On the sockets it is the DAC's own two volume controls, so the samples are untouched; Bluetooth headphones have one volume for both sides, so there it is in the samples (`Converter::set_sides`). Kept in `.dacos/balance` when the finger leaves the slider; a file that cannot be read is the middle.
- **Mono** (Settings, Sound; 2026-12-23) gives both ears half of each side. The playback thread does it to each block before any output has it (`convert::Mono`), so it is the same on the sockets and over Bluetooth, and the balance still works after it. It changes the samples, so a song with two channels is not bit-perfect meanwhile. It is on while there is a file `.dacos/mono`.
- **The equaliser** (Settings, Sound; 2026-12-24; `equalizer.rs` in `dacos-audio` and, for the presets, in `dacos-ui-model`) comes after Mono, also in the playback thread and so for both outputs. One bell filter for each band that is not in the middle: five bands (60, 230, 910, 3600, 14 000 Hz, Q 0.7) or ten (31 Hz to 16 kHz by octaves, Q 1.41), up and down by 6 dB. They are state-variable filters in 32-bit floating point, which stay exact at the lowest band and the highest rate; the usual biquads would need 64 bits there, which cost the player more. Before them the song is turned down by as much as the whole curve raises any pitch, so nothing raised is cut off by that; a wave whose parts come to lie differently can still go a little over, and is limited. A 16-bit song goes out as 24 bits with it, so going on and off in such a song starts the output again from the same place; every other change goes over from the old sound to the new within one block. It is off when no preset is on, and then nothing touches the samples. Presets are in `.dacos/equalizer`: the name of the one that is on, then a line for each of one's own (its levels, a tab, its name).
- **Crossfade** (Settings, Sound; 2026-12-24; `crossfade.rs`) mixes the end of a song under the beginning of the next in the playback thread, before Mono and the equaliser. When no more is left of a song than was chosen, the next one, which has been opened ahead, becomes the one that is on, and the decoder of the old one goes along with it until its share is nothing. The two shares are straight lines that always make one whole, so nothing can be cut off; the price is that the middle of a fade is a little quieter (about 3 dB for two songs equally loud). 16-bit songs get noise of one step against rounding. No fade: with another rate, channel count or width (the output has to start again), between two songs that follow each other on an album (`Decoder::leads_to`: same album and album artist, the next number or the first of the next disc, from the tags), when a song is looped, and while a finger is on the bar. At most half of either song is used, so three never meet. A song without these tags fades. Not bit-perfect during the fade only. The seconds are in `.dacos/crossfade`.
- **After an Album** (Settings, Sound; 2026-12-24) is done by the interface and not the playback thread, which knows files and not albums (`App::go_on_after_album`, `Catalog::album_after`). Once the last song of a queue started from an album is on, in order, the next album's songs are added to the end of the queue (`Edit::Extend`), so gapless, crossfade, Next and the queue's page work as inside one album. Hidden songs are left out. It waits a second after a change of the play mode, as the order of the mode before may still be told. Before the queue is shuffled or looped, the albums that are not on are taken out (`App::take_next_album_out`); which they are is read off the queue itself, so it holds after a restart too. It is on while there is a file `.dacos/next-album`.
- **Sleep Timer** (Settings, and the menu of the song that is on; 2026-12-24). The interface counts the time (`App::tend_sleep`); the playback thread does the rest. `FadeOut` lowers the samples as the last step before the output (`quiet.rs`, squared, so that it sounds even; 16 bits stay 16, with dither), over song changes too, then pauses; when the music goes on it comes back within half a second. A song is not marked bit-perfect meanwhile. `StopAfter` lets the song end as the last of a queue does, with no crossfade, and the next one waits paused. `Status::stops` counts these, so that the interface can tell a new one from the one before.
- The **Bit-perfect** indicator is lit only when rate, format and gain are untouched. Bluetooth is never bit-perfect. Built 2026-12-23: the words "Bit-Perfect" under Now Playing's bar, and nothing in their place when it is not so, but for "Equalizer" while that is on. Two things must hold. The file (`Format::exact`): it stores samples and all their bits are given out, so not MP3, not more than 24 bits, not floating point, and not after a damaged piece. The output (`Output::exact`, no unless it says yes): only the card, opened itself at the file's rate and width with resampling forbidden. **Anything that is added later and changes samples (ReplayGain, equaliser, mono, crossfeed) must make `Status::exact` no**, and may then say DSP active in the same place. The volume, the balance and the DAC's filter work in the DAC, after the samples, and do not count. It is what DACOS hands to the driver; that the jack gives the same has not been measured.

**Gapless.** The next track's first packets are pre-read into the compressed ring (kilobytes). With matching formats, samples are written continuously. MP3/AAC encoder delay and padding are trimmed from LAME / iTunSMPB metadata.

**Sample-rate changes:** soft-mute → drain → `hw_params` again (without closing the device) → unmute. Whether the vendor driver allows this without a re-open is spike 3.

**What was learned about them (2026-12-21, from the stock 1.2 modules, the player's kernel log and public sources; nothing tried on the player yet).**
- **A rate change can never be gapless on this player.** The rate is set when the card is set up (`hw_params`), not when it is opened: the board's driver calls `hbc3000_set_samplerate`, which holds the clock chip (an FPGA, by a community account) in reset, writes the new clock and starts it again. The serial clocks stop whichever way the change is made. No player found does it without a break either: MPD, squeezelite and mpv close and open the device again, PipeWire and Rockbox resample.
- **The device can stay open.** alsa-lib's `snd_pcm_set_params` on a handle that is set up already frees the old set-up and makes the new one (`hw_free`, `hw_params`, `prepare`); the kernel takes that after a drain. The board's driver has a `hw_free` of its own. What staying open saves is the open and the close: the DAC driver's `startup` and `shutdown` and alsa-lib reading its configuration. Whether that is shorter, or quieter, is for the player to tell.
- **The stock audio port module already sends silence** when the card is set up (`aic_if_send_invalid_data_everytime`, `aic_send_invalid_data_time_ms`): HiBy's own guard against a click. It refuses a new set-up with "playback is already initialized" while its stop has not finished, so a set-up made at once after a drain may need one more try.
- **Two mutes.** "Mute Output" is most likely the DAC's mute pin (`cs43198_mute_gpio`); "Soft Mute" is the DAC's own ramp, a further 130–150 ms. DACOS mutes with "Mute Output" around every new start already.
- **The plan.** Keep the device open across a rate change: drain, "Mute Output", `snd_pcm_set_params` at the new rate on the same handle (once more if refused as busy), unmute. Measure it against closing and opening on the player before changing `AlsaOutput`: the time of each step, a click or not (at a low volume, headphones out of the ears first), and the kernel log of each way, for 44.1 → 48, 44.1 → 96 and 48 → 44.1 kHz. Resampling to one rate is not considered: it would no longer be bit-perfect, and albums rarely mix rates.
- **The test for it (2026-12-21): `dacos ratetest --way <reopen|keep> [--rounds n] [--volume v]`.** Quiet tones of 1.2 s, each faded in and out over 5 ms so that a click heard is the change, at 44.1 and 48 kHz in 16 bits and 44.1, 96 and 192 kHz in 24, each a different kind from the one before. At every change it prints each step and how long it took (drain, mute, free and set up, or close and open, unmute), the first block's write, the dropouts, and the time since the system started, as the kernel log counts it. `AlsaOutput` has both ways (`RateChange`); DACOS still uses `Reopen` until the player has said which is better. The volume is at most 40.

**What exists of it (2026-12-21).** No compressed ring yet: the next track is opened on a thread of its own 10 s before the end of the one on (`AHEAD_MS` in `service.rs`), which reads its headers and decodes its first packet. At the end, one of the same rate, channels and width is written on with no new start of the output, on the card and over Bluetooth alike; the output is told nothing. One of another kind starts the output again; the card first lets the last tenth of a second of the old one play out, then is reopened (the soft mute and `hw_params` without a re-open wait for spike 3). MP3 delay and padding are trimmed by `symphonia` from the LAME tag (`enable_gapless`); AAC is not played yet. A queue changed, a skip back or a new order lets the track opened ahead go unused. With crossfade on, the next track is opened that much earlier.

**Starting configuration:** output thread at `SCHED_FIFO` priority 80 with 300 ms of pre-roll, which is what Sonix uses on this device.

**What exists (2026-12-19): the first cut.** `dacos-audio` and `dacos play` do the middle of the diagram above in one thread: decode a block with `symphonia`, write it to `hw:0,0`, look at the keys. Samples stay integers, the card runs at the file's rate and width, and volume is the DAC's own. There is no compressed ring, no PCM ring, no output thread, no gapless and no logging yet. It has played a FLAC from the card on the owner's player without a dropout.

**And joined to the interface the same day.** `dacos run` puts the playback on a thread of its own (`service.rs`), steered by messages and read through a status, with the interface's `Player` in front of it. That is `audiod` and `shell` in one process: the split into two, the socket between them and the real-time priority are still to come. On the owner's player it ran for five minutes under touch and buttons with the interface at 20.7 ms a frame.

**What spike 3 answered on the owner's unit**
- The device offers S16_LE and S24_LE at 8 kHz to 768 kHz; 44.1 kHz 16-bit is what has been played.
- The kernel drivers do the codec set-up. The stock player only sets five mixer controls and uses the same device, so audio works with it frozen.
- Volume is attenuation in the DAC (0 is full volume) and cannot be read back; port 2 feeds the jacks.
- The stock player holds the device for about 30 s after its music is paused.

**What is still not known**
- Which of the higher rates really work, and whether the format can change without closing the device.
- Whether audio works with the stock player gone altogether, not just frozen.
- Clock selection: whatever the vendor driver does. DACOS has no control over it.

**Decoding capacity.** Measured on the player 2026-12-19: CD-quality FLAC takes 2% of the core and 44.1 kHz MP3 7%. Still an estimate: 10–25% of the core for 24/192 FLAC. The decoder sits behind a trait so libFLAC or a fixed-point MP3 decoder can be swapped in through FFI if spike 4 disappoints.

**Transport and volume keys** are read by `audiod` directly from evdev, so a busy or crashed shell never blocks them.

**Event logging.** `audiod` appends one 16-byte record per play to the event log on the card ([Recommendations §2.2](recommendation-engine.md#22-event-log)). This is the first recommender code to exist and it runs from the first day DACOS plays music. **As built (2026-12-19):** there is no `audiod` process yet; `dacos run` does it in one process. The playback thread reports each play as it ends and the interface's player writes the record to `.dacos/events.log` in the music folder, synced at every track boundary, next to the library index (`library.tsv`) and the day's mixes (`today.tsv`). At start the index is brought up to date, the log is read and the daily job is run with both.

**USB**
- **File transfer:** USB mass storage of the microSD, which is what the stock system already exports. The card is unmounted locally while a computer has it.
- **USB-DAC mode: deferred.** The standard UAC2 gadget only gained the feedback endpoint that macOS and Windows need around Linux 5.14; on 4.4 the only route is HiBy's closed `uac_sa` function.
- **USB digital out** through `snd-usb-audio` (present in the stock kernel): a later, lower-risk addition.

**ReplayGain / EQ:** both P2 and off by default. ReplayGain as v0.1 (attenuation in the DAC), not built. The equaliser is built otherwise than v0.1 said, see above: 32-bit state-variable filters, and 24-bit output instead of dither.

---

## 9. Bluetooth and Wi-Fi

Both radios are **off by default** and their daemons run only while the radio is on, because of the memory cost (§6).

**Bluetooth**
- No Rust stack does A2DP (`bluer` is a binding that needs BlueZ; the embedded Rust stacks are BLE-only). The realistic stack is **BlueZ + BlueALSA** (A2DP only), controlled from Rust over D-Bus, with C codec libraries.
- A community project runs exactly this on the HiBy R1 and negotiates LDAC → aptX HD → aptX → SBC; it calls itself experimental with occasional pairing problems.
- **Corrected 2026-12-19 from the owner's unit:** the V1's stock system already runs BlueZ and BlueALSA (`bluetoothd`, `bt-agent`, `bluealsa -p a2dp-source`), started at boot with the adapter left powered off, with LDAC, aptX and SBC libraries present. (An earlier version of this document said it used Broadcom's BSA; those programs are on the system but are not started.) So the first real backend can drive the stock daemons as they are: power, discovery, pairing and connecting through BlueZ's D-Bus objects, and sound through a BlueALSA PCM, as the stock `bt_alsa_sink` does. Details in [hardware.md](hardware.md) §5.
- **It must be done from inside DACOS, over D-Bus.** The stock helper programs (`bt-adapter`, `bt-device`, `bluealsa-cli`) could not start while DACOS ran beside the frozen stock player: no memory for one more thread. Starting programs to switch the radio is not an option there.
- **In the interface** Bluetooth is one trait (`dacos_ui_model::Bluetooth`: state, power, connect, disconnect, search, forget, tick). The state lists the devices to connect to and, separately, every device the radio remembers, whether it is on or not. The pull-down panel and the Bluetooth pages behind it (§10.8) are written against it; a stand-in implements it in the simulator. On the player it is `dacos-bt` (2026-12-19): one thread that owns the bus connection, asks BlueZ what there is every 0.7 s while the radio is on, and carries out power, a 30 s search (classic Bluetooth only), pairing through the stock agent, and connecting to one device at a time; a device is forgotten with `Adapter1.RemoveDevice` (BlueZ's list is shared with the stock player while DACOS runs beside it). Tried on the player as far as power, a search and pairing; no connection has worked yet. It does not trust the daemons to stay: a BlueZ that stops answering makes the tile say "not available" until it answers again, and a bus that goes away is connected to again (the stock system restarts the bus around sleep). When BlueZ is lost it writes down what the kernel says the three daemons are doing, because the stock system logs nothing.
- **The D-Bus client is DACOS's own** (`dacos-bt`: `wire.rs`, `bus.rs`), not `zbus` as first planned: a dozen method calls on one socket did not justify an async runtime in an executable that lives in RAM. It speaks little-endian only and checks every length it reads.
- **Sound (built 2026-12-19, on the Mac; not yet tried on the player)** goes through BlueALSA's own D-Bus interface rather than through ALSA's plug-in, so that no ALSA library is needed: `org.bluealsa.PCM1.Open` answers with a pipe for samples and a socket for commands (`Pause`, `Resume`, `Drain`), passed as file descriptors, which the client now receives. Rules, as built:
- **The Bluetooth line is never left without sound** (2026-12-19). On the player a gap in the sound sent (one second of nothing) lost the sound in the owner's AirPods until they were connected again, whatever BlueALSA was told. So the output has a thread of its own that feeds the line: music when there is some, otherwise silence, kept 150 ms ahead of time. A pause is silence in place of the music; a skip drops what waits and the next track follows down the same line; the end of a track is not drained. BlueALSA's `Pause`, `Drop`, `Resume` and `Drain` are not used. After 20 s of nothing but silence the line is closed, and the next sound opens it again. What BlueALSA already holds (a third of a second at most) is still played after a skip or a pause.
  - **Which output plays** is decided by one switch, kept by the radio code: the DAC, Bluetooth while a device is connected, or *moving* while one device is let go for another. The playback thread's output is a pair (`dacos_audio::Routed`): a track started with headphones connected goes to them; headphones connected mid-track take the track over; **headphones that go away pause the music at its place. It never moves to the DAC by itself.** A device that is connected and takes no sound makes the track wait too: after 3 s the radio code is asked to put that right, which it does by asking BlueZ for the device's sound, then by connecting it afresh, then by letting it go (2026-12-20). While the sound is moving the track waits at its place, and goes on once the new device takes sound (with the same help if it does not); if the new device does not come, the track is left paused there, and the next press of Play sends it wherever sound goes then (2026-12-20). BlueZ saying that the new device cannot be connected to is not the end of it: for 5 s more the device may still turn up, as the owner's speaker did.
  - **The link's shape is fixed** when the headphones connect (rate, channels, 16 bits for SBC), so every file is converted to it (`dacos_audio::Converter`: windowed-sinc rate change, triangular dither). This is the one place DACOS resamples without asking, and §8's rule stands: Bluetooth is never bit-perfect.
  - **Volume: the device's own where it acts on it at once, the samples everywhere else** (2026-12-19; which device is which, 2026-12-20). The device's service records decide, not BlueZ, which claims a `Volume` for everything: a remote control target of AVRCP 1.4 or later, an amplifier and not a player. For those the 0 to 100 scale becomes their 0 to 127 through BlueALSA's `Volume` property and the samples are sent whole, because the owner's AirPods came up at 1 of 127, and because a lossy codec does badly with sound turned far down before it. For every other device the samples are scaled, half a decibel a step, and its volume is never touched: a volume sent to the owner's JBL speaker waited 40 s in BlueZ and then arrived with all the others in a burst. With any doubt, scale: it works with everything. The first volume waits until the remote control's channel is up, since BlueZ loses one set before. The bar does not yet follow changes made on the device. The volume is set by a thread of its own, newest level only and at most every 100 ms, so that a held volume key never holds up the thread that plays.
  - **Opening the line takes seconds** (BlueALSA starts the stream first: 4.0 s the first time on the player, 0.4 s the next), on the playback thread; 10 s is allowed. Nothing else waits for it: quitting goes ahead of it and leaves the thread behind after 2 s, skips asked for meanwhile become one jump, and after a try that failed slowly the DAC plays for a minute before Bluetooth is tried again, unless the headphones are connected afresh.
  - **Memory:** BlueALSA's encoder needs room to stay in memory. With 9 MB available on the player it stalled; with 20 MB it kept up using a tenth of one core. DACOS must not be run from a RAM disk beside it.
  - Links wider than 16 bits (LDAC, aptX HD) are refused for now and the DAC plays.
- **Codec expectations:** SBC is certain. LDAC transmit is possible with the open AOSP encoder (it has a fixed-point build); its CPU cost alongside decoding on this core is unmeasured. aptX works through `libfreeaptx` with an unresolved patent position that is tolerable only for a private build. HiBy's UAT, aptX Lossless/Adaptive and LC3 are gone.
- **AVRCP.** The headphones' buttons arrive as keys of an input device BlueZ makes for each connection, named "<device> (AVRCP)"; DACOS opens it when the kernel says it has come and acts on it as the transport on every screen, play and pause both turning the music over (2026-12-20). The headphones are told whether music plays (2026-12-21, `dacos_bt::remote`): DACOS registers a media player with BlueZ (`org.bluez.Media1.RegisterPlayer`) and signals each play and pause, because BlueZ without one always says "stopped", and the owner's AirPods then send "play" for one, two and three taps alike. `CanControl` is left out, so the presses go on arriving as keys. Still planned: their volume shown on the bar, and the song's title for what can show it.
- **Risk:** memory, more than the kernel: BlueZ and BlueALSA are seen running on the 4.4 kernel as the maker built them, but what a connection and an encoder cost beside DACOS is unmeasured. Whether a device connects and plays from DACOS is untested. SBC first.

**Wi-Fi (2.4 GHz, Wi-Fi 4)**
- The stock closed `cywdhd` driver with the stock `wpa_supplicant`.
- Uses, in order of payoff: (1) network time for the recommender's decay clock, (2) discovery pool refresh on the device, (3) optional ListenBrainz listen submission. See [Recommendations §5](recommendation-engine.md#5-discovery).
- **Adding music** (planned 2026-12-21, [add-music-plan.md](add-music-plan.md)): songs downloaded to the card from sources the listener signs in to, Telegram first. One queue for all sources, one song at a time, behind the music. The library takes in a song while DACOS runs (built 2026-12-21, on the Mac): a thread reads its tags, keeps the index and makes the catalogue anew, and the interface swaps that in between two frames. The queue is `dacos-fetch` (built 2026-12-21, on the Mac, with a made-up source): a song is put together in `.dacos/incoming`, what is known of it is written down, and its rename into place is the last step. The pages ask everything of one trait, `AddMusic` in `dacos-ui-model` (built the same day, with a made-up source); its state carries a number that changes with it, so that a chat of hundreds of songs is not compared at every frame. Artists and albums keep their numbers for one run of DACOS, not beyond it; only track ids last.
- Only while charging and on a known network, unless the user starts it. (A chat whose new songs are to be fetched by themselves counts as started by the user.)
- **First-time setup as built (2026-12-19):** Welcome (the Wi-Fi page with a way past it; the radio is switched on without being asked), the time zone, and only without a network the date and time by hand. The pages are those of Settings. They lie over Home, with no way back out, and the pull-down panel stays shut. That it has been gone through is a file on the card, `.dacos/set-up`. The choice of a language comes in between when there is a second one.
- First-time setup asks for a network for one thing, the clock, and can be gone through without one (the owner's wish, 2026-12-19); the time is then set by hand. Setup downloads nothing. The owner asked for only the chosen language and zone to be kept, unless the rest has no impact. For the zones it has next to none: the rules of all 418 are 12 KB in a program of 12 MB, read only when a zone is looked up. The texts of a language should be of that order too (an estimate: there is only English so far). What is large is fonts (1.1 MB now), and the Hebrew one is needed for song titles whatever the language is.
- **`dacos-net` (2026-12-19)** talks to `wpa_supplicant` over its control socket (datagrams of text), from one thread, as the Bluetooth thread does: it asks how things stand twice a second and is told when a search ends or a password is refused. Joining is `ADD_NETWORK`, `SET_NETWORK`, `SELECT_NETWORK`; once there is an address, `SAVE_CONFIG`. What did not work is undone with `RECONFIGURE`, so a wrong password is never written down. The address comes from the stock `udhcpc`. One that is found there counts only with a default route beside it: switching the radio off takes the route and leaves the address. Wi-Fi is left on or off as it was found.
- **The time** is one SNTP question to `pool.ntp.org` each time a network is joined. The server's name is looked up by DACOS itself: the player's glibc 2.22 reads the name server's address once, when a program starts, which is before there is a network.
- **The keyboard** has the letters, capitals, figures and signs of any Wi-Fi password on four rows. Its keys are 24 px wide, narrower than a fingertip, so they leave no gaps, the one under the finger is shown large above it, the finger can move to another, and it is lifting it that types. The password is shown as it is typed. Making likely next letters' areas larger, as iOS does, would cost about 1 KB, but is for words: kept for a search field, not for passwords. The search (2026-12-23) does that, from the names in the library and not from a list of words: a place on the keys goes to the letter for which distance and likelihood together are best, no letter is favoured so much that another loses its middle, and each touch keeps the letters it was near, so that a name nearly typed is offered as "Did you mean". It has a layer of Hebrew letters in place of capitals, and shows the best two finds between the box and the keys.
- HTTP: `ureq` + `rustls` on a worker thread, if `rustls` builds for this target (spike 8).

---

## 10. UI stack: Apple feel without a GPU

### 10.1 Why not GPUI

GPUI needs a Vulkan-capable GPU and has no CPU renderer. v0.1 already named **Slint with renderer-agnostic view models** as the fallback; on this device the fallback is the plan.

### 10.2 The stack

| Layer | Choice | Notes |
|---|---|---|
| Toolkit | **Slint 1.x, software renderer**, default features off, GPLv3 licence option | Native RGB565 pixel type, partial and line-by-line rendering; ran on a 264 KB microcontroller at 320×240. The royalty-free licence excludes embedded devices; GPLv3 is free and only binds if DACOS is distributed. |
| Platform glue | A custom `slint::platform::Platform` in `dacos-ui`: one off-screen window and a clock the host drives | Skips Slint's stock Linux backend, which pulls in libinput, udev, xkbcommon and fontconfig. The device host (`dacos-fb`, planned) adds `mmap` of `/dev/fb0` and raw evdev for touch and keys. |
| Compositor (in `dacos-ui`) | RGB565 frame blitter that DACOS owns | Snapshot push/pop slides with parallax, and a sheet that rises from the bottom over a still screen (Now Playing), with the status bar's rows faded by a one-multiply 565 mix. Planned: dimming behind the sheet, rounded sheet corners. This is what makes the iOS-style motion cheap. |
| Images | Decode and scale art on a worker thread; cache 240 px and 36–44 px variants as RGB565; one pre-blurred, darkened, dithered 240×320 background per track | Handed to Slint as pixel buffers |
| Text | **Inter** (Regular / Semibold / Bold) for Latin, Cyrillic and Greek; **Noto Sans Hebrew** for Hebrew, handed to Slint as a fallback font; `fontdue` + an LRU glyph cache kept in reserve for scripts Slint cannot draw | See risk below |
| Icons | Lucide or Phosphor, pre-rasterised to alpha masks at 20 / 24 / 28 px | ISC / MIT |
| View models | `dacos-ui-model`: plain Rust, no toolkit types | Keeps the LVGL fallback cheap |
| Simulator | `dacos-sim`: the same UI on macOS at exactly 240×320, nearest-neighbour scaled, keyboard keys as the six buttons, a scripted fake player | Most UI work happens on the Mac in RustRover |

**Risks specific to Slint**
- Nobody has published a Slint result on any MIPS target. Build, speed and memory are unproven (spike 5).
- Its software renderer has **no rotation or scaling** (work around with pre-rendered sizes) and its text is **"currently limited to western scripts"**. Music tags routinely contain Hebrew, Arabic, Cyrillic or CJK. The contingency is to rasterise text rows with `fontdue` and hand them to Slint as images; right-to-left and shaped scripts need a real shaping stack at higher cost. **Found while building (2026-12-19): Slint 1.19 does shape and order Hebrew correctly in the software renderer, given a font that has the letters.** It takes extra fonts only from a folder named by the `SLINT_FONT_PATH` setting, read once when its font list is first made, so `dacos-ui` writes its embedded Hebrew font to the temporary folder and sets that before the first window exists. The picture on the player equals the Mac's pixel for pixel. The `fontdue` route is therefore not needed for Hebrew; it stays the plan for a script Slint gets wrong. **One thing Slint does get wrong, and DACOS does itself:** shortening a line of mixed direction. Slint drops what sticks out at one side of the picture, which is the middle of such a text, so `dacos-ui` cuts any text with right-to-left letters in reading order before handing it over (`fit.rs`), measuring with Slint's own engine through a hidden text element. About 1 ms a measurement on the player, once per text.

**Fallback: LVGL 9 through raw FFI** with a thin safe wrapper of our own. It is the lower-risk engine (C builds anywhere, official fbdev driver, Sonix already runs LVGL 9.6 on this exact panel), at the price of a C core and a default look that must be fully restyled. **Switch if** Slint will not build on `mipsel`, a full redraw exceeds about 30 ms, or non-Latin text cannot be made acceptable.

### 10.3 How the motion stays cheap

A 240×320 RGB565 frame is 153,600 bytes. A full-screen copy costs about a millisecond on this CPU and a full-screen alpha blend a few (estimates). What does not fit is re-rasterising text and re-walking the widget tree for the whole screen every frame. So every effect is **compute once, then move pixels**. Design target: 30 fps for full-screen motion, 60 fps as the hope.

| iOS-style effect | Technique |
|---|---|
| Push / pop navigation | Render outgoing and incoming screens once into two 154 KB buffers; slide them with row copies. The outgoing screen moves a fraction as far (parallax). |
| Swipe-back | Bind the slide offset to the finger; release into a spring, completing or cancelling by velocity |
| List scrolling | Shift the still-valid region, draw only newly exposed rows; momentum decay and rubber-band overscroll are arithmetic on one value per frame |
| Now Playing background | Album art downscaled, box-blurred three times, darkened, dithered to RGB565 **once per track**, ahead of time: in steps of at most 13 ms while nothing moves, for this track and its neighbours in the queue (§10.10) |
| Frosted glass (the pull-down panel) | The screen is blurred **once**, at a quarter of its size, when a finger comes down at the top edge; every frame after that mixes finished pictures (§10.10) |
| Glass bars (the mini player) | Opaque fills lit from above with a bright rim, in the album's colour; no live blur |
| Large title | Cross-fade between two pre-rendered sizes |
| Rounded art + shadow | Pre-computed anti-aliased corner masks and a cached shadow patch |
| **Skipped** | Live blur, live scaling, perspective Cover Flow: high cost, little gain at 2 inches |

**Tearing is an open question.** The panel refreshes from its own memory; a tear line appears if a write crosses its scan, most visibly in horizontal slides. Whether the TE signal is wired or the driver offers a vsync wait is unknown; the 240×640 virtual framebuffer suggests page flipping may be possible (an inference to test). Until settled: render to a back buffer, present whole frames, drive animation from a monotonic clock, and prefer vertical or fading motion if tears show.

### 10.4 Design scale ("DACOS scale", pixels)

Apple's physical sizes do not fit: at about 200 ppi a true 44 pt target is 54 px, which leaves five rows. The scale keeps Apple's hierarchy and ratios at roughly watchOS proportions. It is this project's translation, not an Apple specification, and needs a finger test on the device.

| Token | Value |
|---|---|
| Base grid | 4 px |
| Side margin | 12 px |
| Status bar | 24 px (20 until 2026-12-20): the clock in bold, 15 px, and right after it the volume: a speaker whose two waves light up with it, and the exact number; on the right, marks for Bluetooth and Wi-Fi, dim while on without a connection, and the battery |
| Navigation bar | 36 px (title 17 px semibold; back chevron with a 44 px hit area) |
| List row | 44 px single line (six visible); 52–56 px with subtitle; optional 32–36 px compact mode for button-only use |
| Minimum touch target | 40×40 px, prefer 44×44 |
| Transport buttons | Rounded blocks 54 px high: play 88 px wide and solid, the skips square and glass, 8 px apart, 17 px corners; the hit areas meet half way between them and reach the bottom edge |
| Mini-player bar | a 46 px capsule in a 54 px band |
| Type | Large title 28 px bold · body 17 px · secondary 13 px · nothing below 12 px |
| Corner radii | Thumbnails 8 px · focus bar 12 px · large art and mini player 14 px · blocks and cards 17–18 px |
| Separators | 1 px, inset to the text edge |
| Scrubber / volume | Scrubber 6 px with the times beside it; held, 12 px and the page's width, no thumb, with the time gone and the time left at 22 px over its ends (2026-12-21); to a finger it is all the room between the song's names and the blocks, and for one that goes sideways from the artist's line to the middle of the blocks |

**Rules:** one typeface, hierarchy from weight and size (no light weights). Dark by default. One accent colour at a time, used only for interactive or selected things. Secondary text by opacity. Chevrons for drill-down. Album art is the hero; chrome recedes. Tabular digits for time.

**Two choices change the look** (Settings, Display; 2026-12-24; `look.rs`, `Sizes` and `sync_look` in `dacos-ui`). The table above is the look with neither of them made.

- **Text Size**: Small, Normal, Large. It changes the lists, the mini player, Now Playing and the panel that explains a setting; the status bar, the keyboard, the control panel and Home's large title stay as they are. Large is body 19 px, secondary 15 px, rows 50 and 62 px, and a list's title 19 px; the mini player's title stays 15 px, as there is no room beside it. Small is body 15 px, secondary 12 px, rows 40 and 48 px, which is the least a finger is given. A name of DACOS's own must fit its row at Large, and an explanation must leave the page's title to be seen (`tests/look_large.rs`).
- **Accent Color**: Green (`#3ddc97`, as it was), Teal, Blue, Purple, Pink, Orange, Yellow, Lime. Each has a contrast of over 7 to 1 on black and under the dark text on it, and none is red, which warns. The focus bar's light upper end is mixed with white for all but green: made only brighter, purple turned pink there and yellow green.

**The battery's figure can be left out** (Settings, Display, Battery Percent; 2026-12-24; shown at first). The battery keeps its size and place, its empty part is darker, and the bolt is in its middle. At least 15% of it is always coloured then, so that the red of a nearly empty one is seen.

**What a setting does is explained when a finger is held on it** (2026-12-24; from 2026-12-23 until then it was behind a question mark after the name, which the owner found cluttered; `explained.rs`, `App::hold`, `AboutSheet` in `app.slint`). The rules, for every setting there is and will be:

1. Only a setting whose name does not say what it does is explained. Holding works anywhere on its row, for as long as on a song (0.45 s), and never also does what a tap would. Nothing on the row shows that it can be held.
2. The line under a setting's name says what it is set to, and nothing else. What explains it goes into the panel.
3. Holding opens a panel from the bottom, over the page, which stays where it is and is darkened. In this order: the name, what it does, what comes of it, and in grey where it does nothing or what it costs.
4. All of it is seen at once, without scrolling, and the panel begins at row 110 of 320 or lower. A test measures each one (`crates/dacos-ui/tests/explained.rs`): a text that is too long is made shorter.
5. On a page of choices each choice keeps its short line and is not explained.
6. A new setting is also put back by Reset Settings (`App::reset`), and is added to `with_all` in its test.

The panel is no page: the stack does not change. A tap beside it, a finger going down or the way back closes it; the music's keys go on being the music's. It moves by `compositor::cover`, which mixes two finished pictures and lays out no text.

### 10.5 Feel checklist, in order of impact per CPU cycle

1. Instant pressed-state feedback on touch-down or key-down, within one frame.
2. Strict typography (Inter, three weights, the scale above).
3. The restrained colour system.
4. Buttons that mean the same on every screen, so that the music is worked without looking.
5. Finger-tracked list scrolling with momentum and rubber-banding.
6. Snapshot push/pop with interruptible springs (300–350 ms) and swipe-back.
7. Frame loop fully idle when static; animation driven by the clock.
8. Then: rounded art with cached shadow, blurred Now Playing background, mini-player rising into a sheet, collapsing large title, thickening scrubber.

### 10.6 The simulator, and what the first cut does

> **Implementation status (2026-12-18).** `dacos-ui-model`, `dacos-ui`, `dacos-daily` and `dacos-sim` exist. The interface renders through Slint's software renderer into a 240×320 RGB565 buffer on the Mac and is covered by 14 golden images. What it shows is the recommender's real output. Nothing has run on the device: build, speed and memory on MIPS are still spike S5.

```bash
# An invented library and listener, run through the real daily job
cargo run --release -p dacos-sim

# Your own library index and event log (made by dacos-sync)
cargo run --release -p dacos-sim -- --library data/library.tsv --events data/history.log
```

| Option | Effect |
|---|---|
| `--library FILE` | A library index from `dacos-sync scan` or `library-from-history`. Without it, the invented library and listener are shown and nothing is saved. |
| `--events FILE` | An event log from `dacos-sync import`. May be repeated. Without one you get Library Mixes. |
| `--state FILE` | Where today's mixes are kept between runs. Default: `today.tsv` beside the library. |
| `--date YYYY-MM-DD` | Show that day's mixes instead of today's. Nothing is saved. |
| `--rebuild` | Build today's mixes again even though they are saved. |

Today's mixes are reused until 04:00 tomorrow, or until the library or the event log changes, exactly as the player will keep them. On start the simulator prints where its data came from, whether the mixes were built or loaded, and each mix's name and length.

| Key | Device button |
|---|---|
| Up / Down | Previous / Next |
| Enter or Space | Play (hold: back) |
| `=` / `-` | Volume up / down |
| P | Power (screen off and on) |
| S | Save a screenshot (not a device button) |
| Mouse | Touch |

`--scale 1|2|4` sets the window size; the frame is always the panel's exact pixels, enlarged without smoothing (checked by capturing the window). Enlarged, it looks blockier and softer than the real panel will: the panel shows the same pixels at about 200 per inch. `--scale true` shows one device pixel per screen pixel on a Retina display, which is the closest view of the real sharpness, at about 80% of life size.

**How it is put together**
- `dacos-ui-model` holds everything that is not drawing: the drill-down stack, the button mapping, press detection (short / long / repeat), the catalogue type (with a small invented one for tests) and a fake player that advances a clock.
- `dacos-daily` runs the daily job and builds the catalogue the screens list from a library index and the day's mixes, including the short reason shown for each pick. It also holds the invented library and listener.
- `dacos-ui` owns the Slint screens and an off-screen Slint window. Time only moves when the host calls `advance(ms)`, so tests are exact. Pushes and pops go through the slide compositor; the status bar stays still while screens move. A list gives Slint only the 48 rows around the screen and moves that window as the list scrolls, so a list of 20,000 rows costs the same to draw as one of 20. Each level's scroll position is kept while you are deeper in the stack.
- `dacos-sim` is the host: a window, keys and mouse. The device host (framebuffer + evdev, the planned `dacos-fb`) will replace only this part.
- **Golden images:** `cargo test -p dacos-ui --test golden` renders a scripted session and compares each frame pixel for pixel with `crates/dacos-ui/tests/golden/*.png`. `DACOS_BLESS=1` accepts new images after an intended change. They use the small fixed catalogue, so tuning the recommender never changes them.
- **Real mixes on screen:** `cargo test -p dacos-sim --test real_mixes` drives the rendered interface over the invented listener's mixes and checks it through the view model (mix names on Home, picks in order, the reason on Now Playing, taps deep in a long list). It writes its frames to `target/tmp/real-mixes-*.png` for a person to look at.

**Where the first cut differs from the plan above**

| Plan | First cut | Why / what is left |
|---|---|---|
| Glyphs pre-rendered into atlases | Inter Variable is embedded in the binary and rasterised at run time by Slint (with its glyph cache) | It works with one font file and all weights. Whether run-time rasterising is affordable on the player is part of spike S5. Pre-rendering stays the fallback, at a cost found in the first MIPS build: Slint in that mode has no vector paths, so the icons would have to become images (§4). |
| Lucide or Phosphor icons | Six icons drawn as simple vector paths in `app.slint` | No icon set was downloaded. They are original shapes; swap in an open set later if wanted. |
| Momentum scrolling with rubber-band overscroll | Slint's built-in flickable list | It scrolls by touch and follows the button focus, but has no iOS-style bounce. Moving the list into the compositor is the planned fix. |
| Instant pressed state | The pressed state appears about 100 ms after touch-down inside lists | A scrolling list waits briefly to tell a tap from a drag. Buttons outside lists respond at once. |
| Swipe-back gesture | A swipe right goes back, on a song only from the left edge (also: down leaves Now Playing, up from the mini player opens it; on Now Playing itself left is the next track and right the previous one, so right does not go back there; the two tracks' screens then travel sideways together, `compositor::pan`, starting when the player reports the new track; on the mini player the same, from one end of it to the other, where it alone travels, `compositor::pan_foot`; to where there is no track it gives a little and comes back, `compositor::nudge`, and the player is not told). Recognised in `dacos-ui` (`gesture.rs`) while the finger is down; the slide then plays by itself | Binding the slide to the finger, with release completing or cancelling by velocity, is still to do. It needs the screen underneath drawn before the swipe is committed. |
| Blurred album-art background, real artwork | Done for albums with a cover: blurred, darkened and dithered once per track. Without one, a soft glow in the album's placeholder colour, with the art's shadow painted into it (§10.10) | The cover is read and scaled on a thread of its own; the rest is made on the interface's, in steps, while nothing moves. No cross-fade on a change of track. |
| Lists of any length | Done in the renderer: 16 rows at a time (48 until 2026-12-19; every row held costs time on every frame, so fewer is faster), each keeping its own slot so that scrolling by a row rewrites one entry (measured: 0.3 ms per focus step on a 20,000-row list on the Mac, against 38 ms with every row instantiated) | The view model still builds every row of a page when it opens. Fine on the Mac; on the player the rows must be paged from the database. |
| "Why this track?" as its own sheet | The reason replaces the queue position in Now Playing's header for tracks started from a mix | One line, about 24 characters. Enough for v0's reasons. |
| Mini-player rising into a sheet | Now Playing rises from the bottom edge as a whole screen and falls away again, however it is opened or closed | The mini player does not grow into it; square corners; nothing dims behind; it does not follow the finger. |
| Collapsing large title | Not built | |
| Volume display | A bar in the status bar's place for 1.5 s after a volume key: a track and the number, 0 to 100. A tap is one step; a held key waits 0.4 s, then steps every 120 ms, every 60 ms from 0.9 s and every 25 ms from 1.6 s (the whole scale in under 4 s) | Display only; cannot be dragged. With a volume limit it stops there. |

### 10.7 Legal line (a risk summary, not legal advice)

| Free to use | Off-limits |
|---|---|
| Layout conventions, drill-down navigation, large titles, spring motion, blurred-artwork backgrounds | Apple's **San Francisco fonts** (licensed "solely for creating mock-ups" for Apple platforms; may not be embedded in other products) |
| **Inter** (SIL OFL 1.1) | **SF Symbols** |
| **Lucide** (ISC), **Phosphor / Tabler / Ionicons** (MIT) | Apple's sounds, artwork and logos |
| An original accent colour and original sounds | The names "iPod", "Apple Music", "Cover Flow", "Click Wheel" as feature names; pixel-for-pixel copies of Apple screens; an on-screen click wheel (Apple holds trademarks on the iPod shape and click wheel) |

If DACOS is ever published, the likelier exposure is redistributing TempoTec's and HiBy's proprietary kernel modules and firmware, followed by Slint's GPLv3 obligation.

---

### 10.8 The pull-down panel

Quick controls live on a panel that is pulled down from the top edge of any screen, as on a phone. As built on the Mac (2026-12-19), with Bluetooth as its first control:

- **Opening:** a finger going down from the top 32 px (the status bar and a little under it) takes hold of the panel after 10 px. Lower on the screen a swipe down keeps its other meanings (scrolling a list, leaving Now Playing).
- **Motion:** the panel is bound to the finger (`pull.rs`). 160 px of finger is the whole way; the screen under it frosts over in the first third, then the content comes down the last 50 px or so onto the glass, fading in (`compositor::glass_panel`), so that the two screens' text is never read through each other. Past its place it gives by a quarter of the finger's way. Let go, it goes to the end it would reach by carrying on for 150 ms at the finger's speed (down if that is at least 40% of the way), on a spring that is worked out in 4 ms steps so that it is the same at any frame rate, and is at rest within the 320 ms of every other transition. A finger going up on the panel takes it back the same way.
- **What is drawn when:** the panel's page goes on the stack as soon as the finger has hold of it, so it is really there under the finger; a pull that is called off is simply Back. While it comes down, the screen under it is a picture from when the pull began; while it goes up, the panel is the picture and the screen under it is live.
- **It is a page on the navigation stack**, so Back, a long press of Play and the button focus work as on any page. Also closed by its handle at the bottom (a tap, or a swipe up from it), and by a swipe up on it (on its list only while that is too short to scroll).
- **What is on it** (the owner's wish, 2026-12-19: like iOS's Control Center): a card with four buttons, and under it two bars lying on their sides, as wide as the panel and 28 px thick (they stood beside it at first; moved the same day at the owner's wish). The room beside the card is kept for a second card of four. Nothing else: the list of Bluetooth devices that was under them went the same day, when the owner had used it.
  - **The buttons** are 48 px squares of glass with round corners (14 px; they were circles at first) and an icon, filled with a colour while what they stand for is on: Bluetooth, play and pause, Wi-Fi, and the way to Settings. (The play mode, first in Wi-Fi's place, is on Now Playing and the mini player.) Each does something DACOS has; none is there for show.
  - **The bars** are the brightness and the volume, filled with white from the left. Each goes by as much as the finger on it does sideways (192 px are the whole of it), from where it is. It does not jump to the finger, and a tap does nothing: a volume that did could be a loud surprise. Rust follows the finger, not Slint. Once a bar has followed a finger it is the bar's until it is lifted and never pulls the panel; a finger that goes straight up from a bar does.
  - **The brightness** is a level of 0 to 100 in the interface; whoever owns the light follows it. On the player that is a strength of 12 to 101 (5 until 2026-12-22, which looked like a screen that had not come on; only Always-On Song goes that low now), by the square of the level, because the eye tells dim lights apart better than bright ones. No level is dark: there would be no seeing the way back.
  - **The keys** do on the panel what they do everywhere: the songs, play and pause, the volume, and a held Play goes back.
- **Bluetooth and Wi-Fi on the panel are for quick use** (the owner's wish, 2026-12-19): a tap on the round button switches the radio, and holding it for 0.45 s opens its page, as on iOS. The switch shows what was asked for from the same frame on, and the radio follows: the radio threads count the requests to switch, take only the last of several, and say when it has come to something. Until then the interface's side shows the wish (`show_wanted`); if the radio gives up, the switch goes back. Rust times the finger (`sync_pressing`); once the page has come, lifting the finger is no tap, and a finger that strays 10 px is not holding. There are no devices and no list on the panel. The status bar carries a small Bluetooth mark while the radio is on.
- **One page, however it is reached.** The Bluetooth and Wi-Fi pages belong to Settings; the panel's buttons, held, are a short cut to them. Any later control follows the same rule: the panel has the quick part, holding it opens the page in Settings, and nothing is written twice.
  - **In the model** every page made of rows, the panel included, is a `ListPage`. A row that appears in more than one place (the switch, the way in, a device) is made by one function. Pages that show the radio are made from its state and are never on the stack twice.
  - **In the renderer** one component, `RowList`, draws the rows of all of them, from one model of the rows near the screen. Only the screen that is showing exists.
- **The Bluetooth pages** are ordinary list pages pushed over Settings or the panel, sideways, so Back and a swipe right lead back to where they were opened from. They are made from the radio's state and made again when it changes, with the focus and the scroll position kept.
  - **Bluetooth:** a switch row; the devices to connect to, the connected one first, then those remembered, each with its state under its name (a tap connects, another lets go); "Searching…" while the radio looks and "Search Again" after; "Known Devices".
  - **Known Devices:** everything the radio remembers, with the radio on or off.
  - **One device:** its status, kind (from the class it announces) and address; Connect or Disconnect while the radio is on; "Forget This Device", in red, which drops it at one tap and returns to the list.
- **List rows** gained three things for this, which other settings pages will use: a value at the right end, a switch, and a tone (accent for something to do, red for something that cannot be undone, grey for nothing to choose).
- **To come:** what is playing, a way to open it with a button.

### 10.9 The start-up film

While DACOS starts, the panel shows its logo being drawn: the owner's flower of six looped petals (`crates/dacos-ui/ui/logo.svg`). As built on the Mac (2026-12-19):

- **The picture:** the logo's own colours and opacities on a near-black ground (`#0D0D12`), scaled to about 174 by 212 px with its hub at (120, 165). The strokes are three quarters of the drawing's width (5.7 and 4.7 px): at full width the owner found them a little heavy. The hub and the six tip dots are always there; only the petals move.
- **The loop** is the owner's web loader, timing for timing: a petal is drawn along its length in 260 ms with an ease-in-out curve, the next starts 52 ms after it ends, and as it starts the one before fades over 180 ms. After the sixth: its fade, a 200 ms rest, and round again (2,252 ms).
- **The ending** is DACOS's own. When the host calls `Boot::finish`, the petal being drawn is finished (and at least one whole round of six has been shown), then the other five are drawn in 70 ms apart and the whole logo is held for 500 ms. So the film lasts as long as the start takes, and never less than 2.9 s. Home then shows through the logo over 320 ms (`Ui::appear_from`, `compositor::dissolve`).
- **It does not use Slint,** because it has to run before the interface exists: the library is read and the interface built while it plays. `Boot::new` turns each petal once into a list of the pixels its stroke covers, each with its coverage and how far along the stroke the pen is when it first reaches that pixel (a round pen walked along the curve every half pixel). A frame is then: fill the ground, and for each petal on show mix in the pixels the pen has reached, in whole-number arithmetic. Nothing is drawn when nothing changed (the rest, the hold).
- **On the player** `dacos run` opens the panel first and plays the film from a second thread while the main thread scans the card, builds the mixes and makes the interface; two flags tell the film "ready" or "give up". How the film and the scan share the one processor is not yet measured.
- **To come:** playing it when the player is switched on (stage 5, when DACOS is what the player starts into), and a matching picture when it is switched off.

### 10.10 Glass

The look is iOS's: surfaces that seem to be glass, over something soft. The player has no GPU, so nothing is blurred while anything moves. As built on the Mac (2026-12-19; timed on the player off-screen), in `glass.rs`:

- **Frosted glass** (the pull-down panel): the screen is averaged down to 60 by 80 points, box-blurred three times (close to a Gaussian of 18 px), its colours deepened and darkened, and enlarged smoothly to the panel's size. About 25 times less work than blurring the screen itself.
- **Dither:** every one of these pictures is worked out in 12 bits a colour and dithered (4 by 4) to the panel's 16 bits. Without it dark, slow gradients show as steps.
- **Cards** (the panel's card of buttons, its round buttons and its bars) are painted into the same picture, with round corners, light from above and a bright rim. Drawn by the toolkit instead, a see-through gradient is rounded twice in 16 bits and shows as green and grey bands.
- **The glow** behind Now Playing is made the same way from the album's colour, one colour sinking to near black, with the art's shadow in it. The glass of the two skip blocks and of the play mode's block is laid on it last (`glass::lay`), whatever the picture was made from. An album with a cover has its own blurred picture there instead (`art.rs`).
- **Slint gets each picture as an image** and draws text and icons on it, so only what changes is redrawn. They exist only while they are needed: about 0.6 MB while the panel is down, 0.3 MB for each song Now Playing is ready for (the one that plays, and with the screen open the next and the previous).
- **Screens that are left stay laid out,** hidden: two lists (a page and the one under it), the mini player and Now Playing. Laying out text is most of the work of drawing a new screen, and Slint forgets it when a screen is taken down. A hidden screen is skipped in one step when a frame is drawn.
- **A frame has 16.8 ms,** what the panel takes for a picture, and it is drawn while the one before it is being sent. One that takes longer leaves a gap in the motion. So nothing is made in the middle of a motion. What a motion needs is made before it, in steps; if it is not ready the motion waits, for 120 ms at the most, and then begins at its beginning.
- **Everything else** (focus bar, pressed rows, mini player, covers) is drawn by Slint: an opaque or nearly opaque gradient from light to dark and a one-pixel rim.
- **Rules:** lists stay on plain black, where glass would have nothing behind it. White text must stay readable on the glass over a fully white screen (a test holds its brightness down). Whole-number arithmetic only, so the player and the Mac draw the same pixels.

## 11. Input and button mapping

**The keys are the music's, and the lists are the finger's** (the owner, 2026-12-23: "make it so it doesnt move in lists its purely for songs"). A key means the same on every screen, so it can be pressed without looking. Until then Previous and Next moved a focus bar in lists and Play chose, because a reviewer had found the V1's touchscreen too small to enjoy; the owner uses it by touch. All input is reduced to a small vocabulary: back, play/pause, next, previous, seek, volume ±. The vocabulary still has up, down and select, with the focus bar, but no key has them: tests, demos and measurements go through lists by them (`input::walk`).

**What the keys do**

| Key | On every screen | With the screen off |
|---|---|---|
| Volume Up / Down | Volume | Same |
| Previous / Next | Previous / next track; hold = seek, 10 s at a time, and the song goes there when the key is let go | Same |
| Play | Play / pause | Same |
| Play (twice) | Two presses; or likes the song, or shuffles (Settings, Double Press) | Same |
| Play (long press) | Back a page | Nothing |
| Power (short) | Screen off + touch locked; buttons stay live | Same |
| Power (long) | Power menu | Power menu |

Settings, Screen-Off Buttons (2026-12-24), can leave fewer of them with the screen off: only the volume, or none but Power (`DarkButtons::lets`, asked in `Ui::button` before anything else, so that such a press does not count as somebody being there). Letting go of a held key always counts.

Settings, Double Press (2026-12-24), gives Play pressed twice a meaning of its own (`DoublePress`). Only then a single press waits, 350 ms from when the key was let go (`App::key`, `App::play_is_due`); another key ends the wait, and the press before it is done first. It likes and never takes a like back, since it is meant for a pocket.

- **A place in the song** (2026-12-21; the look is the owner's choice of four, "two times above"). The finger chooses, and the song goes there when it is lifted: what plays is never cut to pieces on the way, and Bluetooth, which answers late, is asked once. Put down near the place the finger holds it where it is; elsewhere on the bar the place comes to it. From then on the finger is the bar's until it is lifted, wherever it goes: no swipe counts. The last two seconds cannot be chosen, and the song does not end while it is held. A skip key held chooses in the same way.
- **Shuffle and loop are one button** (the owner's choice, 2026-12-19): in order → shuffle → loop → loop one. One button cannot have shuffle and loop on together, so shuffle does not end: when every song has played it mixes them again. Cycling past a mode changes only what comes next, never the song that is on. It is a touch button only; no key has it, but Play pressed twice can turn shuffle on and off.
- **Like and hide** (2026-12-20, the owner's choice of three layouts: "heart by the title"). A heart beside the play mode's block on Now Playing likes the song that is on, or takes the like back; the title's room is 30 px narrower for it, and a long title scrolls as before. A finger held on the heart for 450 ms, or on a song in any list, opens a page of the song's own, as the Bluetooth device's page is one: Like or Unlike, Not for This Mix (only for a song of the mix it plays from or is listed in), Hide or Show This Song, and Hide or Show the artist. **Kind of Music** (2026-12-24) on that page says what a song is, against what DACOS made of it: the sixteen kinds by name, with Automatic at the top, and then Only This Song or All by This Artist. The page shows what was said, and the day's mixes are made again within a second or so (engine doc §2.4). Held on an artist in Artists, the page has the artist's two lines only. Choosing one says it and goes back. A held press is timed by the renderer, as the panel's switches are (`Ui::sync_pressing`), and lifting the finger after it is no tap. No key has any of it, but Play pressed twice can like the song.
- **What a hide does** (the owner's choice, 2026-12-20: "stay, greyed out"). A hidden song, or every song of a hidden artist, stays in the library lists, greyed (`Tone::Muted`), and still plays when it is chosen. It never comes up by itself: a queue made from a list leaves it out, and one that already has it passes it when it comes, forward, or back after Previous. A song hidden while it plays is left at once for the next; so is a song said to be not for the mix it plays from, which is greyed in that mix and left out of it, and nowhere else. The model keeps all of it in `Taste` (`taste.rs`), made at the start from the log.
- **In the log** each is one record, written and pushed to the card at once by the real player (`Player::tell`, `playlog::feedback_for`). A hidden artist is named by the song it was hidden from: artists have no lasting numbers, since theirs change whenever the library gains or loses one. A song not for a mix counts in the interface for today's mixes only: tomorrow the slot may hold another mix; the recommender keeps it out of that cluster's mix for 90 days.
- **Liked Songs** (2026-12-21) is a row on Home, first in the library, from the first like on. It lists the songs liked, the newest first, and plays them as a queue in that order. It is a live page (`Live::Liked`), made again from `Taste` whenever a like changes, wherever it is on the stack; the focus stays on the song it was on.
- **The queue** (2026-12-21) is a list like any other, opened from an icon at the top right of Now Playing, which has the right half of the screen's top as its touch area. It lists the order of playing, not the list the queue came from, with the song that is on at the top of the screen and those before it above. Choosing a song goes to it and back to Now Playing; nothing is taken out by that, and the order stays. It is made again when the player's queue or order changes (`Player::queue_version`), not on every change of a live page: it can be the whole library.
- **The queue has two parts** (2026-12-22): **Up Next**, the songs put in by hand, and after it the rest of what was started. Up Next is played first, in its own order and each song once: one that was heard leaves the queue, and Previous puts the last one back. Shuffle and loop are for the rest only, and starting something else keeps Up Next, behind the song chosen. `Order` holds it as a block of places right after the one that is on, with its length, so that the page, the simulator's player and the playback thread agree without a second list. The page has headings for the two parts only when there is an Up Next.
- **Changing the queue:** a swipe right on a song, or Add to Queue on the page of a held song or album, puts it at the end of Up Next, and Play Next at its head; a swipe left in the queue, or Remove from Queue, takes it out; each row has a handle to carry it by, also from one part to the other; Clear empties Up Next. A change is an `Edit` in places of the order of playing, which is what the listener sees; `Order::rearrange` works out from it the new queue and the new order, in one place for the page, the simulator's player and the real one. The playback thread gets the new queue with where each song was before (`Request::Edit`), so it finds the song that is on by itself, also if it went on to the next one meanwhile, and nothing is stopped or opened again. Shuffled, a move changes the order alone. No key opens or changes the queue: a held Play is the way back.
- **A swipe right has two meanings on a list** (2026-12-22, the owner's choice). From the left edge, 36 px, it goes back, over any row. Further in, on a song, it takes the row along and puts the song into Up Next if it is let go of past 72 px; where there is no song it still goes back. On the mini player it is neither: there it is the previous track, from the left edge too. The edge is as wide as it is because 86% of the 180 swipes to the right in the player's logs began within it.
- One screen type, a drill-down list with a title bar, does most of the work. Scroll positions are remembered per level. A Now Playing row is reachable from everywhere.
- Press-type detection (short, long, double, repeat) happens in software; there is no co-processor.
- The shell keeps the input device open at all times and swaps the mislabelled skip key codes in one place ([Hardware §5](hardware.md#5-quirks-that-shape-the-design)).
- **Remapping survives from v0.1:** bindings live in `/data/config/buttons.toml` and map button × press type × context to an action from one Rust enum in `dacos-ipc`. Invalid bindings are rejected at load and defaults are used.

```toml
# context: list | now_playing | screen_off | any
[[binding]]
button = "play"
press = "long"
context = "now_playing"
action = "library.like_current"

[[binding]]
button = "next"
press = "double"
context = "screen_off"
action = "mixes.play_next"
```

---

## 12. Power

Stock firmware measured 12.5 h (3.5 mm) and 10 h (4.4 mm) from the 1400 mAh cell. **The goal is to match stock**, not the v0.1 target of 24 h.

| State | What happens |
|---|---|
| Interactive | Backlight on, frame loop runs only while something moves |
| Playing, screen off | Backlight and frame loop off; `audiod` decodes in bursts with large ALSA periods |
| Paused, idle | Suspend-to-RAM after N minutes, if it proves reliable under a custom userspace (untested on the V1). On the sibling R1 with a mainline kernel, suspend drew 14 mA vs 78 mA idle and woke in 0.65 s. Wake sources are Power and one skip key only. |
| Off | Power menu / critical battery |

- **DACOS compares its own program with the card** (2026-12-22), because the player can read a page wrong and keeps it for as long as the program runs ([hardware.md](hardware.md)). Only what is in memory is compared, every 15 minutes. If it is wrong, DACOS starts itself again in its own place (`exec`, by way of a shell that empties the system's memory of files), when the screen is off and nothing goes on; the interface decides when (`Ending::Again`), as it does for the player's going off.
- **The screen goes off by itself** (2026-12-20) after a time chosen in Settings → Display, 30 s unless changed, and is dimmed to a third of its light for the last 5 s, but not below the least a screen in use has. The model counts the time (`App::tick`, `App::touched`); the loop that owns the light follows `dimmed` and `screen_on`.
- **The song can stay on that dark screen** (2026-12-20, `App::staying_song`, `Ui::sync_dark`; Settings → Display → Always-On Song, off at first). To everything but the panel the screen is off: touch is ignored but for the right edge (below), the keys are the transport, and they are looked at every 20 ms. One picture is drawn a song, with the cover, title, artist and battery as they are then, and one more when the cable goes in or out. The cover is waited for, 0.4 s at most; if it takes longer the song is drawn without, and once more when it has come. Behind them are up to four colours found in the cover (`art::palette_of`: the strong ones, its greys only if it has no others), made stronger but no lighter than white text can be read on, and run into each other (`glass::colours`); on this panel a coloured ground takes no more power than a black one. The panel keeps its picture without being sent it for as long as it shows (it gets it four times in a row, as after waking, since nothing follows that would put right one that did not arrive), so the light, at its lowest unless the owner made it brighter, is nearly the whole cost. A finger going up or down on the right 36 pixels takes that light along (`Ui::touch_song`, `App::song_light`; 2026-12-21): 200 pixels are the whole range, counted from where it has gone 10 pixels and more up or down than across, so that a tap or a finger passing over changes nothing. Only the light's file is written, no picture; the line drawn there is part of the song's one picture and does not show the level. The level is written to the card when the finger lifts. Put out with Power, the screen keeps the song just as when it went off by itself (the owner, 2026-12-20); paused for 3 s, which no change of songs takes, it goes dark. Turned on again, the picture that the way from the song ends with is sent four times too, and time that DACOS was held up before it saw the press is not counted, so that the way is always gone (2026-12-23).
- **Waking from the song** (2026-12-20, `Motion::Wake`, `compositor::wake`, `Ui::waking`): the panel is awake and lit already, so Power starts a motion of 450 ms (`WAKE_MS`) instead of switching. The loop that owns the light takes it from the song's level to the one that is set, along the same curve as the picture. The song's screen dissolves into the one it covered; if that is Now Playing both go up by the 15 pixels between the two places of the cover, so that the cover is one thing that moves. The song's texts fade into its own ground first (`song_ground`, kept while it shows), so that two titles are not read through each other. Switching the screen either way ends whatever motion was under way. A screen that was dark altogether still gets its light after its first picture.
- **Where the listener was** (2026-12-20) is one small text file on the card, `.dacos/last`: queue, place in it, position, order, how many songs of it are Up Next, mode, volume (`last.rs`). A thread of its own writes it to `last.tmp`, has it brought onto the card, and renames it; at the start the first of the two that is whole is read. The playback thread takes it up as `Request::Resume`: paused, nothing opened until Play.
- **Off and restart** are a page of the model like any other (`Page::Power`), over the blurred screen. What is chosen is only noted (`App::ending`); the loop sees it, ends, and the last thing the program does is to ask `init` with `poweroff` or `reboot` (`power.rs`). `init` ends the other programs and unmounts the card. The screen is left dark, where any other end gives back what was on it.

- Radios off unless needed (§9). The daily recommender job takes seconds, so it may run on battery; the on-player DSP fallback for un-analysed tracks runs only while charging.
- **Charge limit** (2026-12-24, `charging.rs` in `dacos-ui-model`, `charger.rs` in `dacos`; not on the player yet). At every reading of the battery the interface decides whether it may charge: held from 80% and let go at 75%. Smart also lets it fill in the 150 minutes before the listener's next usual time, worked out from the listening log alone; nothing more is recorded for it. Whatever is unknown (fewer than seven days, no clock) means 80%. The charger is let go whenever DACOS ends, so a player that is off always charges.
- Measure against stock early. An idle frame loop and large audio periods are the two biggest levers DACOS controls.

---

## 13. Storage, boot and updates

| Where | Filesystem | Holds |
|---|---|---|
| `rootfs` (45 MiB) | squashfs, read-only (XZ + stripped; Sonix gets its image to about 20 MB) | Stages 3–4: the stock system + the microSD hook. Stage 5 onward: DACOS's own system |
| `userdata` (45 MiB) | UBIFS | `/data/config/*.toml`, a periodic **backup of the event log**, Wi-Fi/BT credentials |
| microSD | exFAT / FAT32 | Music; `/.dacos/` with the library database, art cache, recommender sidecars, today's mixes (`today.tsv`), discovery pool, the live event log and the DACOS binary itself (stages 3–4) |

- **Why the event log is backed up:** it is the one dataset that cannot be regenerated.
- **Boot (stages 3–4):** U-Boot → stock kernel → BusyBox init → stock module scripts → hook → `dacos` from the card. Fallback to the stock player if DACOS exits within 15 s. Worked out in [start-from-card-plan.md](start-from-card-plan.md).
- **Boot (stage 5 onward):** U-Boot → stock kernel → `dacos init` → load vendor modules → `audiod` → `shell`.
- **Updates of DACOS itself** (partly built, [update-plan.md](update-plan.md)): the program on the card is replaced over Wi-Fi by a signed one, on trial until it has shown that it works, with the version before kept beside it. No flash. A thread in `dacos-net` looks, downloads and checks, behind the music; the interface asks it for things and shows its state, as with the two radios.
- **Updates of the system:** an unsigned `v1.upt` on the card, applied by the stock recovery OS. No A/B slots of our own; the stock recovery pair is the rescue slot. There is no verified boot and DACOS cannot add one without touching the bootloader.
- **Boot time:** unmeasured. On the sibling R1 with a mainline kernel, userspace is reachable 7–11 s after reset.

### 13.1 How the card is laid out

```text
Artists/
  <album artist>/
    <album>/
      01 - <title>.flac       the only copy of the song
      cover.jpg               the album's picture: a baseline JPEG
.dacos/                       DACOS's own; hidden, and never holds music
  library.tsv                 every song: its id, its tags, and where its file is
  events.log                  what was played (the one file here that cannot be made again)
  today.tsv                   today's mixes: lists of song ids
  covers/                     small copies of the covers, made by DACOS
  model                       the network DACOS listens to songs with, if there is one
  sounds                      how each song sounds, 128 numbers, made with it
  adventurousness             how new the mixes are to be, as chosen in Settings; Balanced without it
  downloads, incoming/        songs to be downloaded, and those not complete yet
  added.tsv                   where added songs came from, and what their tags lack
```

- **One song, one file.** A mix is a list of ids. An id leads through `library.tsv` to the one file, so a mix takes a few bytes, the same song can be in several, and a file that is renamed or moved keeps its id, its history and its place in the mixes. Nothing ever copies music into a folder for a mix or a playlist. Playlists, when they come (FR-LIB-7), are lists too.
- **Folders follow the album artist,** not each song's artists, so an album with guests or by several artists stays in one piece.
- **What is shown comes from the tags,** not from the names of files and folders. Music laid out in any other way works too; this is the layout to aim for. A picture in a folder that holds several albums is not used.
- **Everything in `.dacos/` except `events.log` and the ids in `library.tsv` can be deleted** and is made again. (`added.tsv`, where there is one, cannot be made again either: songs whose own tags lack a name would lose it.) Without `library.tsv` the songs get new ids, and the log no longer says what was played.
- Names leave out the characters exFAT does not allow (`" * / : < > ? \ |`), with `-` in their place.

---

## 14. Workspace layout

Stage 1 turned the repository into a Cargo workspace. `dacos` (an applet stub), `dacos-events`, `dacos-rec`, `dacos-ui-model`, `dacos-ui`, `dacos-sim`, `dacos-library` (the library index and the folder scanner so far), `dacos-daily` (the daily job, the saved mixes and the catalogue the screens list) and `dacos-sync` (scan, history import, replay, report and mixes so far) exist; the other crates below are planned:

```
DACOS/
├── Cargo.toml                # [workspace]
├── crates/
│   ├── dacos/                # the multi-call binary: audiod | shell | rec | init (planned); selftest, fbdemo, play and run (exist)
│   ├── dacos-ipc/            # message schema + socket transport + Action enum
│   ├── dacos-audio/          # exists as a first cut: decoding, a one-thread playback loop, DAC volume, ALSA output (planned: reader / decoder / output threads, gapless)
│   ├── dacos-events/         # the 16-byte event log format: write + scan (shared by player and Mac)
│   ├── dacos-rec/            # recommender: pure Rust, no OS dependencies (runs on player and Mac)
│   ├── dacos-listen/         # how a song sounds: a small neural network that runs on the player
│   ├── dacos-library/        # library index with stable ids, folder scanner, tag reading, copies of a song recognised (SQLite browsing and art cache planned)
│   ├── dacos-daily/          # the daily job: index + event log → today's named mixes, saved between runs; catalogue for the UI
│   ├── dacos-ui-model/       # renderer-agnostic view models
│   ├── dacos-ui/             # Slint screens, off-screen renderer, slide compositor, golden-image tests
│   ├── dacos-fb/             # device host: fbdev + evdev (planned)
│   ├── dacos-sim/            # macOS simulator at 240×320
│   ├── dacos-net/            # wpa_supplicant control, time sync, HTTP
│   ├── dacos-bt/             # BlueZ / BlueALSA control over D-Bus
│   ├── dacos-fetch/          # adding music: the queue, checks, naming, covers; Telegram (exist)
│   └── dacos-sync/           # Mac companion CLI: scan | library-from-history | import | replay | report | mixes (analyze, discover planned)
├── .cargo/config.toml        # names the linker for the player's target; nothing else
├── os/                       # build-mips.sh, toolchain/, upt/ (unpack and pack .upt firmware) and backup/ (dump every partition over ADB) exist; microSD hook and rootfs build (planned)
├── vendor/                   # grammers-crypto, a changed copy: faster decryption (its DACOS.md)
├── docs/
├── reports/ · research_notes/
```

---

## 15. Crate choices

| Need | Crate | Notes |
|---|---|---|
| Decode FLAC / ALAC / WAV / AIFF / MP3 / AAC / Vorbis | `symphonia` | Pure Rust; unbenchmarked on MIPS; behind a trait |
| ALSA output | `alsa` | Bindings to alsa-lib |
| Tags | `lofty` | |
| Database + search | `rusqlite` (bundled SQLite, FTS5) | Text and browsing only. **Numeric recommender tables are flat files**, not SQLite rows |
| UI | `slint` (software renderer) | Fallback: LVGL 9 via FFI |
| Fonts outside Slint | `fontdue` | Glyph cache for non-Latin rows |
| Images | `jpeg-decoder` and `png` + our own scale / blur / dither | `jpeg-decoder` decodes at a fraction of the size; `image` would hold a whole picture in memory |
| Input | raw evdev (`evdev` crate or direct reads) | |
| IPC / config encoding | `serde`, `postcard`, `toml` | |
| Atomics | `portable-atomic` | No 64-bit atomics on MIPS32 |
| D-Bus | none: `dacos-bt`'s own client | BlueZ boundary only; `zbus` was planned and dropped for its size (§9) |
| HTTP + TLS | `ureq` + `rustls` (`ring`) | Player-side use is late and unconfirmed on MIPS |
| Telegram's protocol | `grammers-mtproto`, `-crypto`, `-tl-types` | Chosen; ran on the player in spike S9; not audited. `-crypto` is a copy in `vendor/`, for a faster decryption. The crates above them need `tokio`, so the client is our own ([add-music-plan.md §8](add-music-plan.md#8-how-it-is-built)) |
| Time | `jiff` | |
| Logging | `log` + a RAM ring buffer | |
| **Companion only (macOS)** | `ort` (ONNX Runtime, Core ML provider), `rustfft`/`realfft`, `ebur128`, `ureq`, `rusqlite` | Runs Discogs-EffNet and the DSP features |

Dropped from v0.1: `gpui`, `tokio`, `tract-onnx` on the device, `bluer`, `ntpd-rs`, `ed25519-dalek` (the system's updates are unsigned; DACOS's own are checked with `ring`), `rusty-chromaprint` on the device.

---

## 16. Non-Rust components

| Component | Why it stays |
|---|---|
| Stock Linux 4.4.94 kernel + HiBy/Ingenic `.ko` modules | All hardware support; closed in part |
| U-Boot, recovery kernel and recovery OS | Never touched (§3) |
| BusyBox init and stock module scripts (until stage 5) | They already bring the hardware up |
| glibc | The Rust target's C library |
| alsa-lib, SQLite | Mature and small |
| BlueZ, BlueALSA, libldac, libfreeaptx, SBC | No Rust A2DP stack exists |
| `wpa_supplicant`, `cywdhd`, Broadcom firmware blobs | Wi-Fi |
| ONNX Runtime (Mac only) | Neural inference in the companion |
| LVGL (only if the fallback is triggered) | UI engine |

---

## 17. Testing

| What | How |
|---|---|
| Pure logic (`dacos-rec`, `dacos-events`, `dacos-ipc`, compositor blits) | `cargo test` on the Mac; property tests for the mix rules; the same tests cross-compiled and run on the device, because the MIPS backend is unmaintained |
| Recommender | Offline replay and reports on the Mac with the same `dacos-rec` crate ([Recommendations §7](recommendation-engine.md#7-evaluation)) |
| UI | `dacos-sim` golden-image tests (exact, because the renderer is deterministic software) |
| Bit-perfect output | Play test FLACs (noise, 16/24-bit, every accepted rate) and compare a digital capture where one is available; otherwise verify `hw_params` and that no conversion layer is in the path |
| Stability | 24 h soak: playback + library scan + UI. Zero underruns, flat memory use |
| Power | Battery run-down against the stock firmware on the same unit and files |
| Device facts | Stage 0 checklist in [Hardware §7](hardware.md#7-unknowns-to-resolve-on-the-unit) |

---

## 18. Security and privacy

- No listening network ports. Radios off by default.
- No telemetry. Listening history lives in the event log on the card and its backup in `userdata`.
- What discovery sends, and in which mode, is in [Recommendations §5.5](recommendation-engine.md#55-privacy).
- The system's updates are unsigned and the device has no verified boot; physical access to the card is full control. Acceptable for a personal device, and stated plainly.
- What is done on the keyboard is left out of the log of a run: where a finger went there is what it typed. (The first run with Wi-Fi did log it; the log was wiped the same evening.)
- A Wi-Fi password goes from the keyboard to `wpa_supplicant`, which keeps it in its own file in the player's memory (`/data/wpa_supplicant.conf`, shared with the stock player), in plain text as it always does. It is not on the memory card and not in any log.
- The ListenBrainz token lives on the Mac by default; if on-device refresh is enabled it is stored in `userdata` with tight permissions.
- Plays the card could not take wait in the player's own memory (`/usr/data/dacos/plays-after-<n>`, n being the records in the log they follow) and go from there to the card's log.
- A sign-in to Telegram is kept in the player's own memory (`/usr/data/dacos/telegram`), never on the card, because it opens the listener's whole account. It is ended from the player or from the phone. Names of chats and songs stay out of the log of a run. DACOS's own ID there is put in when a release is built and is not in the repository.

---

## Sources

- Device and firmware: [multitool firmware notes](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md) · [multitool recovery notes](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/recovery.md) · [multiboot](https://github.com/SunKun1145/tempotec-v1-multiboot) · [Sonix](https://github.com/mr-f0xx/sonix-player-tempotec-v1) · [ADB guide](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/ACCESSING_ADB.md)
- Sibling device measurements: [hiby-r1-linux device notes](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md) · [kernel notes](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md) · [R1 BlueALSA project](https://github.com/bidhata/hiby-r1-rockbox-bt)
- Rust: [platform support](https://doc.rust-lang.org/nightly/rustc/platform-support.html) · [`ring` on mipsel](https://github.com/briansmith/ring/issues/1866)
- Audio: [Symphonia benchmarks](https://github.com/pdeljanov/Symphonia/blob/master/BENCHMARKS.md) · [UAC2 feedback endpoint patch](https://lore.kernel.org/r/20210430142625.357152-1-jbrunet@baylibre.com) · [bluez-alsa](https://github.com/Arkq/bluez-alsa) · [libfreeaptx](https://github.com/iamthehorker/libfreeaptx/)
- UI: [Zed Linux docs (GPUI needs a GPU)](https://zed.dev/docs/linux) · [Slint renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/) · [Slint on microcontrollers](https://slint.dev/blog/porting-slint-to-microcontrollers) · [Slint licence FAQ](https://raw.githubusercontent.com/slint-ui/slint/HEAD/FAQ.md) · [LVGL fbdev driver](https://docs.lvgl.io/9.3/details/integration/driver/display/fbdev.html) · [Tangara firmware](https://codeberg.org/tjk/tangara-fw)
- Apple guidance and licences: [HIG typography](https://developer.apple.com/design/human-interface-guidelines/typography.md) · [HIG accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility.md) · [Apple fonts licence](https://developer.apple.com/fonts/) · [Inter](https://github.com/rsms/inter) · [Lucide licence](https://lucide.dev/license)
- Full research report with all citations: [reports/DACOS on TempoTec V1.md](../reports/DACOS%20on%20TempoTec%20V1.md)
