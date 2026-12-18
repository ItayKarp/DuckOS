# Apple-style UI stack for DACOS on the TempoTec V1 / V1-A (GPU-less Ingenic X1000, 240x320 touch LCD)

Research date: 18 December 2026. Scope: UI toolkit, rendering techniques, design language, fonts/icons, legal limits, developer workflow. Hardware bring-up, kernel and audio are out of scope (other researchers).

Conventions used below: "Cited Findings" are statements taken from a fetched source. "Inferences" are my own reasoning or arithmetic on top of those. "Gaps" lists what I could not source in this session, including a few items of background knowledge that I believe are right but did not verify — treat those as unverified.

---

## 1. Which Rust UI toolkits can run on a bare Linux framebuffer with a pure software renderer? (and is GPUI really out?)

### Takeaway
Slint's software renderer is the only Rust-native toolkit found that is explicitly designed for GPU-less, RAM-starved targets (line-by-line and partial rendering, native RGB565, runs under `no_std`, winit and LinuxKMS/fbdev), and its GPLv3 option covers a hobby embedded project at no cost. Its two real weaknesses for DACOS are documented limitations — no rotation/scaling and text "limited to western scripts" — and the fact that nobody has published a MIPS32/X1000 result. LVGL (C, MIT) is the proven fallback; GPUI is not feasible.

### Cited Findings

**GPUI**
- Zed's Linux docs state "Zed requires a GPU to run effectively" and that it uses Vulkan to talk to the GPU; if no Vulkan-compatible GPU is found it fails to open a window with `NoSupportedDeviceFound`. The page lists no software-rendering path. — [Zed docs: Linux](https://zed.dev/docs/linux)
- A GPUI commit added detection of "fake" CPU-emulated GPUs such as llvmpipe, i.e. software Vulkan is treated as an abnormal condition, not a supported target. — [GPUI commit "linux: Better GPU debugging"](https://git.secluded.site/zed/commit/bdf1d4edea065cb2a82f8bdcb415a68de537e6d4)

**Slint (current crate version on docs.rs: 1.19.1)**
- The software renderer "Runs anywhere, highly portable, and lightweight", is "Suitable for Microcontrollers", supports partial rendering and line-by-line rendering, and is "Available in `no_std` environments as well as in the Winit backend and LinuxKMS backend". — [Slint docs: Backends and Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)
- Documented software-renderer limitations (complete list on the page): "No support for rotations or scaling"; no `inner-shadow-*`; no text stroking in bitmap/embedded fonts; no `Path` elements with line-by-line rendering (only when rendering into a buffer); "Text rendering currently limited to western scripts"; `Path` in `no_std` needs the `software-renderer-path` feature. — [Slint docs: Backends and Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)
- The public Rust API `slint::platform::software_renderer` exposes `SoftwareRenderer`, `MinimalSoftwareWindow` ("bare-bones window adapter that only supports software rendering"), `Rgb565Pixel` (native 5-6-5), `PhysicalRegion` (limits redraw to changed parts), `RepaintBufferType` (which parts of the buffer can be reused), `RenderingRotation`, and `LineBufferProvider` (line-by-line output). — [docs.rs: slint::platform::software_renderer](https://docs.rs/slint/latest/slint/platform/software_renderer/index.html)
- LinuxKMS backend: `SLINT_BACKEND=linuxkms-software` needs no GPU and uses DRM dumb buffers; "if DRM dumb buffers are unsupported, software rendering falls back to `/dev/fbX`", and `SLINT_BACKEND_LINUXFB=1` forces the legacy framebuffer. All renderers in this backend are labelled experimental. It handles touch/mouse/keyboard via libinput and supports `SLINT_KMS_ROTATION`. Its pkg-config dependencies include libseat, libinput, libudev, xkbcommon and "fontconfig (always needed for fonts)"; without libinput the app receives no input events. — [Slint docs: LinuxKMS backend](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backend_linuxkms/)
- Slint was ported to a Raspberry Pi Pico (RP2040, "Cortex-M0 class", 264 KB RAM, 2 MB flash) driving a 320x240 16-bit SPI display, using two one-line buffers instead of a framebuffer, with images and glyphs pre-rendered at compile time and embedded in the binary. — [Slint blog: Porting Slint to Microcontrollers](https://slint.dev/blog/porting-slint-to-microcontrollers)
- Slint 0.3 introduced the platform API, with a software renderer "that supports rendering into a whole frame buffer or rendering line by line for memory constrained devices". — [Slint blog: 0.3 released](https://slint.dev/blog/slint-0.3-released-with-platform-api-for-mcu)
- Partial rendering has had bugs: issue #5219 reports a background colour change not marking the full area dirty; a maintainer suggested a top-level background `Rectangle` as a workaround. — [slint-ui/slint issue #5219](https://www.Github.com/slint-ui/slint/issues/5219)
- Licence (unchanged through 1.16/1.17 licence files): `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`. — [Espressif component registry: Slint 1.17.0 licence](https://components.espressif.com/components/slint/slint/versions/1.17.0/license?language=en)
- The Royalty-free licence excludes embedded: "You are not permitted to use Slint within Embedded Systems"; it is "free for desktop, mobile, and web, as long as you show the Slint attribution". For embedded: "The Commercial license or the GPL are suitable". GPL route: "Open-source the whole product? Use the GPLv3. The product as a whole is then GPL: free, on any platform including embedded"; own MIT-licensed code is fine but "the work as a whole must be licensed under the GPL". — [Slint FAQ.md](https://raw.githubusercontent.com/slint-ui/slint/HEAD/FAQ.md)

**LVGL via Rust**
- The official `lvgl/lv_binding_rust` README still says "The bindings are still in development"; MIT; no releases listed on the repo page; examples run on an SDL2 desktop simulator; `no_std` by default; "basic animations" supported from Rust; drawing integrates through embedded-graphics. — [lvgl/lv_binding_rust](https://github.com/lvgl/lv_binding_rust)
- A competing binding (`oxivgl` 0.9.2, MIT/Apache-2.0) targets LVGL v9.5 and states the official binding has soundness gaps ("wrong lifetimes on widget constructors that allow dangling pointers", issue #166), a SIGSEGV on basic SDL init (issue #180), and is "stuck on LVGL v8 with no active maintenance" (issue #201). This is a competitor's characterisation, not independently verified. oxivgl itself supports ESP32/ESP32-S3 boards and Linux/macOS hosts through SDL2 (including a headless mode and screenshot capture), exposes `Anim`/`AnimTimeline`, keypad/encoder/pointer input, requires nightly Rust and is "not guaranteed to be API-stable". — [oxivgl README on docs.rs](https://docs.rs/crate/oxivgl/latest/source/README.md)
- Another route is `lv_bevy_ecs`, which depends on `lightvgl-sys` for raw unsafe bindings. — [lv_bevy_ecs on docs.rs](https://docs.rs/crate/lv_bevy_ecs/latest)
- LVGL ships a Linux framebuffer (fbdev) display driver. — [LVGL docs: Linux Framebuffer Driver](https://docs.lvgl.io/9.3/details/integration/driver/display/fbdev.html)
- LVGL's scrolling documentation has dedicated sections for "Scroll momentum", "Elastic scroll", "Snapping", "Scroll chain", "Scroll one" and "Scroll on focus" (section list only; body text could not be fetched). — [LVGL 9.2 docs: Scroll](https://lvgl.io/docs/open/9.2/overview/scroll)
- Tangara, a shipping open-hardware music player, builds its UI on LVGL scripted from Lua (see section 4). — [Codeberg: tangara-fw](https://codeberg.org/tjk/tangara-fw)

**egui**
- `egui_software_backend` 0.0.2 is "a CPU software render backend for egui"; it is an early release with optional rayon and softbuffer features; no benchmark numbers are published. — [docs.rs: egui_software_backend](https://docs.rs/egui_software_backend)

**Makepad**
- `makepad-widgets` Linux build dependencies are a GPU stack (libegl1-mesa-dev, libgl1-mesa-dev, libgles2-mesa-dev, libdrm-dev, libgbm-dev, mesa-vulkan-drivers); no software fallback is documented. — [lib.rs: makepad-widgets](https://lib.rs/crates/makepad-widgets)

**embedded-graphics**
- embedded-graphics has an official desktop simulator (SDL2 window, or headless image output with `default-features = false`), dual MIT/Apache-2.0. — [embedded-graphics/simulator](https://github.com/embedded-graphics/simulator)

**Rust on MIPS32**
- `mipsel-unknown-linux-musl` and `mipsel-unknown-linux-gnu` are Tier 3 targets: `std` is supported, but "Rust does not ship pre-compiled artifacts for this target". — [rustc target spec: mipsel_unknown_linux_musl.rs](https://doc.rust-lang.org/stable/nightly-rustc/src/rustc_target/spec/targets/mipsel_unknown_linux_musl.rs.html); [rustc book: mipsel-unknown-linux-gnu](https://doc.rust-lang.org/rustc/platform-support/mipsel-unknown-linux-gnu.html)

### Inferences
- **GPUI is infeasible, by construction rather than by degree.** The device has no GPU and no Vulkan driver, and GPUI has no CPU renderer; the only way to run it would be a software Vulkan implementation (llvmpipe/lavapipe) on a single 1 GHz MIPS core inside 32-64 MB, which GPUI itself flags as abnormal. Drop it.
- **Comparison matrix (my synthesis; cells marked * are unverified background knowledge, see Gaps):**

| Option | No-GPU fbdev | Memory class | MIPS32 | Animation | Text | Maturity for this job |
|---|---|---|---|---|---|---|
| **Slint software renderer** | Yes (LinuxKMS fbdev fallback, or custom Platform) | MCU-class (ran in 264 KB) | Pure Rust, should build; **no published MIPS result** | Declarative property animations with easing*; translation/opacity/clip only — **no scale/rotate** | Good AA; pre-rendered or runtime glyphs; **western scripts only** | High (commercially backed, v1.19) |
| **LVGL 9 via FFI** | Yes (official fbdev driver) | MCU-class | C, builds anywhere GCC does | Rich: anim paths, momentum + elastic scroll, software image zoom/rotate* | Good; bidi/Arabic shaping and CJK via fonts* | Very high in C; Rust bindings immature |
| **embedded-graphics + own widgets** | Yes (you write the fb blit) | Smallest | Pure Rust `no_std` | Whatever you write | Bitmap/mono fonts built-in; AA text needs fontdue etc. | Library mature; no widget/scroll/layout layer |
| **Roll-your-own compositor** (RGB565 layers + fontdue atlases) | Yes | Smallest, fully controlled | Pure Rust | Full control (best for Apple-feel tricks) | Your atlas + optional shaping crate | You own everything |
| **egui + software backend** | Possible | Unmeasured | Unknown | Immediate-mode; re-lays-out every frame | OK | Backend is v0.0.2 |
| **Iced (tiny-skia)** | Has a CPU renderer* | Desktop-class | Unknown | Limited | Good (cosmic-text)* | Not aimed at embedded |
| **Makepad** | No (GL stack) | — | — | — | — | Not applicable |
| **GPUI** | No | — | — | — | — | Not applicable |

- **Avoid Slint's stock LinuxKMS backend on this device; write a custom Slint `Platform`.** The stock backend drags in libinput, libudev, xkbcommon, libseat and fontconfig — a lot of cross-compiled C for a tiny musl rootfs — and is labelled experimental. A custom platform is small: `mmap` `/dev/fb0`, hand Slint a `&mut [Rgb565Pixel]` via `SoftwareRenderer::render`, read `/dev/input/event*` (touch + keys) with raw evdev, and translate keys to Slint key/focus events. This removes every C dependency and gives DACOS ownership of the buffer, which is what makes the cheap "snapshot" transitions in section 3 possible.
- **GPLv3 is a non-issue for private use and a manageable one for sharing.** GPL obligations attach when you distribute; a personal build on your own player triggers nothing. If DACOS is ever published with Slint, the UI binary as a whole must be GPLv3 (own source files may stay MIT). The Royalty-free licence is not available because a music-player OS is plainly an "embedded system".
- **The "western scripts only" text limitation is the most serious functional risk of Slint for a music player**, because track/artist/album tags routinely contain CJK, Cyrillic, Hebrew or Arabic. Cyrillic/Greek are probably fine (simple left-to-right, no shaping); right-to-left and complex-shaping scripts are the doubt. This must be tested in the first spike; it is the main reason LVGL or a custom text path stays on the table.
- **egui is the wrong shape** for this: immediate mode means re-running layout and tessellation every frame on a 1 GHz core, the software backend is a 0.0.x crate, and egui's look is far from iOS. Not recommended.
- **Tier 3 means toolchain friction, not impossibility.** Expect to build `std` yourself (nightly `-Zbuild-std` or a vendor/Buildroot toolchain) and to hit crates that assume 64-bit atomics.

### Gaps
- No published report, benchmark or issue was found for **Slint on any MIPS target** or on Ingenic X1000. Whether Slint 1.19 compiles cleanly for `mipsel-unknown-linux-musl` is untested.
- No published RAM figure for GPUI/Zed was found; the "hundreds of MB" figure in the brief is unverified (the GPU requirement alone is decisive).
- No measured heap/stack numbers for Slint's software renderer on Linux were found (the 264 KB Pico port is an upper bound for a small UI, not a measurement for DACOS).
- Whether Slint's software renderer supports `drop-shadow-*` is unclear: the current limitations list names only `inner-shadow-*`; verify before relying on it.
- Unverified background knowledge (not fetched this session): 32-bit MIPS has no native `AtomicU64` (Rust `std::sync::atomic` docs), so crates needing it require `portable-atomic`; Iced ships a `tiny-skia` CPU renderer; tiny-skia is RGBA8888-only and float-heavy; Slint has `Flickable` and a `SwipeGestureHandler` but, as far as I know, no built-in iOS-style rubber-band overscroll; LVGL exposes `LV_OBJ_FLAG_SCROLL_ELASTIC` / `LV_OBJ_FLAG_SCROLL_MOMENTUM`, bidi and Arabic shaping. The LVGL scroll page body returned only its table of contents.
- Status of `lv_binding_rust` in 2026 (last commit date, LVGL version) could not be read from the repo page; the "stuck on v8" claim comes from a competitor's README.

---

## 2. What frame rate is realistic, and how does the SLCD interface limit refresh / cause tearing?

### Takeaway
No benchmark exists for this exact class (1 GHz MIPS, 240x320, software rendering under Linux), so the answer is an estimate: partial redraws (a list row, a progress bar) are comfortably 60 fps, and full-screen motion is realistic at 30-60 fps *if* it is built from pre-rendered opaque layers rather than re-rasterised every frame. The X1000's SLCD controller does support a TE (tearing-effect) input and DMA frame push, but whether the V1's panel and vendor kernel actually wire and use TE is unknown.

### Cited Findings
- The TempoTec V1 display is reported as 2 inches, 240x320, touch (one reviewer: "2" IPS, 320 x 240"); there is no authoritative manufacturer spec sheet in the results. — [HiFi Oasis: TempoTec Variations V1 review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/); [iXBT: TempoTec V1-A](https://www.ixbt.com/live/comments/592648)
- Slint on a Pico (RP2040, no FPU), 320x240 16-bit, full redraw of the "printer demo": visit scene/create and sort commands 55 ms; collect commands per line 7 ms; draw commands into line buffers 59 ms; send pixels over SPI 111 ms (cumulative times). "Most of the time is spent in uploading pixels over the SPI bus". — [Slint blog: Porting Slint to Microcontrollers](https://slint.dev/blog/porting-slint-to-microcontrollers)
- LVGL on ESP32-S3 with an 800x480 RGB panel: about 17 FPS average (32 "weighted") at defaults, rising to about 21 average (46 weighted) at 240 MHz with optimisation. — [esp-bsp LVGL port performance notes](https://github.com/Lzw655/esp-bsp/blob/master/components/esp_lvgl_port/docs/performance.md)
- Espressif's own table lists an ESP32-S3 SPI 320x240 case at 28.57 FPS (with other columns at 40.32 and 15.55 FPS whose configurations are not clearly labelled in the snippet; these involve Espressif's GSP pipeline, not plain LVGL). — [Espressif GSP hardware performance statistics](https://docs.espressif.com/projects/esp-gsp/master/guide/hardware-benchmark/index.html)
- LVGL FPS numbers are easy to misread: a forum user notes the FPS calculation includes periods when nothing is written to the display, inflating results. — [LVGL forum: ESP32-S3 devkit with display](https://forum.lvgl.io/t/esp32-s3-devkit-with-display/11298/29)
- On Linux fbdev with a single CPU thread, an LVGL user reported 23 FPS with render+flush time dominating, and identified software alpha blending as the CPU limit; a reply said a 720x720 buffer in full render mode "isn't optimal". — [LVGL forum: LVGL on FBDEV Linux - soft cap at 30FPS?](https://forum.lvgl.io/t/lvgl-on-fbdev-linux-soft-cap-at-30fps/22610)
- LVGL's Linux port describes its goal as running "smoothly at 30 or better 60 fps, with reasonable cpu overhead" (a goal statement, not a measurement). — [lvgl/lv_port_linux](https://GitHub.com/lvgl/lv_port_linux)
- Rockbox's native X1000 LCD driver (used for FiiO M3K, Shanling Q1, Eros Q): `lcd_update()` DMA-copies the framebuffer into a "Shadow copy of main framebuffer, needed to avoid tearing", and an LCD-controller DMA descriptor then sends that shadow buffer to the panel; pixel depth 16-bit or 18/24-bit; bus width 8/9/16/18/24 from per-target config; 8080 or 6800 timing or a serial mode. — [Rockbox lcd-x1000.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/lcd-x1000.c)
- The same driver exposes TE support at the SoC level: per-target config fields `te_enable`, `te_polarity`, `te_narrow` map to the controller's `NOT_USE_TE`, `TE_INV`, `NARROW_TE` bits, with the comment "Note we cannot enable TE signal at this stage, because the panel will need to be configured first." — [Rockbox lcd-x1000.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/lcd-x1000.c)
- The driver waits for end-of-frame ("wait for EOF, wait for FIFO to drain, clear EOF") and notes "We can do partial updates even though the DMA doesn't seem to handle it well". — [Rockbox lcd-x1000.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/lcd-x1000.c)
- Rockbox on the Shanling Q1 derives from the FiiO M3K port ("very similar hardware"), and users describe it as "a bit rough, especially because Rockbox is not greatly optimized for touchscreens". — [Head-Fi: Shanling Q1 thread](https://www.head-fi.org/threads/shanling-q1-retro-styled-portable-hi-fi-music-player.920927/page-35)

### Inferences
- **Frame arithmetic.** 240 x 320 = 76,800 pixels; at RGB565 that is 153,600 bytes per frame (4.6 MB/s at 30 fps, 9.2 MB/s at 60 fps). At 1 GHz, a 60 fps frame has about 16.7 million cycles, i.e. roughly 217 cycles per screen pixel per frame. An opaque full-screen copy (memcpy-class, a few cycles per pixel) therefore costs on the order of 1 ms; a full-screen per-pixel alpha blend (roughly 10-30 cycles per pixel in tight scalar code) costs on the order of 1-3 ms before cache effects. Both fit a 60 fps budget with large margin; what does not fit is re-rasterising text and re-walking a widget tree for the whole screen every frame.
- **Scaling the Slint Pico numbers.** The Pico spent roughly 120 ms of pure CPU (55 + 7 + 59) to redraw a complex 320x240 scene on a Cortex-M0+ with software floating point (the RP2040 nominally runs at about 125-133 MHz; the article does not state the clock). An X1000 is roughly 8x the clock with a far stronger core, caches and (I believe) a hardware FPU, so a plausible range for a comparable full-scene redraw is 5-15 ms — i.e. 60 fps is plausible but not guaranteed for full-screen re-renders; 30 fps is a safe design target. This is an extrapolation across architectures and must be measured.
- **The display link is not the bottleneck here, unlike on SPI MCUs.** The Pico spent 111 ms pushing pixels over SPI; the X1000 pushes a whole frame from RAM by DMA over a parallel SLCD bus, so the CPU cost of "flush" is essentially one 154 KB copy into the driver's buffer.
- **Tearing model.** An SLCD ("smart LCD") panel has its own frame memory (GRAM) and refreshes itself, typically near 60 Hz, independently of when the SoC writes. If the SoC's write pointer and the panel's scan pointer cross during a frame transfer, the visible frame is half old, half new — a tear line, most visible in horizontal slides. TE is the panel's "I am in vertical blanking" output; starting each DMA frame on TE removes the tear. The Rockbox driver proves the X1000 controller can do this, and its shadow buffer solves the other tearing source (the app drawing while a transfer is in flight).
- **Practical consequence for DACOS:** (a) render into a back buffer and present whole frames, never draw into the live fb mapping mid-frame; (b) if the kernel driver exposes a vsync wait (`FBIO_WAITFORVSYNC`) or TE-synchronised flips, use it and target 60 fps; (c) if TE is not wired, prefer 30 fps motion with vertical (not horizontal) dominant movement, cross-fades and short durations, which hide tear lines far better than long horizontal slides; (d) drive animation from a monotonic clock, not from frame count, so dropped frames do not slow motion.
- **LVGL numbers bracket the estimate from below.** An ESP32-S3 (240 MHz, 2 cores) reaches roughly 17-21 fps on 384,000 pixels (800x480) and around 28-40 fps at 320x240 in vendor tables; an X1000 has about 4x the clock on one-fifth the pixels of the 800x480 case, consistent with 30-60 fps for full-screen work.

### Gaps
- No benchmark found for LVGL or Slint on Ingenic X1000, Allwinner F1C100s or V3s. The search for these returned nothing usable.
- No STM32H7 figure was retrieved.
- Unknown for the V1 specifically: panel controller IC, bus width and write clock, whether TE is routed to the SoC, whether the vendor kernel's fb driver uses TE or exposes a vsync ioctl, the framebuffer pixel format (RGB565 vs 18/24-bit), and whether the fb driver does continuous DMA refresh or on-demand pushes. These decide whether tear-free 60 fps is available and need to be read from the stock firmware's kernel/device tree.
- Whether the X1000 has a hardware FPU and whether Rust/LLVM can use Ingenic's MXU SIMD (I believe FPU yes, MXU no) was not verified here.
- Rockbox's actual achieved refresh rate on X1000 targets is not stated in the driver.

---

## 3. Which Apple "feel" ingredients are achievable in software at this size, and how can the expensive ones be faked?

### Takeaway
Almost all of the Apple feel is motion and typography, not GPU effects, and at 76,800 pixels nearly every effect is affordable if it is computed once and then moved, rather than recomputed per frame. The two things to give up or heavily fake are live (per-frame) blur and true perspective effects like Cover Flow.

### Cited Findings
- Repeated box blurs converge on a Gaussian (central limit theorem); "three passes are sufficient for good results"; a box blur can use a running-sum accumulator, making cost independent of radius (O(N) rather than O(N·r)). — [Wikipedia: Box blur](https://en.wikipedia.org/wiki/Box_blur); [Kutskir-derived fast Gaussian blur gist](https://Gist.github.com/bfraboni/946d9456b15cac3170514307cf032a27)
- The Rust `image` crate's `fast_blur` implements this approach, citing Kovesi's "Fast Almost-Gaussian Filtering", and warns it assumes linear light or colours may distort. — [image crate: fast_blur.rs](https://docs.rs/image/latest/src/image/imageops/fast_blur.rs.html)
- RGB565 alpha blending in one multiply: SDL's RLE blitter spreads a 565 pixel into a 32-bit word with `s = (s | s << 16) & 0x07e0f81f`, reduces alpha to 5 bits (`alpha >> 3`), and blends all three channels at once with `d += (s - d) * ALPHA >> 5`. — [SDL_RLEaccel.c](https://hg.libsdl.org/SDL/annotate/092bd3a019c5/src/video/SDL_RLEaccel.c)
- Enlightenment's 16-bit software engine uses the same `RGB_565_UNPACKED_MASK 0x07e0f81f` and 5-bit alpha. — [EFL soft16 commit](https://git.enlightenment.org/bu5hm4n/efl/commit/dfcde9bcaa3e4bb5144d568bee0236a5a0ac914a)
- The general principle — blend a channel in place if it is isolated and has headroom above it in the machine word for the multiply — is described by VirtualDub's author. — [VirtualDub blog](https://virtualdub.org/blog2/entry_117.html)
- Slint's property system "allows us to find out, on a very detailed level, which items in the scene are changing", so only affected regions are redrawn and sent (dirty-region rendering); glyphs and images are pre-rendered at compile time on MCU builds. — [Slint blog: Porting Slint to Microcontrollers](https://slint.dev/blog/porting-slint-to-microcontrollers)
- Slint's software renderer cannot rotate or scale items. — [Slint docs: Backends and Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)
- LVGL documents scroll momentum, elastic scroll and snapping as built-in scrolling features. — [LVGL 9.2 docs: Scroll](https://lvgl.io/docs/open/9.2/overview/scroll)
- Apple's own Reduce Motion guidance lists the levers that define its motion language: "Tightening animation springs to reduce bounce effects", "Tracking animations directly with people's gestures", "Replacing transitions in x-, y-, and z-axes with fades", "Avoiding animating into and out of blurs". — [Apple HIG: Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility.md)
- Apple pairs audio cues with haptics ("Use haptics in addition to audio cues"). — [Apple HIG: Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility.md)

### Inferences
Feasibility and the cheap technique for each ingredient (cost estimates follow from the frame arithmetic in section 2):

| Ingredient | Feasible? | Cheap technique |
|---|---|---|
| **Ease-out / spring animation curves** | Yes, essentially free | A spring or cubic-bezier is a few arithmetic ops per animated *value* per frame, not per pixel. Use a critically-damped (or slightly under-damped) spring integrated in fixed point or f32 with a monotonic clock; or precompute a 64-entry easing lookup table. Interruptible: retarget the spring from its current position and velocity instead of restarting. |
| **Push/pop navigation with swipe-back** | Yes, 30-60 fps | **Snapshot transition:** render outgoing and incoming screens once into two offscreen RGB565 buffers (154 KB each), then each frame is just row-wise memcpy of the two buffers at an x offset (incoming slides fully; outgoing moves about 30% as far for parallax). Dim the outgoing layer with a precomputed 565 darkening table or the one-multiply blend, or skip dimming at 60 fps and add a 1-2 px shadow strip at the seam. Swipe-back binds the offset to the finger and releases into the spring. |
| **Momentum scrolling** | Yes | Track finger velocity over the last ~3-5 touch samples; after release decay velocity exponentially per millisecond. Only the list region is redrawn. Scroll by blitting the still-valid part of the list buffer up/down and rasterising only the newly exposed rows (rows cached as small bitmaps: 240x44x2 = 21 KB each). |
| **Rubber-band overscroll** | Yes | A pure function mapping finger overshoot to a compressed displacement, then a spring back to the edge. Costs nothing beyond the scroll blit; the exposed gap is a flat fill. |
| **Large title collapsing into nav bar** | Yes | Pre-render the title at two sizes (e.g. 28 px bold and 17 px semibold); as the list scrolls, slide the large title up with the content and cross-fade the small title into the bar. No live text scaling needed (which Slint's software renderer could not do anyway). |
| **Translucent "materials" / blur** | Only as a static pre-render | Per track: downscale album art to about 30x40 (or 60x80), run 3 box-blur passes, bilinear-upscale to 240x320, boost saturation, darken about 40-60%, convert to RGB565 with ordered dithering to avoid banding, store as the Now Playing background (154 KB). Do it once on a background thread; cross-fade old to new background over about 400 ms. For a "blurred" nav bar or mini-player over scrolling content, do not blur live: use a solid colour at about 90-95% alpha (one-multiply blend over a 240x36 strip = 8,640 pixels, trivial) — at 2 inches the difference from true blur is barely visible. |
| **Rounded album art with soft shadow** | Yes | Round corners with a precomputed anti-aliased 8-bit corner mask (four small corners, reused for every image size). Shadow as a pre-rendered 9-patch alpha texture (blur computed at build time), blended once when the layer is composed, then cached with the layer. Never compute a shadow per frame. |
| **SF-style typography** | Yes | Inter (or similar) baked into A8/A4 glyph atlases at the 4-5 sizes used, with tabular digits for timers; see section 6. Glyph blit = alpha-mask blend into 565. |
| **Press/highlight feedback ("haptic-like")** | Yes | Show the pressed state on touch-*down* within one frame (do not wait for touch-up); row highlight fades out over about 200 ms after release; buttons dim to about 60% while held. Optional short, soft, original click/tick sound mixed into the audio output (user-toggleable, ducked or disabled during playback so it never colours the music). Scroll "detents": a tick per row when navigating by buttons, as the iPod did. |
| **Now Playing sheet rising from a mini-player** | Yes | Same snapshot trick vertically: the sheet is a pre-rendered layer sliding up with a spring; artwork position can be interpolated between two pre-rendered sizes with a cross-fade instead of a live scale. |
| **Cover Flow (perspective carousel)** | Not faithfully | True perspective needs per-frame textured quads. Affordable approximation: a flat horizontal "album shelf" with snap scrolling and a centre item drawn from a larger pre-scaled copy (2-3 pre-rendered sizes per cover, cross-faded). A column-scaled skew (each column a vertically scaled strip) can fake the tilt at roughly memcpy cost if wanted later. Low priority; also the most Apple-specific motif (see section 7). |
| **Live blur behind moving content, live scaling of text/views, real-time shadows** | No — skip | These are the GPU-era effects; every one has a static substitute above. |

Cross-cutting techniques that make the above cheap:
- **Layer caching:** treat each screen, the nav bar, the mini-player and each list row as a cached bitmap; animation moves bitmaps, it does not redraw content.
- **Dirty rectangles:** when not animating, redraw only what changed (progress bar: a few hundred pixels per second; clock: a few glyphs per minute). This is also what keeps the CPU asleep and the battery alive during playback.
- **Glyph atlas caching:** rasterise each glyph once per size (build time for Latin, lazily at runtime with an LRU for other scripts).
- **Fixed-point blending in RGB565:** the `0x07E0F81F` trick gives 32 alpha levels per pixel with one multiply; premultiply static assets; use lookup tables for constant dimming.
- **Dither when converting to 565:** gradients and blurred backgrounds band visibly at 5/6 bits; ordered (Bayer) dithering at conversion time hides it at zero per-frame cost.
- **Idle discipline:** stop the frame loop entirely when nothing animates; the UI process should use about 0% CPU on a static screen so decoding is never starved.
- **Never block audio:** UI thread at lower priority than the decoder/output thread; heavy one-off work (art decode, blur) on a background thread, with the UI showing a placeholder and cross-fading in.

### Gaps
- Exact Apple animation constants (push duration about 0.35 s, `UIScrollView` deceleration rate 0.998 per ms, the commonly quoted rubber-band formula `f(x) = (1 − 1/(x·c/d + 1))·d` with c ≈ 0.55) are widely circulated but were not sourced in this session; treat them as starting points to tune by eye.
- No source was found for Pebble- or Playdate-specific rendering write-ups in this session; the technique list above rests on the SDL/EFL/LVGL/Slint/Rockbox evidence and general software-rendering practice.
- Whether the V1 has a vibration motor is unknown (assumed not); whether its audio path allows mixing a UI sound without a sample-rate switch or an audible DAC click is unknown and matters for bit-perfect playback — a UI click must be optional.
- Whether Slint exposes enough control to implement finger-tracked swipe-back and rubber-banding purely in `.slint` is unverified; the snapshot-compositor approach sidesteps this by doing transitions outside the toolkit.

---

## 4. iPod-classic interaction on a device with a few buttons: what do Rockbox, Tangara and iPod-style clones teach?

### Takeaway
The durable lesson from Tangara and Rockbox is to reduce every input scheme to the same tiny vocabulary — move ±1, select, back, plus dedicated transport/volume — and to make the drill-down list the universal screen type, so touch becomes an accelerator rather than a requirement. Rockbox shows the hardware class can do it; it also shows that a button-era UI with touch bolted on feels rough.

### Cited Findings
- Tangara's firmware is "based on ESP-IDF and written in C++17, with the user interface written in Lua and LVGL"; a Lua wrapper for LVGL (luavgl) lives in the firmware's `lib` directory. — [Codeberg: tangara-fw](https://codeberg.org/tjk/tangara-fw); [tangara-fw fork: lib/luavgl](https://git.ondrovo.com/MightyPork/tangara-fw/src/commit/a67cd1dec69242f144e6ce8646de3091921b65e8/lib/luavgl)
- Tangara's Lua API exposes firmware features as properties that can be inspected and bound to data, and an interactive Lua console over USB runs code directly on the device. — [Crowd Supply: Tangara Lua support](https://www.crowdsupply.com/cool-tech-zone/tangara/updates/lua-support)
- Tangara hardware: a physical lock switch, two volume buttons, a large (1.6") capacitive touchwheel, and a 1.8" 160x128 TFT. — [Crowd Supply: Tangara](https://crowdsupply.com/cool-tech-zone/tangara); [Notebookcheck](https://www.notebookcheck.net/Tangara-music-player-combines-iPod-charm-with-open-source-hardware-and-software.785584.0.html)
- Tangara's team wanted a low-profile input "with tactile feedback" supporting several methods of use; they rejected a rotary encoder with knob ("a lot of complexity and bulk"), angular sensors, and off-the-shelf trackpads (cost/availability), and built a capacitive wheel from "just one affordable IC and three fancy-shaped electrodes". The layout was intended to "leave us room for a middle button and haptic motor"; the wheel also supports "a directional pad mode" and use "as a large button". — [Cool Tech Zone: A Deep Dive Into the Design of Tangara's Touchwheel](https://cooltech.zone/tangara/blog/2024-02-07-touchwheel/)
- Because the wheel is on a separate PCB "it's also easy to replace with other input hardware": a rotary-encoder faceplate exists (whose author removed the touchwheel controller and the haptic motor driver), and a third-party button-only faceplate ("Tangarine") replaces the wheel with buttons. — [Cool Tech Zone: Creating a Custom Faceplate](https://cooltech.zone/tangara/blog/2024-02-21-faceplates/); [Tangarine on Tindie](https://www.tindie.com/products/_emily/tangarine)
- Rockbox runs natively on X1000 players (FiiO M3K, Shanling Q1, Eros Q); the Q1 port is described by users as "a bit rough, especially because Rockbox is not greatly optimized for touchscreens". — [Head-Fi: Shanling Q1 thread](https://www.head-fi.org/threads/shanling-q1-retro-styled-portable-hi-fi-music-player.920927/page-35)
- Rockbox's theme site carries themes that copy Apple's iPod UI at 320x240, and most Rockbox themes were authored for 320x240 screens (they generally do not adapt to other resolutions). — [Head-Fi: iPod Classic Rockbox thread](https://www.head-fi.org/threads/ipod-classic-rockbox-its-happening.532426/page-95); [rockbox-y1 port README](https://github.com/multiwirth/rockbox-y1)
- Community projects that restyle Rockbox toward an iPod look exist (e.g. "rockpod", "themify", "adwaitapod"). — [nuxcodes/rockpod](https://github.com/nuxcodes/rockpod); [D0-0K/themify](https://github.com/D0-0K/themify)
- Reviewers found the V1's touch screen responsive but "simply too small to be enjoyable to use" with average-sized fingers. — [HiFi Oasis: TempoTec Variations V1 review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- Apple's own guidance: "Offer alternatives to gestures... if you use a swipe gesture to dismiss a view, also make a button available". — [Apple HIG: Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility.md)

### Inferences
- **Define an abstract input vocabulary and map every device input onto it.** `Up/Down` (move focus one row, auto-repeat with acceleration when held), `Select`, `Back`, `Menu/Home` (long-press Back), `PlayPause`, `Next/Prev`, `Vol±`. Touch gestures are sugar on the same commands: tap = focus + Select, swipe-right-from-edge = Back, drag = scroll. Tangara's swappable faceplates (wheel, encoder, buttons) only work because the firmware is written this way.
- **Always have a visible focus.** In button mode one row is highlighted (iPod-style full-width highlight bar in the accent colour with inverted text); when the user touches the screen the focus highlight can fade out, and reappear on the next button press (the same convention tvOS/iPadOS-with-keyboard use). The reviewers' "too small for fingers" verdict means button-first is not a nicety on this device; it is the primary mode.
- **One screen type does 80% of the work:** a virtualised list with title bar — Music > Artists > Albums > Songs, Playlists, Settings — plus Now Playing. iPod-classic conventions worth keeping: the list remembers its scroll position per level; `Back` always goes exactly one level up; holding `Back` goes to root; a "Now Playing" row or mini-player is reachable from everywhere; long lists get an accelerated scroll with a large letter overlay (A... B... C) after about a second of held scrolling.
- **Volume and transport must work on every screen and with the screen off**, handled below the UI layer so a busy or crashed UI never blocks them.
- **Lesson from Tangara's architecture:** keep UI description in a hot-swappable layer (their Lua; for DACOS, `.slint` markup) bound to observable properties exported by the core (current track, position, queue, battery). This is what makes fast iteration and theming possible on a slow target.
- **Lesson from Rockbox:** its theme engine is static viewports plus text tags — efficient and proven on exactly this SoC, but without animation or touch physics, which is why it reads as "old MP3 player" rather than iPod/iOS. DACOS differentiates on motion, typography and touch behaviour, not on features.
- **A hold/lock function matters** on a pocket device with a capacitive screen: Tangara has a physical lock switch; if the V1 has none, implement a software lock (e.g. power button press locks touch, buttons remain active) so pocket touches cannot skip tracks.

### Gaps
- The V1 / V1-A's exact physical controls (number of buttons, whether the volume control is a wheel/encoder or buttons, any hold switch) were not confirmed from a primary source in this session; the mapping above must be adapted to the real key codes.
- Tangara's write-up does not describe scroll acceleration/sensitivity tuning or how haptic clicks are driven; LVGL's encoder/keypad "group" mechanism was not confirmed from Tangara sources.
- No source was found describing "rePod"-style iPod Classic clone firmware internals; themes.rockbox.org was not fetched directly, so no specific iPod-style theme for X1000 touch targets is confirmed.
- No documentation was found on how HiBy OS structures its UI (it is the thing to avoid, so this is low priority).

---

## 5. Which Apple Human Interface Guidelines values translate to a 2-inch, 240x320 screen?

### Takeaway
Apple's physical sizes do not fit: a true 44 pt target is about 54 pixels on this panel, allowing fewer than six rows. The workable translation is to keep Apple's *ratios and hierarchy* (type scale steps, weight usage, spacing rhythm, contrast rules) while compressing absolute sizes to roughly watchOS proportions — about 44 px rows, 17 px body text, 13 px minimum — and letting hardware buttons carry precision tasks.

### Cited Findings
- Control sizes: iOS/iPadOS default 44x44 pt, minimum 28x28 pt; watchOS default 44x44 pt, minimum 28x28 pt. "Consider spacing between controls as important as size... about 12 points of padding around elements that include a bezel... about 24 points" for elements without one. — [Apple HIG: Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility.md)
- Text sizes: iOS default 17 pt, minimum 11 pt; watchOS default 16 pt, minimum 12 pt. — [Apple HIG: Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility.md)
- iOS Dynamic Type "Large (default)" scale (size/leading in pt): Large Title 34/41, Title 1 28/34, Title 2 22/28, Title 3 20/25, Headline 17/22 Semibold, Body 17/22, Callout 16/21, Subhead 15/20, Footnote 13/18, Caption 1 12/16, Caption 2 11/13; all Regular weight except Headline. — [Apple HIG: Typography](https://developer.apple.com/design/human-interface-guidelines/typography.md)
- watchOS "Small (default 38mm)" scale: Large Title 32/34.5, Title 1 30/32.5, Title 2 26/28.5, Title 3 18/20.5, Headline 15/17.5 Semibold, Body 15/17.5, Caption 1 14/16.5, Caption 2 13/15.5, Footnote 1 12/14.5, Footnote 2 11/13.5. — [Apple HIG: Typography](https://developer.apple.com/design/human-interface-guidelines/typography.md)
- "In general, avoid light font weights... prefer Regular, Medium, Semibold, or Bold... avoid Ultralight, Thin, and Light". "Minimize the number of typefaces you use". — [Apple HIG: Typography](https://developer.apple.com/design/human-interface-guidelines/typography.md)
- Contrast: minimum 4.5:1 for text up to 17 pt, 3:1 for 18 pt and above or bold text (WCAG AA values Apple's Accessibility Inspector uses). "Convey information with more than color alone." — [Apple HIG: Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility.md)
- The system font "dynamically adjusts tracking at every point size" — tighter at large sizes, looser at small sizes. — [Apple HIG: Typography](https://developer.apple.com/design/human-interface-guidelines/typography.md)
- Reported panel: 2 inches diagonal, 240x320. — [HiFi Oasis: TempoTec Variations V1 review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)

### Inferences
- **Panel geometry (arithmetic).** 240x320 has a 400-pixel diagonal; over 2.0 inches that is 200 ppi, 0.127 mm per pixel, and an active area of about 30.5 x 40.6 mm. An iOS point on the original 163 ppi reference is about 0.156 mm, so 1 pt ≈ 1.23 px on this panel at equal physical size.
- **Apple's sizes at physical parity:** 44 pt = 6.9 mm = 54 px; 28 pt = 4.4 mm = 34 px; 17 pt body = 21 px; 11 pt minimum = 13.5 px. A 54 px row gives only 5 rows under any header — unusable for a music library. Conversely the iPod classic showed about 9 rows on a similar-sized screen precisely because nothing was touched.
- **Recommended compromise ("DACOS scale", pixels on the 240x320 panel):**

| Token | Value | Rationale |
|---|---|---|
| Base grid | 4 px | Spacing in multiples of 4 (4/8/12/16) |
| Screen side margin | 12 px | ≈ 16 pt iOS margin scaled down; text starts here |
| Status bar | 20 px | Clock, battery, play state; 12-13 px semibold text |
| Navigation bar | 36 px | Title 17 px semibold centred, back chevron at left with a 44 px-wide hit area |
| List row (single line) | 44 px = 5.6 mm | Between Apple's 28 pt minimum (34 px) and 44 pt default (54 px); 6 rows visible |
| List row (title + subtitle) | 52-56 px | Title 17 px, subtitle 13 px |
| Compact row (button-only mode, optional setting) | 32-36 px | iPod-density: 7-8 rows when the user never touches |
| Minimum touch target | 40x40 px (5.1 mm), prefer 44x44 | Hit areas may extend beyond the visible glyph |
| Transport buttons (Now Playing) | 56-64 px hit area, play/pause largest | Most-used controls get true 44 pt-equivalent size |
| Mini-player bar | 44-48 px | Art thumb 36 px, title, play/pause |
| Large title | 28 px bold, tight tracking | iOS Large Title 34 pt in proportion |
| Title / nav title / row title | 17 px semibold / regular | iOS Body/Headline 17 |
| Secondary text | 13-14 px regular, 60% opacity colour | iOS Footnote/Subhead |
| Smallest text | 12 px medium (status bar, badges) — avoid below 12 | 11 pt at parity would be 13.5 px; do not go smaller than Apple's minimum physically |
| Corner radii | Album art 6-8 px (≈3-4% of width, continuous-looking), cards/sheets 12 px, pills full-round | iOS-style soft rounding |
| Separators | 1 px, about 12-15% white (dark mode), inset to the text's left edge | The iOS inset-separator signature |
| Progress/volume tracks | 4 px track, 12 px thumb appearing on touch, 44 px-tall hit area | Apple Music-style thin scrubber that thickens when grabbed |

- **Hierarchy rules to keep from Apple:** one typeface, hierarchy from weight and size (Regular/Semibold/Bold only — thin weights smear at 200 ppi without subpixel rendering); one accent colour used only for interactive/selected things; generous left alignment with a consistent text edge; secondary information in a dimmer colour rather than a smaller font where possible; chevrons (not arrows) for drill-down; content (album art) is the visual hero, chrome recedes.
- **Colour system:** dark mode as the default and probably only launch theme (album art pops, backlight glare is lower, banding in 565 is less visible in dark tones). Semantic tokens rather than raw colours: `bg` (true or near black), `bg-elevated` (≈ #1C1C1E-like dark grey for bars/sheets), `label` (white), `label-secondary` (60%), `label-tertiary` (30%), `separator`, `accent`, `destructive`. Pick an original accent (not Apple Music's exact red-pink); optionally derive a per-track tint from album art for Now Playing. Check 4.5:1 for 13 px text on the dimmed blurred-art background — this is why the art background must be darkened substantially.
- **Icon style to match:** SF Symbols-like means monoline strokes with rounded caps and joins, weight matched to the adjacent text (regular text ≈ 1.5-2 px strokes at 20-24 px icons), filled variants for selected tab/state, optical alignment to text cap height. Render icons to A8 alpha masks at exact pixel sizes (20, 24, 28 px) so strokes land on whole pixels.
- **Tracking:** mimic SF's behaviour manually in the atlas renderer — about −1 to −2% letter-spacing for the 28 px title, 0 for 17 px, +1 to +2% for 12-13 px.

### Gaps
- Apple publishes no guidance for screens this small other than watchOS, and watchOS assumes about 326 ppi panels; the scale above is my translation, not an Apple specification.
- The "1 pt = 1/163 inch" reference and the iPod classic row count are background knowledge, not sourced in this session.
- The panel's true ppi depends on its exact active-area size (reported only as "2 inch"); a few percent error is possible.
- No usability data exists for 44 px (5.6 mm) rows on this specific device; needs a finger test on real hardware early.

---

## 6. Fonts and icons: is San Francisco usable, and what are the legal look-alikes and rendering options?

### Takeaway
San Francisco and SF Symbols cannot be used: the font licence restricts SF to mock-ups of interfaces for Apple platforms and forbids embedding it in other software. Use Inter (SIL OFL 1.1) with an MIT/ISC-licensed monoline icon set (Lucide, Phosphor, Tabler or Ionicons), and pre-bake glyphs into alpha atlases at build time.

### Cited Findings
- SF font licence text on Apple's site: "THE APPLE SAN FRANCISCO FONT IS TO BE USED SOLELY FOR CREATING MOCK-UPS OF USER INTERFACES TO BE USED IN SOFTWARE PRODUCTS RUNNING ON APPLE'S iOS, OS X OR tvOS OPERATING SYSTEMS"; "You may not embed the Apple Font in any software programs or other products"; use is limited to registered Apple Developers; components "may not be separated from the bundle and distributed". SF Compact carries the same terms for watchOS. — [Apple: Fonts for Apple platforms](https://developer.apple.com/fonts/)
- The licence explicitly excludes creating mock-ups for software "running on any non-Apple operating system". — [ScanCode LicenseDB: san-francisco-font](https://scancode-licensedb.aboutcode.org/san-francisco-font.html)
- SF Symbols: Apple's developer-forum answers quote the terms that all SF Symbols are "system-provided images as defined in the Xcode and Apple SDKs license agreements", and that symbols "or confusingly similar" images may not be used in app icons, logos or other trademark uses; a third-party summary states they cannot be used outside the Apple ecosystem. These are secondary quotations; Apple's SF Symbols page itself carries no licence text and links to the SDK agreements. — [Apple Developer Forums: SF Symbol License](https://developer.apple.com/forums/thread/757407); [Apple Developer Forums: Use SF Symbols outside apps](https://developer.apple.com/forums/thread/650900); [Apple: SF Symbols](https://developer.apple.com/sf-symbols/)
- Inter is licensed under the SIL Open Font License 1.1 (the name "Inter" is reserved, so modified versions must be renamed). It is "designed for computer screens" with a tall x-height, is a variable font also shipped as nine static weights with italics, and includes tabular numbers and a slashed zero. — [rsms/inter](https://github.com/rsms/inter)
- Icon licences: Lucide is ISC (portions MIT, derived from Feather); Phosphor is MIT; Tabler Icons is MIT; Ionicons is MIT. ISC/MIT require the copyright notice to travel with copies. — [Lucide licence](https://lucide.dev/license); [DEV: Lucide vs Tabler vs Phosphor](https://dev.to/svgicons/lucide-vs-tabler-vs-phosphor-which-free-icon-set-fits-your-ui-4ocl); [DEV: icon library licences](https://dev.to/usapopopooon/what-i-didnt-know-about-icon-library-licenses-and-you-might-not-either-30of)
- fontdue (0.9.4) is "a simple, no_std, pure Rust, TrueType & OpenType font rasterizer and layout tool"; it does not do shaping, and its maintainer points people needing "a more complete font engine" to cosmic-text. Its "fastest font renderer" claim is self-reported. — [fontdue on docs.rs](https://docs.rs/crate/fontdue/latest)
- ab_glyph is a font/outline rasterisation crate family whose `no_std` use requires `libm` and `alloc`. — [ab-glyph repository index](https://docsearch.algolia.com/mcp/docs/repo/alexheretic/ab-glyph)
- Slint's MCU path pre-renders glyphs at compile time and embeds them in the binary. — [Slint blog: Porting Slint to Microcontrollers](https://slint.dev/blog/porting-slint-to-microcontrollers)
- Slint's software renderer text is "currently limited to western scripts". — [Slint docs: Backends and Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)

### Inferences
- **Font choice:** Inter is the closest freely licensed match to SF Pro Text in proportions and UI intent, and has the tabular figures needed for elapsed/remaining time. Ship three static weights only (Regular 400, Semibold 600, Bold 700) to keep atlases small. OFL permits bundling in firmware; keep the licence file in the image and do not call a modified build "Inter".
- **Icons:** Lucide or Tabler (2 px monoline, rounded joins) read closest to SF Symbols' regular weight; Phosphor has matching regular/bold/fill families, which is useful for selected states; Ionicons deliberately echoes iOS shapes most closely. Any of them is safe. Do not trace or export SF Symbols — "confusingly similar" glyphs are named in Apple's terms. For media transport glyphs (play, pause, skip), simple geometric originals are trivial to draw and avoid the question entirely.
- **Rendering strategy — pre-bake, with a runtime fallback:**
  - *Build time:* a `build.rs` (or small host tool) rasterises Inter with fontdue at each UI size/weight into A8 coverage atlases (optionally packed to A4, 16 levels, halving size) plus metrics and kerning tables. A Latin + Latin-1 + punctuation set of about 200 glyphs at five size/weight combinations is on the order of 100-250 KB uncompressed (my estimate), mapped read-only from flash/page cache.
  - *Run time:* blit = per-pixel alpha blend of text colour into RGB565. No outline rasterisation on the hot path, no floating point per frame.
  - *Fallback for other scripts:* lazily rasterise missing glyphs from a fallback font (e.g. a Noto subset under OFL) with fontdue into an LRU glyph cache (about 256-512 entries). Cyrillic/Greek can simply be added to the baked set. CJK needs the lazy path (thousands of glyphs; a full CJK font file is several MB on storage but can be `mmap`ed). Hebrew/Arabic need bidi reordering, and Arabic needs shaping — that requires a shaping stack (cosmic-text or a HarfBuzz-port crate), at notably higher RAM/CPU; decide whether it is needed before paying for it.
- **Consequence for toolkit choice:** if Slint is used and non-western metadata matters, either accept tofu/unshaped text for those tags at first, or draw the text-heavy list rows through a custom path (render row bitmaps yourself and hand them to Slint as images). With LVGL or a custom compositor this limitation does not arise in the same form.
- **Gamma:** blending anti-aliased text linearly in 565 makes light-on-dark text look slightly thin; compensating with a small coverage boost (a 256-entry LUT applied at atlas build time) is a free improvement.

### Gaps
- Apple's current SF Symbols licence wording was not retrieved from a primary Apple document (only quoted in forum answers); the font licence text is primary.
- No current independent benchmark comparing fontdue, ab_glyph, swash and cosmic-text was found; swash and cosmic-text details (memory footprint, `no_std` status) were not retrieved. cosmic-text being a "very complete pure rust text library" is fontdue's own description.
- Atlas size estimates are mine, not measured.
- The licence of specific fallback fonts (Noto) was not fetched this session (believed OFL).
- Other SF look-alikes sometimes suggested (e.g. Geist, Figtree, Public Sans, Roboto Flex) were not researched; Inter is sufficient.

---

## 7. Legal/ethical boundary: what is safe vs. risky when imitating Apple?

### Takeaway
For a private hobby device, the practical line is: copy *ideas and conventions* freely (drill-down lists, large titles, blur-tinted Now Playing, spring motion), but ship only assets you have the right to use. If DACOS is ever shared publicly, anything that is literally Apple's (fonts, symbols, icons, sounds, artwork, names) or that reproduces protected iPod trade dress becomes a real exposure. This is a risk summary, not legal advice.

### Cited Findings
- SF fonts may be used "solely for creating mock-ups" of UIs for Apple operating systems and may not be embedded "in any software programs or other products". — [Apple: Fonts for Apple platforms](https://developer.apple.com/fonts/)
- SF Symbols are treated as SDK "system-provided images", and Apple's terms bar symbols "or confusingly similar" images in app icons, logos or other trademark uses; one forum thread reports a site having to remove SF Symbols from marketing pages. — [Apple Developer Forums: SF Symbol License](https://developer.apple.com/forums/thread/757407); [Apple Developer Forums: The use of SF Symbols](https://developer.apple.com/forums/thread/724523)
- Apple obtained a US trademark for the iPod's three-dimensional shape (rectangular casing with circular and rectangular shapes) in 2008; unlike patents, a trademark "can be continually renewed". — [Engadget: Apple gets trademark for iPod shape](https://www.engadget.com/2008/05/12/apple-gets-trademark-for-ipod-shape/)
- In 2013 the USPTO awarded Apple a design trademark for the fourth-generation (Click Wheel) iPod. — [AppleInsider: Apple wins design rights to 4th-gen iPod](https://appleinsider.com/articles/13/02/12/apple-wins-design-rights-to-4th-gen-ipod-and-newsstand-app-icon/amp)
- In Apple v. Samsung the Federal Circuit noted "it is, and should be, more difficult to claim product configuration trade dress than other forms of trade dress", and vacated the trade-dress dilution damages (iPhone, not iPod). — [Harvard cyber.law: Apple v. Samsung (abridged)](https://cyber.harvard.edu/people/tfisher/IP/2015_Apple_Abridged.pdf)
- Apple maintains a public trademark list. — [Apple Trademark List](https://www.apple.com/legal/intellectual-property/trademark/appletmlist.html)
- Tangara is publicly marketed and sold as an iPod-inspired open-hardware player (press describes "iPod charm") with its own name, own UI assets and its own wheel implementation. — [Notebookcheck](https://www.notebookcheck.net/Tangara-music-player-combines-iPod-charm-with-open-source-hardware-and-software.785584.0.html)

### Inferences
| | Safe | Risky |
|---|---|---|
| **Design language** | Layout conventions, drill-down navigation, large titles, inset separators, dark theme, spring/ease-out motion, blurred-artwork backgrounds — functional ideas and general style are not ownable assets | Pixel-for-pixel reproduction of an Apple Music or iPod screen, especially with matching colours, glyphs and wording |
| **Fonts** | Inter or other OFL fonts | Shipping SF Pro / SF Compact / New York in the firmware (licence breach even for a free project once distributed; technically also outside the licence privately) |
| **Icons** | Lucide/Phosphor/Tabler/Ionicons or original drawings | SF Symbols exports or close tracings; Apple app icons; the Apple logo; the Apple Music note/logo |
| **Names and marks** | "DACOS"; descriptive phrases such as "inspired by classic click-wheel players" | Using "iPod", "Apple Music", "Cover Flow", "Click Wheel", "San Francisco" as feature or product names, or anything implying Apple affiliation |
| **Sounds** | Self-recorded or CC0/licensed click sounds | Ripping iPod/iOS system sounds |
| **Artwork/content** | The user's own library art embedded in their files | Bundling Apple Music editorial artwork, playlist covers or animated art |
| **Hardware/trade dress** | Irrelevant here in practice: DACOS runs on TempoTec's existing enclosure and draws no on-screen click wheel | An on-screen or physical white-body + grey-wheel iPod look-alike; Apple holds 3-D shape and click-wheel design marks that do not expire like patents |
| **Third-party firmware** | Writing your own OS from scratch | Redistributing TempoTec/HiBy proprietary blobs (bootloader, kernel, HiBy OS parts) — unrelated to Apple, but the more likely real-world redistribution problem |

- **Private use:** trademark and trade-dress law concern use in commerce and consumer confusion; a UI on one's own device creates neither. The font licence is the one item that is contractually off-limits even privately, and since Inter is visually close there is no reason to cross it.
- **If shared publicly (GitHub, forum release):** keep an `ASSETS.md`/`NOTICE` listing every font, icon set and sound with its licence; describe the project as "inspired by" rather than "clone of"; use original screenshots; choose an accent colour and icon set that are recognisably your own. Slint's GPLv3 obligations (section 1) also begin at this point.
- **Ethically,** "Apple-like" quality comes from restraint, consistency and motion — all of which can be achieved with original assets — so nothing of value is lost by staying on the safe side.

### Gaps
- Whether "Cover Flow" and "Click Wheel" are currently on Apple's trademark list was not verified (the list page was not fetched); whether Apple's Cover Flow utility/design patents have all expired was not researched.
- The search found nothing on expiry of click-wheel design patents or on any enforcement by Apple against hobby firmware, Rockbox iPod-style themes, or iPod-like players. Absence of findings is not evidence of tolerance.
- Jurisdiction-specific analysis (the user's country is unknown and was not assumed) is out of scope; nothing here is legal advice.
- TempoTec/HiBy firmware redistribution terms were not researched here.

---

## 8. Developer workflow: desktop simulator on macOS, hot reload, screenshot testing

### Takeaway
All candidate stacks can run the same UI code in a macOS window, and Slint has the strongest loop: live-reload of `.slint` files inside the running Rust app, the same software renderer on desktop, and a headless screenshot mode.

### Cited Findings
- Slint's software renderer is available in the winit (desktop) backend as well as `no_std` and LinuxKMS, so the desktop build can use the same renderer as the device. — [Slint docs: Backends and Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)
- Slint Live Preview for Rust: the running application watches `.slint` files and reloads them on change while business logic stays connected; enabled with `SLINT_LIVE_PREVIEW=1 cargo run --features slint/live-preview`; not for release builds. — [Slint docs: Live Preview for Rust and C++](https://docs.slint.dev/latest/docs/slint/guide/tooling/live-preview/)
- `slint-viewer` offers `--auto-reload` and a `--screenshot` option that renders a component to an image and exits without opening a window. — [Slint docs: Slint Viewer](https://docs.slint.dev/latest/docs/slint/guide/tooling/slint-viewer/)
- embedded-graphics-simulator opens an SDL2 window (`brew install sdl2`; on Apple silicon set `LIBRARY_PATH="$LIBRARY_PATH:$(brew --prefix)/lib"`), can run headless without SDL (`default-features = false`), dumps the first frame with `EG_SIMULATOR_DUMP=screenshot.png`, and compares against a reference image with `EG_SIMULATOR_CHECK=<png>` (non-zero exit on mismatch, suitable for CI). — [embedded-graphics/simulator](https://github.com/embedded-graphics/simulator)
- LVGL Rust bindings run examples in an SDL2 desktop simulator (`cargo run --example demo --features="alloc"`); oxivgl supports Linux/macOS hosts via SDL2 including a headless dummy mode and screenshot capture. — [lvgl/lv_binding_rust](https://github.com/lvgl/lv_binding_rust); [oxivgl README](https://docs.rs/crate/oxivgl/latest/source/README.md)

### Inferences
- **Recommended structure (toolkit-agnostic):** a `dacos-ui` library crate containing all screens and view-models and depending on no platform code; a `dacos-sim` binary for macOS (winit window at exactly 240x320, scaled 2-3x with nearest-neighbour so pixel decisions are visible, keyboard keys mapped to the device's buttons, mouse as touch); a `dacos-device` binary with the fbdev + evdev platform. A fake "player core" in the simulator feeds scripted state (track changes, long titles, empty library) so UI work needs no device.
- **Make the simulator honest about the device:** force the software renderer and RGB565 on the desktop (render to a 565 buffer, then convert for display) so banding, dithering and blend rounding look as they will on the panel; add an optional frame-time throttle or a "render N times slower" debug switch so animations are judged at device-like frame rates; add a dirty-rectangle overlay toggle.
- **Screenshot (golden-image) tests:** render each screen in a fixed state to a PNG in CI and diff against a committed reference — via `MinimalSoftwareWindow` + `SoftwareRenderer::render` into a buffer for Slint, or `EG_SIMULATOR_CHECK`-style comparison for embedded-graphics. Because the renderer is deterministic software, diffs can be exact rather than fuzzy.
- **On-device loop:** push the binary over USB networking/ADB-style transport or SD card; a `--bench` mode that replays a recorded gesture script and prints frame-time percentiles turns "does it feel smooth" into a number to track.
- Xcode's Accessibility Inspector and Apple's design kits are for Apple-platform mock-ups only (and the SF font licence limits their use to that), so design mock-ups for DACOS should be done with Inter in Figma/Penpot or directly in `.slint`.

### Gaps
- Whether `slint-viewer --screenshot` can be forced onto the software renderer at a fixed 240x320 size was not confirmed.
- Slint live preview on the device itself (interpreter on a MIPS target with 32-64 MB) was not researched and is probably not worthwhile; treat hot reload as desktop-only.
- No ready-made visual-regression crate for Slint was identified in this session.

---

## 9. Recommended stack, fallback, and a prioritised "Apple-feel checklist"

### Takeaway
Build on **Slint's software renderer behind a small custom fbdev + evdev platform, rendering RGB565 with partial updates, plus a thin DACOS-owned compositor layer for snapshot transitions and pre-blurred backgrounds**; keep **LVGL 9 through FFI** as the fallback if Slint fails the first hardware spike (build on mipsel, frame times, non-Latin text). Spend effort in this order: response latency, list scrolling physics, typography, transitions, then decoration.

### Cited Findings
- Slint's software renderer: no GPU, partial and line-by-line rendering, RGB565 pixel type, winit + LinuxKMS + `no_std` availability, proven on a 264 KB MCU at 320x240. — [Slint docs: Backends and Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/); [docs.rs: software_renderer](https://docs.rs/slint/latest/slint/platform/software_renderer/index.html); [Slint blog: Porting Slint to Microcontrollers](https://slint.dev/blog/porting-slint-to-microcontrollers)
- Slint under GPLv3 is free "on any platform including embedded" if the product as a whole is GPL. — [Slint FAQ.md](https://raw.githubusercontent.com/slint-ui/slint/HEAD/FAQ.md)
- Slint software-renderer limits: no rotation/scaling; text limited to western scripts. — [Slint docs: Backends and Renderers](https://docs.slint.dev/latest/docs/slint/guide/backends-and-renderers/backends_and_renderers/)
- LVGL has an official Linux fbdev driver, documents momentum/elastic/snap scrolling, is MIT-licensed, and underpins a shipping iPod-like player (Tangara); the official Rust binding is "still in development", while oxivgl (LVGL 9.5) is active but nightly-only and API-unstable. — [LVGL docs: fbdev](https://docs.lvgl.io/9.3/details/integration/driver/display/fbdev.html); [LVGL 9.2 docs: Scroll](https://lvgl.io/docs/open/9.2/overview/scroll); [Codeberg: tangara-fw](https://codeberg.org/tjk/tangara-fw); [lvgl/lv_binding_rust](https://github.com/lvgl/lv_binding_rust); [oxivgl README](https://docs.rs/crate/oxivgl/latest/source/README.md)
- The X1000 LCD controller supports DMA frame push and a TE input; Rockbox uses a shadow framebuffer to avoid tearing. — [Rockbox lcd-x1000.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/lcd-x1000.c)
- `mipsel-unknown-linux-musl` is a Tier 3 Rust target with `std` but no prebuilt artifacts. — [rustc target spec](https://doc.rust-lang.org/stable/nightly-rustc/src/rustc_target/spec/targets/mipsel_unknown_linux_musl.rs.html)

### Inferences

**Recommended stack (primary)**

| Layer | Choice | Notes |
|---|---|---|
| UI toolkit | Slint 1.x, `renderer-software`, default features off, GPLv3 | Declarative `.slint` screens bound to Rust view-models; closest in spirit to the GPUI design it replaces |
| Platform glue | Custom `slint::platform::Platform` + `MinimalSoftwareWindow` | `mmap` `/dev/fb0`; back buffer `[Rgb565Pixel; 240*320]`; `RepaintBufferType::ReusedBuffer` for partial redraw; raw evdev for touch and keys; no libinput/udev/fontconfig |
| Compositor (DACOS-owned, a few hundred lines) | RGB565 layer blitter | Snapshot push/pop/sheet transitions, 565 one-multiply alpha, dim LUT, present-on-vsync/TE if the kernel exposes it |
| Images | Decode + scale album art on a worker thread; cache 240 px and 36-44 px variants as RGB565; pre-blurred, darkened, dithered 240x320 background per track | Handed to Slint as pixel buffers |
| Text | Inter Regular/Semibold/Bold, embedded/pre-rendered for Latin (+Cyrillic/Greek); fontdue + LRU cache path for scripts Slint cannot handle | Verify Slint's non-Latin behaviour in spike 1 |
| Icons | Lucide or Phosphor, pre-rasterised to alpha masks at 20/24/28 px | MIT/ISC notice in the image |
| Input model | Abstract commands (Up/Down/Select/Back/Menu/PlayPause/Next/Prev/Vol±); touch gestures layered on top | Transport and volume handled below the UI |
| Simulator | Same crate on macOS via winit + software renderer, 240x320 scaled; live preview; golden-image tests | |
| Target | `mipsel-unknown-linux-musl`, built with nightly `-Zbuild-std` or a Buildroot toolchain; `opt-level=3`/LTO for the renderer, `panic=abort` | Tier 3: expect friction |

Estimated UI memory (my arithmetic, not measured): front/back buffers 0.3 MB; two transition snapshots 0.3 MB; art + blurred background 0.3 MB; glyph and icon atlases 0.2-0.4 MB; row/thumbnail caches 0.5-1 MB; code + heap a few MB — roughly 4-8 MB resident, compatible with a 32-64 MB system if the rest of the OS is kept lean.

**Why not "roll your own" as the primary?** It gives the most control over Apple-feel details and the smallest footprint, and for a player with about eight screen types it is tractable — but it means writing layout, text wrapping/ellipsis, focus handling, list virtualisation and a property/binding system before the first screen exists. The recommended design gets the same control where it matters (transitions, blur, physics) through the owned compositor layer, while Slint supplies the boring parts. If Slint's scrolling physics prove too rigid, the list view can be moved into the custom layer without abandoning the rest.

**Fallback: LVGL 9.x (C, MIT) via FFI.** Switch if any of these fail in the first spike: Slint will not build or misbehaves on mipsel; full-screen redraw exceeds about 30 ms; non-Latin metadata cannot be made acceptable; GPLv3 becomes unwanted. Use `lightvgl-sys`-style raw bindings (or a private `bindgen` of LVGL 9) wrapped in a thin safe Rust layer of your own, LVGL's fbdev + evdev drivers, and its keypad/encoder groups for button navigation. Say plainly: LVGL is the lower-risk engine on this hardware class (C compiles trivially for MIPS; elastic/momentum scrolling and image transforms are built in; Tangara proves the product shape), at the price of a C core, a less idiomatic Rust experience and a default look that must be fully restyled to avoid the "Android/HiBy" feel. Avoid the official `lv_binding_rust` crate until its maintenance status is confirmed.

**First spike (one weekend, decides the stack):** (1) cross-compile a Slint hello-world with the custom platform for mipsel-musl and get pixels on `/dev/fb0`; (2) measure full-screen redraw time of a 6-row list with art thumbnails, and partial redraw of one row; (3) measure a two-buffer snapshot slide at uncapped frame rate and look for tearing; (4) render a title containing CJK, Cyrillic, Hebrew and Arabic; (5) record RSS. Pass criteria: full redraw ≤ 16-25 ms, snapshot slide ≥ 30 fps without objectionable tearing, RSS ≤ 10 MB.

**Apple-feel checklist, prioritised by impact per CPU cost**

| # | Item | Impact | CPU cost |
|---|---|---|---|
| 1 | Instant response: pressed/highlight state drawn on touch-down or key-down within one frame; never wait for release or for data | Very high | ~0 |
| 2 | One typeface (Inter), three weights, strict size scale (28/17/13/12 px), consistent 12 px left edge, tabular digits | Very high | 0 (pre-baked) |
| 3 | Dark, restrained colour system with a single accent; secondary text by opacity; inset 1 px separators; chevrons | High | 0 |
| 4 | Every screen fully usable by buttons, with a clear focus highlight that appears on key press and fades on touch | High | 0 |
| 5 | List scrolling that tracks the finger 1:1, then momentum with exponential decay; redraw only the list region | Very high | Low |
| 6 | Rubber-band overscroll with spring return at list ends | High | ~0 |
| 7 | Push/pop as snapshot slides with ease-out or critically damped spring, about 300-350 ms, outgoing screen parallax; interruptible | Very high | Low (2 memcpy/frame) |
| 8 | Finger-tracked swipe-back from the left edge, completing or cancelling by velocity | High | Low |
| 9 | Clock-driven animation (not frame-counted), frame loop fully idle when static, audio thread never starved | High (perceived smoothness, battery) | Negative (saves CPU) |
| 10 | Rounded album art (pre-computed AA corner masks) + cached 9-patch soft shadow | Medium-high | ~0 after first draw |
| 11 | Now Playing: large art, pre-blurred darkened dithered art background, cross-fade on track change | High | One-off few ms per track |
| 12 | Mini-player bar that expands into the Now Playing sheet (vertical snapshot slide) | Medium-high | Low |
| 13 | Large title collapsing to nav-bar title via slide + cross-fade of two pre-rendered sizes | Medium | Low |
| 14 | Thin scrubber/volume bar that thickens and shows a thumb when grabbed; time labels in tabular digits | Medium | ~0 |
| 15 | Semi-opaque (90-95%) bars instead of live blur | Medium | Low |
| 16 | Subtle, optional, original click/tick sound for button navigation | Medium (stands in for haptics) | ~0 |
| 17 | Fast-scroll letter overlay for long lists | Medium (utility) | ~0 |
| 18 | Present on TE/vsync if available; otherwise prefer fades/vertical motion and 30 fps | Medium (removes tearing) | 0 |
| 19 | Album shelf with snap + centre emphasis (the Cover Flow substitute) | Low-medium | Medium |
| 20 | Live blur, live scaling, perspective Cover Flow | Low at 2 inches | High — skip |

### Gaps
- The recommendation's main unproven assumption is Slint on MIPS32/X1000 (build, speed, RSS). No public evidence either way was found; the spike above exists to close this.
- Frame-rate and memory figures in this section are estimates derived in sections 2-3, not measurements.
- Whether the V1's vendor kernel exposes `/dev/fb0` with RGB565 and any vsync/TE facility, and which evdev devices carry touch and keys, must come from the hardware/boot research.
- How well Slint's `Flickable` physics can be tuned toward iOS behaviour is unverified; a custom list in the compositor layer is the contingency.
- If DACOS is published, the GPLv3 choice for the UI binary should be made deliberately at that point (alternatives: LVGL/MIT or the custom compositor).
