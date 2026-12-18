# Audio engine and Bluetooth for DACOS on the TempoTec V1 / V1-A (Ingenic X1000 class), state as of December 2026

Reading guide: "Cited Findings" are things a source said in this research session. "Inferences" are my reasoning, and where an inference rests on background knowledge I could not re-verify this session it is marked **(unverified background)**. Nothing in Inferences should be quoted as established fact.

---

## 0. Which device is this? (blocking identity question found during research)

### Takeaway
There are at least three different TempoTec products that get called "V1", and they do not share audio hardware: the 2019 V1 (pure digital transport, no DAC), the 2019 V1-A (AK4377ECB DAC/amp), and a 2025 "Variations V1" (dual CS43131, Wi-Fi, Bluetooth 5.1, probably Ingenic X1600E rather than X1000). The owner must identify the physical unit before any driver work, because the SoC, DAC, Wi-Fi and Bluetooth answers all change.

### Cited Findings
- 2019 TempoTec V1: HiBy OS; **no DAC and no headphone output** (reviewer calls it a digital source with no audio circuitry); the 3.5 mm jack is coaxial S/PDIF only; USB works with an external USB DAC; LDAC and aptX Bluetooth; DSD up to DSD256; 384 kHz/32-bit; 1000 mAh battery with a manufacturer claim of more than 25 hours; 2-inch 320×240 touchscreen; two microSD slots; settings offer "Audio" and "Dock" USB modes. Review dated 3 May 2019. SoC not stated. Wi-Fi not mentioned. — [iXBT V1 review](https://www.ixbt.com/live/comments/525305)
- 2019 TempoTec V1-A: **AK4377ECB** DAC with integrated oscillator and amplifier stage; 60 mW into 16 Ω on 3.5 mm; single USB-C used for charging, file transfer, USB DAC mode (driverless on Linux/macOS, vendor driver on Windows) and digital-transport mode to an external DAC; **Bluetooth 4.0, two-way** (receive from a phone, transmit to headphones) with LDAC, aptX, AAC; HiBy OS with MSEB; DSD256; "up to 764 kHz/32-bit" (sic); 1200 mAh, about 15 hours wired and about 25 hours over Bluetooth; 2-inch IPS 320×240 touchscreen; two microSD slots. SoC, RAM and Bluetooth chip not named; Wi-Fi not mentioned. — [iXBT V1-A review](https://www.ixbt.com/live/comments/592227)
- 2025 "TempoTec Variations V1": 2× Cirrus Logic CS43131; 3.5 mm (123 mW @ 32 Ω) and 4.4 mm balanced (215 mW @ 32 Ω); Bluetooth 5.1 with SBC, AAC, aptX, LDAC, UAT, two-way; **Wi-Fi 4 (2.4 GHz)** with Tidal/Qobuz; USB DAC mode; 1400 mAh, measured 12.5 h single-ended / 10 h balanced; HiBy OS "lightly customized"; SoC listed as "X1600E (unconfirmed but most likely)". Review dated 18 Sep 2025. — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- The HiFi Oasis database entry for the same 2025 device lists Ingenic X1600E and **64 MB RAM** (without a confirmation note). — [HiFi Oasis DAP database](https://www.hifioasis.com/dap/tempotec-variations-v1/)
- A Head-Fi showcase entry lists "CPU Model: Ingenic X1000E" for a TempoTec player, but the search snippet did not make clear which model; a Head-Fi forum post says the seller called the processor "a technical secret". Head-Fi pages could not be fetched directly (bot check). — [Head-Fi showcase](https://www.head-fi.org/showcase/comments/490/), [Head-Fi V1/V1-A thread](https://www.head-fi.org/threads/tempotec-v1-v1a.923042/)
- HiBy's own spec list gives the platform for R3II/R2II/RS2/R3PRO as "X1000 (Linux 3.10.14 + HiByOS)". — [HiBy guide, audio players](https://guide.hiby.com/en/docs/products/audio_player)
- A reader comment (16 Nov 2026) on the 2025 Variations V1 review recommends a third-party firmware called "sonixOs" for the V1; the reviewer did not verify it, and my search for it found nothing directly. A GitHub topic page does list "sonix-player"/"SonixOS" forks for the HiBy R1. — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/), [GitHub topic: hiby](https://github.com/topics/hiby)

### Inferences
- The coordinator's brief ("V1 is a transport, V1-A adds a DAC, X1000-class") matches the **2019** pair. For those two, X1000/X1000E is plausible (same era and same HiBy OS platform as the X1000 HiBy R3/R2 family) but **not confirmed by any teardown I found**.
- Quick physical test: a 4.4 mm balanced jack means the 2025 Variations V1 (CS43131, Wi-Fi, likely X1600E). A single 3.5 mm that is coax-only means the 2019 V1. A single 3.5 mm headphone jack means the V1-A.
- If the unit is the 2025 model, the closest working references are the HiBy R1 / R3 Pro II (X1600E) Rockbox ports and firmware mods, not the X1000 native Rockbox port.

### Gaps
- No teardown, FCC filing or firmware dump was found that confirms the SoC, RAM size or Bluetooth chip of the 2019 V1 or V1-A. Dumping the stock firmware (rootfs, `/proc/cpuinfo`, kernel config, `/lib/firmware`) is the only reliable way to close this.
- TempoTec's own product pages were not reached this session.

---

## 1. X1000 audio hardware: AIC, clocking, S/PDIF, internal codec, DSD

### Takeaway
The X1000 AIC is a conventional I2S controller with sample sizes up to 24 bits, a FIFO with DMA, master or slave clocking, and an on-chip S/PDIF transmitter register block. Sample-rate clocks can come from the SoC PLL through a fractional divider (approximate rates) or from an external clock, and HiBy's own X1000 players use dedicated 45.1584/49.152 MHz audio oscillators rather than trusting the SoC PLL.

### Cited Findings
- X1000 core: MIPS XBurst 32-bit up to 1.0 GHz with a **double-precision hardware FPU**, 16 KB/16 KB L1 and 128 KB L2 cache; the chip includes an audio codec and 32 MB RAM in package. — [CNX Software, X1000 announcement](https://www.cnx-software.com/2015/09/22/ingenic-x1000-mips-processor-and-x1000-phoenix-board-target-iot-and-embedded-applications/)
- X1000 family listed with LPDDR 32/64 MB and an audio codec up to 192 kHz. — [Wikipedia, Ingenic Semiconductor](https://en.wikipedia.org/wiki/Ingenic_Semiconductor)
- AIC register map as used by Rockbox (base 0xb0020000): AIC_CFG, AIC_CCR, AIC_I2SCR, AIC_SR, AIC_I2SSR, AIC_I2SDIV, AIC_DR, **plus S/PDIF registers AIC_SPENA, AIC_SPCTRL, AIC_SPSTATE, AIC_SPCFG1, AIC_SPCFG2, AIC_SPFIFO**, plus internal-codec access registers AIC_RGADW/AIC_RGDATA. — [Rockbox x1000/aic.h](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/x1000/aic.h)
- AIC output/input sample size encodings are **8, 16, 18, 20 and 24 bit only** (OSS/ISS fields); there is a PACK16 mode, MONO/STEREO channel field, master/slave direction bits (BCKD, SYNCD, IBCKD, ISYNCD), MSB-justified select, and TX FIFO threshold field of 5 bits. No DSD-related register appears in the map. — [Rockbox x1000/aic.h](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/x1000/aic.h)
- The kernel patch author describes the X1000 AIC as similar to other Ingenic SoCs, with "symmetric playback/capture rates like the JZ4740, but more flexible clocking when outputting the system or bit clocks". — [LKML, jz4740-i2s X1000 patch](https://lkml.iu.edu/hypermail/linux/kernel/2305.1/01845.html)
- Clock derivation in Rockbox: two paths. (a) EXCLK path bypasses the clock manager: `i2sdiv = EXCLK / 64 / fs`, comment "EXCLK mode bypasses the CPM clock so it's more limited". (b) CPM path from SCLK_A or MPLL through a fractional M/N divider (M ≤ 512, N ≤ 8192) chosen by continued-fraction best rational approximation; the function returns the *achieved* rate, i.e. the result is generally an approximation, not exact. — [Rockbox aic-x1000.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/aic-x1000.c)
- The HiBy R3 (X1000) uses dual crystal oscillators at 45.1584 MHz and 49.152 MHz; the R3 II listing describes two independent active oscillators at the same frequencies. — [Headfonia HiBy R3 review](https://www.headfonia.com/review-hiby-audio-r3/5), [Linsoul R3II listing](https://www.linsoul.com/products/hiby-r3ii-2025)
- HiBy OS DSD modes: D2P (convert to PCM), DoP, and Native. On coaxial, Native and DoP are both sent as DoP because S/PDIF has no native DSD; on USB, Native falls back to DoP if the attached DAC lacks native DSD. HiBy also notes coax and USB out share the Type-C port. — [HiBy guide, DSD](https://guide.hiby.com/en/docs/question/common/dsd)
- The X1000 programming manual (Jan 2016) has an internal CODEC register section and digital-microphone material. I could not read its body text. — [X1000 Programming Manual PDF](https://cdn.hackaday.io/files/1855627939084608/X1000_PM_20160113.pdf)
- FiiO M3K (X1000/E) uses the SoC's internal codec only for the microphone ADC; playback goes to an external AK4376 over I2S. — [Rockbox audiohw-fiiom3k.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/fiiom3k/audiohw-fiiom3k.c)

### Inferences
- "32-bit" in vendor specs is a container/USB claim: the AIC itself cannot emit more than 24 significant bits per sample. Over the on-board I2S path the bit-perfect ceiling is 24-bit. Rates above 192 kHz and "DSD256" are almost certainly USB-out or DoP figures, not I2S capabilities of the on-board path.
- Because the 2019 V1 is a coax transport and the AIC has an S/PDIF transmitter block, the coax output is probably driven by the SoC's own S/PDIF transmitter, in which case S/PDIF clock quality depends entirely on which clock feeds the AIC (PLL-fractional versus an external audio oscillator). This is a guess until the board is inspected.
- The iXBT description of the AK4377ECB as having a "built-in oscillator" suggests the V1-A may clock the DAC from its own crystal with the DAC as I2S master and the SoC AIC as slave **(unverified background: the AK4377 family supports a crystal-oscillator/master mode)**. If so, sample-rate switching is done by reprogramming the DAC, not the SoC PLL, and the SoC PLL accuracy problem disappears.
- If the board has no audio oscillators and relies on the SoC PLL, exact 44.1 kHz and 48 kHz family rates may not both be reachable from one PLL setting; Rockbox's approach is a best rational approximation. That is "bit-perfect" in data terms but not clock-exact.
- DSD on this hardware: the AIC has no DSD mode, so native DSD to an on-board DAC is not available through the AIC. DoP is just 24-bit PCM frames at 176.4 kHz (DSD64) or 352.8 kHz (DSD128), so DoP to an external USB DAC is a pure userspace framing job; DoP over coax is limited by the S/PDIF rate ceiling.

### Gaps
- I could not read the X1000 datasheet/programming-manual AIC chapter (PDF fetch returned empty), so maximum supported sample rate of the AIC and S/PDIF transmitter, the internal codec's DAC resolution, and DMIC/PCM interface details are not confirmed from the primary source.
- No source states the oscillator arrangement, DAC master/slave arrangement or S/PDIF transmitter used on the V1 or V1-A boards.
- I found no source saying whether any HiBy OS X1000 player does true native DSD to its on-board DAC, and how (it would need a path other than the AIC).

---

## 2. Linux ALSA SoC drivers: mainline versus vendor, and DAC codec drivers

### Takeaway
Mainline Linux has had X1000 support in `sound/soc/jz4740/jz4740-i2s.c` since mid-2023 (compatible `ingenic,x1000-i2s`), written by the same developer who wrote the Rockbox X1000 port. Mainline also carries an AK4375-family codec driver and a CS43130-family driver, but direct AK4377 and CS43131 coverage must be checked in the source before relying on them.

### Cited Findings
- "ASoC: jz4740-i2s: Add support for X1000 SoC" by Aidan MacDonald was applied to ASoC for-next in May 2023 (commit bb1b282da4be); companion patches added `ingenic,x1000-i2s` to the AIC binding and an AIC node to the X1000 device tree with clocks named "aic" and "i2s". — [LKML patch](https://lkml.iu.edu/hypermail/linux/kernel/2305.1/01845.html), [applied notice](https://lkml.iu.edu/hypermail/linux/kernel/2305.1/03951.html), [commit mirror](https://tangled.org/tjh.dev/kernel/commit/bb1b282da4be8af998de7b5a2c600af6ef01aa4f)
- A 2022 eleven-patch cleanup of jz4740-i2s (regmap conversion, **S20/S24 sample formats, continuous sample rates**) was done as preparation for a new SoC. — [LKML cleanup series](https://lkml.iu.edu/hypermail/linux/kernel/2207.0/06732.html)
- HiBy's X1000 players run a vendor **Linux 3.10.14** kernel. — [HiBy guide](https://guide.hiby.com/en/docs/products/audio_player)
- Mainline `sound/soc/codecs/ak4375.c` (Vincent Knecht, merged from a December 2021 series) is an I2C codec driver; its header defines `DEVICEID_AK4377 0x03` alongside the AK4375 IDs. — [LKML AK4375 patch](https://lkml.iu.edu/hypermail/linux/kernel/2112.2/04529.html), [Debian source copy of ak4375.c](https://sources.debian.org/src/linux/6.12.74-2/sound/soc/codecs/ak4375.c)
- Mainline has `sound/soc/codecs/cs43130.c` / `cs43130.h`. — [kernel codecs directory mirror](https://upd.dev/kernel/linux/src/branch/master/sound/soc/codecs)
- A mainline generic-PHY driver covers the USB OTG PHY in JZ4770, JZ4775, JZ4780, **X1000**, X1830 and X2000. — [kernel commit mirror](https://tangled.org/tjh.dev/kernel/commit/31de313dfdcf6971b0a1c30f86eabaa1eede74b3)

### Inferences
- A device-ID constant in ak4375.c does not prove AK4377 is accepted at probe; the driver may only whitelist AK4375/AK4375A. Expect to add an AK4377 compatible/ID and possibly register differences, or fall back to option two below.
- **(unverified background)** I believe cs43130.c's match table covers CS43130, CS4399, CS43131 and CS43198; if true the 2025 Variations V1's DAC has a mainline driver, though a dual-DAC balanced topology needs board-specific glue.
- Userspace codec control is a legitimate fallback: describe the DAC to ALSA as a dummy/`simple-audio-card` codec so the AIC produces I2S, and have the Rust audio daemon write the DAC's registers over `/dev/i2c-N` (power-up, clock mode, volume, mute, filter). Rockbox's codec drivers are the register-sequence reference. This keeps the kernel simple and puts pop-suppression sequencing in code the project controls.
- Mainline jz4740-i2s almost certainly does not drive the AIC's S/PDIF transmitter block **(unverified)**; if the 2019 V1's coax output comes from that block, a new ASoC DAI or an extension to the driver has to be written, using the vendor 3.10 kernel source and the programming manual as references. For the transport model this is the single most important driver gap.
- Whether mainline's X1000 clock driver exposes the fractional I2S divider well enough for all rate families, and whether the mainline driver supports AIC slave mode against a DAC-master clock, must be checked in source.

### Gaps
- I did not open the current mainline `jz4740-i2s.c`, `ak4375.c` or `cs43130.c` to confirm supported formats, slave mode, S/PDIF, or exact device match tables.
- I found no public vendor 3.10 kernel source tree for the TempoTec players specifically; HiBy/Ingenic SDK trees exist in the wild but were not located or verified this session.
- Mainline dwc2 glue for X1000 (compatible string, role switching) was not confirmed this session.

---

## 3. How Rockbox's native X1000 port drives audio (reference implementation)

### Takeaway
Rockbox's `firmware/target/mips/ingenic_x1000` is a compact, readable reference: AIC in I2S master mode with MCLK at 256×fs (128×fs at 176.4 kHz and above) from the SoC clock tree, DMA-fed FIFO, 24-bit samples in 32-bit words, and a rate-change sequence that stops the bit clock, reprograms the divider and DAC, then restarts. It is GPL code, so it should be read for sequences rather than copied into differently-licensed code.

### Cited Findings
- Native X1000 targets include the FiiO M3K, Shanling Q1 and Eros Q (native); shared SoC files include `aic-x1000.c`, `pcm-x1000.c`, `clk-x1000.c`, `usb-x1000.c`, `sdmmc-x1000-common.c`, with per-device subdirectories. — [Rockbox ingenic_x1000 tree](https://github.com/Rockbox/rockbox/tree/master/firmware/target/mips/ingenic_x1000)
- M3K init: AIC set to external codec, I2S master, master clock enabled; I2C at 400 kHz; `ak4376_open()`; then clock and DAC frequency mode set. The AK4376 has a GPIO power-down pin. — [Rockbox audiohw-fiiom3k.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/fiiom3k/audiohw-fiiom3k.c)
- M3K rate change: disable I2S bit clock → `aic_set_i2s_clock(X1000_CLK_SCLK_A, freq, mult)` with `mult = freq >= 176.4k ? 128 : 256` → program AK4376 frequency mode → re-enable bit clock. The file itself contains no explicit mute during the change. — [Rockbox audiohw-fiiom3k.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/fiiom3k/audiohw-fiiom3k.c)
- PCM path: a dedicated DMA channel with a descriptor chain writes to the AIC data register; TX FIFO threshold 16; either packed stereo 16-bit, or (when native bit depth > 16 and no hardware volume in the sink) **stereo 24-bit in 32-bit DMA transfers**. Underruns are only counted. Stopping drains the FIFO and the source warns: "on targets with >16bit samples, flushing the fifo may result in swapping l and r channels!" — [Rockbox pcm-x1000.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/pcm-x1000.c)
- Volume on the M3K is applied through `ak4376_set_volume()` (codec driver), with filter roll-off and a power mode (default high power) also set in the codec. — [Rockbox audiohw-fiiom3k.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/fiiom3k/audiohw-fiiom3k.c)
- Shanling Q1 native port is based on the M3K port ("very similar hardware"); a review lists the Q1's DAC as ESS ES9218P. — [Head-Fi Q1 thread](https://www.head-fi.org/threads/shanling-q1-retro-styled-portable-hi-fi-music-player.920927/post-16783835), [Rockbox commit history mirror](https://git.lenord.me/devs/foxbox/commits/commit/e8faf2f2adeb9066de3c968a57803bb262f61ee1/firmware/target/mips)
- Rockbox X1000 code is still being maintained (commits dated January–February 2026). — [Rockbox mirror commit list](https://git.lenord.me/len0rd/rockbox/src/commit/c458f4663cdc2398a2514aabde2386d0d1391e74)
- Newer HiBy-platform devices (HiBy R1, R3 Pro II, Hidizs AP80 Pro Max) have experimental/unstable Rockbox ports; no TempoTec V1 port is listed. — [HiFi Oasis Rockbox page](https://www.hifioasis.com/dap-project/rockbox/)

### Inferences
- The L/R swap warning matters for DACOS: with 24-bit frames, flushing or underrunning the AIC FIFO mid-frame can desynchronise channels. The audio daemon should never let the ALSA device underrun silently, and should stop/prepare the PCM cleanly on rate changes rather than dropping frames.
- Pop suppression is codec-specific and lives in Rockbox's `firmware/drivers/audio/ak4376.c` (not read this session); expect the usual order: soft-mute DAC → stop clocks → reprogram → restart clocks → wait for DAC lock → unmute.
- Rockbox has no V1/V1-A port, so GPIO numbers, I2C bus and DAC address for the TempoTec boards must come from the stock firmware's kernel/board file or by probing.

### Gaps
- I did not read Rockbox's AK4376 or ES9218 codec drivers, so exact register sequences are not summarised here.
- No Rockbox AK4377 driver was confirmed to exist.

---

## 4. Decoding performance on a 1 GHz single-core MIPS32

### Takeaway
Real-time decoding of every listed format, including 24-bit/192 kHz FLAC, should fit comfortably on a 1 GHz XBurst with a hardware FPU, but this is an extrapolation: there is no published `symphonia` benchmark on MIPS, and its published numbers rely on SIMD auto-vectorisation that the X1000 will not get. A measurement on the target (or under QEMU plus a real-board sanity check) is the first engineering task.

### Cited Findings
- X1000 has a double-precision hardware FPU. — [CNX Software](https://www.cnx-software.com/2015/09/22/ingenic-x1000-mips-processor-and-x1000-phoenix-board-target-iot-and-embedded-applications/)
- Rockbox fixed-point decoders, "MHz needed for real time" at 16-bit/44.1 kHz: FLAC about 7–13 MHz on ARM9-class cores (7.16/7.76 on AS3525v2; 10.48/12.96 on i.MX233) and 12.85–19.95 on ColdFire; MP3 about 25–33 MHz on ARM9 and **53–57 MHz on the MIPS Ingenic JZ4732**; AAC-LC 49–51 MHz on JZ4732; HE-AAC 155 MHz on JZ4732; ALAC about 33–40 MHz on ARM9 (102 MHz on i.MX233); Vorbis 41–42 MHz on JZ4732; Opus 128k about 34–38 MHz on ARM9; APE c1000–c3000 about 40–106 MHz and c4000 about 220–240 MHz. The page has no X1000 row and no FLAC figure for MIPS. — [Rockbox CodecPerformanceComparison](https://www.rockbox.org/wiki/CodecPerformanceComparison)
- Symphonia versus FFmpeg, single thread, Raspberry Pi 4B (Cortex-A72 @ 1.5 GHz): FLAC 16/44.1 relative 1.04, FLAC 24/48 0.96, FLAC 24/96 0.96, ALAC 16/44.1 0.81, ALAC 96/32 0.88, MP3 128k 1.07, MP3 320k 0.95, AAC-LC 1.25–1.27, Vorbis 1.12 (below 1.00 means Symphonia is faster). On x86 and Apple M1 FLAC is 0.51–0.74. — [Symphonia BENCHMARKS.md](https://github.com/pdeljanov/Symphonia/blob/master/BENCHMARKS.md)
- Those benchmarks were built with `-C target-cpu=native` and SIMD enabled on Rust 1.67; the author states Symphonia "relies heavily on auto-vectorization", that compiler version may strongly affect results, that only a couple of files per codec were tested, and that performance of some decoders varies widely by architecture. File durations are not given, so real-time multiples cannot be computed. Last updated 3 Feb 2023. — [Symphonia BENCHMARKS.md](https://github.com/pdeljanov/Symphonia/blob/master/BENCHMARKS.md)
- A 2014 Opus thread reports very slow *encoding* on a 400 MHz MIPS 24k soft-float chip even with fixed-point enabled, a caution about MIPS performance assumptions. — [Opus mailing list](https://lists.xiph.org/pipermail/opus/2014-April/002597.html)

### Inferences
- Scaling Rockbox's FLAC figure: 24/192 carries about 4.35× the samples of 16/44.1 and needs wider arithmetic, so roughly 50–100 MHz-equivalent for a well-optimised integer decoder, i.e. about 5–10% of a 1 GHz core. Symphonia is at parity with FFmpeg on ARM without being hand-tuned for MIPS, so a planning figure of **10–25% CPU for 24/192 FLAC and low single digits for CD FLAC** is reasonable. FLAC decoding is integer-only, so the FPU is irrelevant for it.
- MP3, AAC and Vorbis in Symphonia use floating-point transforms. The hardware FPU makes that viable (soft-float would not be), but XBurst FPU throughput is modest; expect perhaps 5–15% CPU for MP3/AAC-LC at 44.1 kHz. Build with a hard-float MIPS32r2 target; a soft-float toolchain would be a serious mistake.
- No SIMD: LLVM does not target Ingenic's MXU extensions **(unverified background)**, so all the vectorised paths fall back to scalar code.
- Fallbacks if measurements disappoint: `claxon` (pure-Rust FLAC only) is a candidate but I found no benchmark comparing it with Symphonia this session; libFLAC through FFI is the conservative option and is plain C with good scalar performance. For MP3 a fixed-point C decoder (libmad, as Rockbox uses) through FFI is the known-good choice on FPU-weak MIPS.
- Output conversion matters as much as decoding: decode FLAC to `i32` and write straight into the ALSA mmap area. Avoid any path that goes through `f32` (24-bit integers survive `f32` exactly, but it wastes CPU and invites accidental dither/scaling).
- HE-AAC and high-compression APE are the formats most likely to be marginal; treat them as optional. **(unverified background)** Symphonia's AAC decoder is LC-only, and Symphonia has no DSD (DSF/DFF) reader, so those need separate handling if wanted.

### Gaps
- No direct benchmark of Symphonia, claxon or libFLAC on any MIPS32 or XBurst core was found.
- No Rockbox codec-performance row exists for X1000 devices.
- Rust's support tier and toolchain status for `mipsel-unknown-linux-*` in late 2026 was not checked here (toolchain is presumably covered by another researcher); it directly affects whether Symphonia builds cleanly.

---

## 5. Memory: buffering and decode-ahead with 32–64 MB total RAM

### Takeaway
Whole-track PCM buffering is impossible for hi-res on this device; the design should buffer **compressed** data in a few megabytes and keep only one to two seconds of decoded PCM. All sizing below is my arithmetic, not sourced measurement.

### Cited Findings
- X1000 family memory is 32 MB or 64 MB LPDDR in package. — [Wikipedia, Ingenic Semiconductor](https://en.wikipedia.org/wiki/Ingenic_Semiconductor)
- The 2025 Variations V1 (X1600E class) is listed with 64 MB. — [HiFi Oasis DAP database](https://www.hifioasis.com/dap/tempotec-variations-v1/)
- Rockbox's M3K port notes that it is "optimized for speed and memory usage", and Rockbox plays hi-res on these 32/64 MB devices with a streaming buffer. — [Head-Fi M3K thread](https://www.head-fi.org/threads/fiio-m3k-probably-the-most-cost-effective-hi-res-music-player-discrete-hifi-dac-chip-supports-up-to-384k-32b.884864/page-31)

### Inferences
- PCM cost in 32-bit containers: 24/192 stereo is 1.536 MB/s; 24/96 is 0.768 MB/s; 16/44.1 (as S16) is 0.176 MB/s. A five-minute 24/192 track would be about 460 MB decoded, hence the redesign.
- Compressed cost: FLAC 24/192 is typically around 0.6–0.8 MB/s and CD FLAC around 0.1 MB/s. A 4–8 MB compressed read-ahead buffer therefore holds roughly 6–12 s of 24/192 or 40–80 s of CD audio.
- Suggested structure: (1) an SD reader thread that fills a compressed ring in large bursts (for example refill when below 25%), letting the card and its clock idle between bursts; (2) a decoder thread feeding a small lock-free single-producer/single-consumer PCM ring of about 0.5–2 s; (3) an output thread writing ALSA periods. Scale buffers by total RAM (for example 2 MB compressed on 32 MB systems, 8 MB on 64 MB).
- Gapless needs the *next* track's first packets pre-read before the current one ends, which is cheap with a compressed buffer.
- Prefer an explicit buffer over relying on the kernel page cache, so memory use is bounded and predictable; lock the audio daemon's hot memory (`mlockall`) and run the output thread at a real-time priority, since there is no swap and one core.
- Burst reading saves little energy unless the SD host controller and card actually enter a low-power state between bursts; verify on hardware.

### Gaps
- No measured RAM budget for a mainline kernel plus Rust userspace on X1000 was found; the free memory available to the audio daemon is unknown until the system boots.
- No data on SD card idle power on this board.

---

## 6. Bit-perfect rules on this hardware

### Takeaway
Bit-perfect here means: open the ALSA `hw:` device directly, negotiate the track's native rate and a format the AIC really supports (16-bit, or 24-bit in a 32-bit word), never let a plug/dmix/softvol layer in, and do volume in the DAC's own registers. On the pure-transport V1 there is no analog volume at all, so any volume control is either absent (fixed output, the purist answer) or an explicit, labelled digital attenuation.

### Cited Findings
- AIC sample sizes are 8/16/18/20/24 bit; Rockbox sends 24-bit samples in 32-bit DMA words or packed 16-bit. — [Rockbox aic.h](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/x1000/aic.h), [Rockbox pcm-x1000.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/pcm-x1000.c)
- Mainline jz4740-i2s gained S20/S24 formats and continuous sample rates in the 2022 cleanup. — [LKML cleanup series](https://lkml.iu.edu/hypermail/linux/kernel/2207.0/06732.html)
- Rockbox changes rate by stopping the bit clock, reprogramming the clock and DAC, and restarting. — [Rockbox audiohw-fiiom3k.c](https://raw.githubusercontent.com/Rockbox/rockbox/master/firmware/target/mips/ingenic_x1000/fiiom3k/audiohw-fiiom3k.c)
- The 2019 V1 has no DAC; the V1-A has a 100-step volume control in HiBy OS on an AK4377ECB. — [iXBT V1](https://www.ixbt.com/live/comments/525305), [iXBT V1-A](https://www.ixbt.com/live/comments/592227)
- bluez-alsa documents its own resampler options, i.e. the Bluetooth path is inherently not bit-perfect. — [bluez-alsa repository](https://github.com/Arkq/bluez-alsa)

### Inferences
- Format rule: offer `S16_LE` for 16-bit sources and `S24_LE` (24 significant bits, low-justified in a 32-bit word) for 24-bit sources if the driver exposes it; if only `S32_LE` appears, shift left by 8 and confirm the driver sets the AIC to 24-bit. Never pad 16-bit to 24-bit unless the device refuses S16, and if padding is needed it is still lossless.
- Rate rule: use `hw_params` with the exact source rate and resampling disabled; if the device rejects a rate, fail visibly or use an explicitly-labelled resampler rather than silently converting.
- Gapless rule: keep the PCM open across tracks when rate/format/channels match and feed the next track's first sample directly after the previous track's last (honouring encoder delay/padding for MP3/AAC). When the format changes, drain, soft-mute, re-prepare, unmute; a short gap there is unavoidable on any hardware.
- Volume on V1-A: write the AK4377's digital/analog volume registers over I2C (or via the ALSA mixer control if the codec driver is used). This is "hardware volume" and keeps the PCM stream untouched.
- Volume on the transport V1: recommended default is fixed full-scale output with volume disabled for coax/USB. Offer an opt-in software attenuator (32-bit integer or float math with TPDF dither to the output width) clearly marked as not bit-perfect. For USB DACs that expose a UAC volume feature unit, drive that mixer control instead, which keeps the stream bit-perfect.
- ReplayGain is a gain change, so it breaks bit-perfection by definition. Options: apply it through the DAC's hardware volume on the V1-A (stream stays bit-perfect, analog level changes), or as the opt-in digital attenuator on the transport. Show a "bit-perfect" indicator in the UI that is only lit when rate, format and gain are all untouched.
- A cheap verification method: play a DTS-CD or DoP test file into an external decoder/DAC over coax or USB; if it locks, the path is bit-exact.

### Gaps
- Which formats the mainline X1000 I2S driver actually advertises on this board (S24_LE versus S24_3LE versus S32_LE) needs to be read from `hw_params` on the device.
- AK4377 register map/volume behaviour was not read this session.

---

## 7. USB: gadget DAC mode, host digital out, file transfer, role switching

### Takeaway
All three USB roles are achievable in principle on the single OTG port, but USB DAC mode effectively requires a modern kernel: the UAC2 gadget only gained a proper asynchronous feedback endpoint around Linux 5.14, and without it Windows and macOS hosts refuse to enumerate the device. The stock firmware already proves the hardware can do USB DAC, USB audio out, and storage.

### Cited Findings
- V1-A stock USB functions: card reader, USB DAC (driverless on Linux/macOS, vendor driver on Windows), charge-only, and digital transport to an external DAC, all on one USB-C port. — [iXBT V1-A](https://www.ixbt.com/live/comments/592227)
- The 2019 V1 exposes "Audio" and "Dock" USB modes and can feed a USB DAC. — [iXBT V1](https://www.ixbt.com/live/comments/525305)
- A 2020–2021 series (Ruslan Bilovol) added feedback-endpoint support and a `c_sync` attribute to the UAC2 gadget so it can report its real clock to the host; before that the capture path used an async ISO OUT endpoint with no feedback endpoint, and "on Windows or macOS the UAC2 gadget isn't enumerated due to missing feedback endpoint". `c_sync` is present in `f_uac2.c` at v5.14-rc6. — [Jerome Brunet, linux-usb](https://lore.kernel.org/r/20210430142625.357152-1-jbrunet@baylibre.com), [LKML Aug 2021 thread](https://lkml.iu.edu/hypermail/linux/kernel/2108.2/07905.html)
- Reverts of the feedback implementation were proposed in August 2021 after a crash report (premature freeing of the feedback request); a reported workaround was `echo "adaptive" > functions/uac2.usb0/c_sync`. — [lore revert thread](https://lore.kernel.org/lkml/87mtp65ash.fsf@kernel.org/T/)
- Mainline has a generic PHY driver for the X1000 USB OTG PHY. — [kernel commit mirror](https://tangled.org/tjh.dev/kernel/commit/31de313dfdcf6971b0a1c30f86eabaa1eede74b3)
- HiBy's vendor kernel on X1000 is 3.10.14. — [HiBy guide](https://guide.hiby.com/en/docs/products/audio_player)
- The Rockbox X1000 port has its own USB device driver (`usb-x1000.c`), i.e. device-mode register behaviour is documented in readable code. — [Rockbox ingenic_x1000 tree](https://github.com/Rockbox/rockbox/tree/master/firmware/target/mips/ingenic_x1000)

### Inferences
- USB DAC mode (gadget): use configfs `f_uac2` on a recent mainline kernel with asynchronous OUT plus feedback. The daemon reads from the gadget's ALSA capture device and writes to the DAC's `hw:` device. Because the DAC clock (not the host) is master, the daemon should steer the gadget's feedback value from the output buffer fill level (newer kernels expose a rate-shift control on the gadget card for this **(unverified background)**), so there is no resampling and the path stays bit-perfect. On a vendor 3.10 kernel this is not realistically available without backporting.
- For the pure-transport V1, "USB DAC mode" means USB-in to coax S/PDIF-out bridging; same structure, the sink is the S/PDIF device.
- USB host digital out: `snd-usb-audio` on dwc2 host mode gives a second ALSA card; the same bit-perfect rules apply and the USB DAC's own clock is master. Risks are dwc2 host-mode isochronous scheduling quality on this core and whether the board can source 5 V on VBUS (it must have a boost/OTG supply since the stock firmware supports USB DACs; current capability unknown). High-speed isochronous at 384 kHz and above on a 1 GHz single core is the stress case.
- File transfer: `f_mass_storage` exporting the SD card block device is simplest but requires unmounting the card locally while exported. MTP avoids that but needs a userspace responder through FunctionFS; a Rust implementation would have to be written or a small C responder (for example umtprd) used.
- Role switching: a single dwc2 port can be flipped between host and peripheral (ID pin/Type-C CC detection or a forced-mode switch) and gadget functions can be re-composed through configfs at runtime; a small "USB mode manager" in the system daemon should own this (charge-only / storage / DAC / host). Mainline dwc2 support for the X1000 glue was not confirmed this session.

### Gaps
- Exact kernel release where UAC2 feedback landed and its current stability were not confirmed beyond "present by 5.14-rc6 with fixes under discussion".
- Mainline dwc2 compatible string and dual-role behaviour on X1000; VBUS boost control GPIO and current limit on the V1 boards; whether the board uses a Type-C controller chip or simple ID detection.
- No data on dwc2 isochronous performance on X1000 at high sample rates.

---

## 8. Bluetooth: hardware, codecs, and what open software can do

### Takeaway
The realistic open stack is BlueZ plus BlueALSA (bluez-alsa) with C codec libraries, controlled from Rust; a community HiBy R1 project already does exactly this with LDAC, aptX HD, aptX and SBC on a sibling HiBy-platform MIPS player. There is no Rust-native stack that does classic Bluetooth audio, HiBy's UAT codec is not available, and the Bluetooth chip in the V1/V1-A is unidentified, which is the main hardware unknown.

### Cited Findings
- V1-A: Bluetooth 4.0, two-way, LDAC/aptX/AAC. 2019 V1: LDAC and aptX, usable as a player for Bluetooth headphones. 2025 Variations V1: Bluetooth 5.1, SBC/AAC/aptX/LDAC/UAT, two-way. — [iXBT V1-A](https://www.ixbt.com/live/comments/592227), [iXBT V1](https://www.ixbt.com/live/comments/525305), [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- UAT is HiBy's in-house codec. — [Headfonics HiBy R2 review](https://headfonics.com/hiby-r2-review/)
- No teardown naming the Bluetooth chip in any HiBy OS X1000 player was found. The only hint is an unverified Head-Fi post about the TempoTec V3 saying the chip appeared to be Qualcomm/CSR. — [Head-Fi V3 thread](https://www.head-fi.org/threads/tempotec-v3-dap-small-powerful-functional-with-hiby-os.971088/page-26)
- BlueALSA is a lightweight Bluetooth audio backend (A2DP, HFP, HSP) designed for low-power dedicated audio systems, acting as a proxy between BlueZ and ALSA; SBC is mandatory and AAC, aptX, LDAC and others are compile-time options; `--ldac-quality` and LDAC adaptive bit rate are supported; the daemon can be limited to `-p a2dp-source -p a2dp-sink`. — [bluez-alsa repository](https://github.com/Arkq/bluez-alsa), [bluealsa(8) man page](https://manpages.debian.org/unstable/bluez-alsa-utils/bluealsa.8.en.html), [systemd integration wiki](https://github.com/arkq/bluez-alsa/wiki/Systemd-integration)
- BlueALSA allocates memory per device and releases it when the HCI interface is removed (maintainer's answer to a suspected leak report from an embedded user). — [bluez-alsa discussion 624](https://github.com/arkq/bluez-alsa/discussions/624)
- A community project runs Rockbox on the HiBy R1 with Bluetooth through **BlueALSA**, negotiating LDAC → aptX HD → aptX → SBC; LDAC needs on-device `libldac` and a BlueALSA build with `--enable-ldac`; it is described as experimental with occasional pairing/routing problems. The HiBy R1 is an Ingenic X1600E (MIPS32) device. — [hiby-r1-rockbox-bt](https://github.com/bidhata/hiby-r1-rockbox-bt), [GitHub topic: hiby](https://github.com/topics/hiby)
- AOSP `libldac` is an LDAC **encoder** contribution; the source tree contains fixed-point files (`fixp_ldac.h`, `func_fixp_ldac.c`) and a `_32BIT_FIXED_POINT` build switch. — [AOSP libldac commit](https://android.googlesource.com/platform/external/libldac/+/02763805b5a65d43f6fd6128dfb2a4f1325cd9d5%5E1..02763805b5a65d43f6fd6128dfb2a4f1325cd9d5/), [AOSP libldac src](https://android.googlesource.com/platform/external/libldac/+/refs/heads/simpleperf-release/src/)
- Debian's bluez-alsa changelog notes LDAC only supports little-endian. — [Debian bluez-alsa changelog](https://metadata-backend.ftp-master.debian.org/changelogs/main/b/bluez-alsa/stable_changelog)
- aptX: `libfreeaptx` (LGPL-2.1+) is a fork of `libopenaptx` 0.2.0 made after an upstream licence change in 0.2.1; Gentoo describes that change as a move to GPL-3+ intended to cause incompatibility and masks 0.2.1+; libfreeaptx is API-compatible. BlueALSA recommends `--with-libopenaptx` or `--with-libfreeaptx`. — [libfreeaptx](https://github.com/iamthehorker/libfreeaptx/), [Gentoo libopenaptx](https://packages.gentoo.org/package/media-libs/libopenaptx), [bluez-alsa install wiki](https://github.com/arkq/bluez-alsa/wiki/Installation-from-source)
- The Arkq/openaptx README states aptX algorithms are patented and that building/redistributing binaries is forbidden under the proprietary licence; an openSUSE thread cites patent EP0398973B1 without establishing expiry. — [Arkq/openaptx](https://github.com/Arkq/openaptx), [openSUSE factory thread](https://lists.opensuse.org/archives/list/factory@lists.opensuse.org/thread/E4POCRFIANNJPIXT4QYI245O3RSPVBW3)
- Rust options: `bluer` is the official Rust binding **for BlueZ** (requires the BlueZ daemon), supports classic and LE with RFCOMM/L2CAP sockets, and says some classic functionality is still missing; TrouBLE (embassy-rs) is explicitly a **BLE-only** host with no classic/A2DP mention; Google's Bluetooth repository has a `rust/` directory. No Rust A2DP implementation was found. — [bluer docs](https://docs.rs/crate/bluer/latest), [embassy-rs/trouble](https://github.com/embassy-rs/trouble), [Google bluetooth rust tree](https://bluetooth.googlesource.com/bluetooth/+/refs/heads/main/rust/)

### Inferences
- Architecture: HiBy OS implements LDAC/UAT on the SoC, so the Bluetooth chip is almost certainly a plain HCI controller (UART-attached, possibly part of a Wi-Fi/BT combo on the 2025 model) with the host stack and codecs in Linux. That is the favourable case for BlueZ. Bring-up then needs: the correct UART and baud rate, an enable/reset GPIO and 32 kHz clock, the vendor's firmware/patch blob, and the right attach method (in-kernel `hci_uart` serdev drivers for Broadcom/Realtek/Qualcomm on a modern kernel, or `btattach`/vendor `hciattach` variants). All of these are discoverable from the stock rootfs (init scripts, `/lib/firmware`, kernel config).
- Codec feasibility as an A2DP **source** (player → headphones): SBC trivial; aptX/aptX HD are light ADPCM-style codecs and should be cheap; LDAC at 990 kbps is the heaviest, but the R1 project shows it working on a comparable Ingenic MIPS, and the X1000 is little-endian so the endianness limit does not bite. Build libldac and check whether the fixed-point switch helps on XBurst; drop to 660 kbps or adaptive if CPU or RF link is marginal. AAC encoding through fdk-aac is the most CPU-hungry mainstream option and has an awkward licence; treat as optional.
- As an A2DP **sink** (phone → player, "Bluetooth DAC mode"): SBC, AAC (fdk-aac decode) and aptX decode are available in open libraries. **(unverified background)** The AOSP library is encode-only, so LDAC *receive* depends on a separate reverse-engineered decoder of uncertain quality/licence; plan for LDAC transmit only at first.
- UAT cannot be supported (proprietary, no open implementation found). LE Audio/LC3 is irrelevant on a Bluetooth 4.0 controller.
- Licensing for a personal, non-commercial, non-distributed build: libfreeaptx (LGPL) and libldac (Apache-2.0 per AOSP **(unverified)**) are fine to link; the aptX patent position is unresolved in the sources, and LDAC/aptX certification/branding is not available to a hobby build. Avoid libopenaptx ≥ 0.2.1.
- PipeWire: I found no footprint figures, but a PipeWire + WirePlumber session alongside BlueZ on 32–64 MB with one core is not a sensible fit and adds a mixing graph that works against bit-perfect goals. BlueALSA exists precisely for this niche. Consider it out of scope.
- Rust integration: write the daemon in Rust and talk to `bluetoothd` and `bluealsad` over D-Bus (for example with `zbus`, or `bluer` for pairing/discovery); send audio by writing PCM to BlueALSA's PCM FIFO/D-Bus-provided file descriptor rather than through alsa-lib plugins. The C pieces are then: BlueZ, bluez-alsa, libsbc, libldac, libfreeaptx, optionally fdk-aac, plus a D-Bus daemon (dbus-broker or dbus-daemon). A pure-Rust classic stack (HCI/L2CAP/AVDTP/AVRCP/SDP) would be a large multi-month project of its own.
- RAM: expect a few megabytes each for `bluetoothd`, `bluealsad` and the D-Bus daemon; start them only when Bluetooth is switched on, and stop them (and power the controller down) otherwise.
- The Bluetooth path is never bit-perfect; resample only if the negotiated codec rate differs from the track (LDAC supports 44.1/48/88.2/96 kHz, so often no resampling is needed).

### Gaps
- **Bluetooth chip identity for V1/V1-A is unknown.** No teardown or FCC data found.
- No measured CPU cost for libldac (float or fixed) on MIPS, and no measured RSS for bluealsad/bluetoothd on a 64 MB system.
- BlueZ's minimum kernel requirements versus a vendor 3.10 kernel were not checked; this is another argument for a modern kernel.
- Whether the stock firmware's Bluetooth host stack is BlueZ or a proprietary one (which affects how much can be learned from it) is unknown.
- Status of Google's Rust Bluetooth code (whether it implements A2DP and runs outside Android/ChromeOS) was not examined.

---

## 9. Does the V1 have Wi-Fi?

### Takeaway
For the 2019 V1 and V1-A, no source mentions Wi-Fi at all, so the working assumption is **no Wi-Fi**; the 2025 "Variations V1" **does** have 2.4 GHz Wi-Fi 4. This is another reason the device identity question in section 0 must be settled first.

### Cited Findings
- Neither the 2019 V1 review nor the V1-A review mentions Wi-Fi among features or settings. — [iXBT V1](https://www.ixbt.com/live/comments/525305), [iXBT V1-A](https://www.ixbt.com/live/comments/592227)
- The 2025 Variations V1 has Wi-Fi 4, 2.4 GHz only, used for Tidal and Qobuz. — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)

### Inferences
- On the 2019 models: no network means no streaming, no network time, no over-the-air updates, and no SSH for development; updates and debugging go through SD card, USB gadget (serial/ethernet-over-USB is worth enabling for development) and the UART.
- On the 2025 model: the Wi-Fi/Bluetooth are probably one combo module, which changes Bluetooth bring-up (shared enable lines, coexistence, SDIO for Wi-Fi) and adds a Wi-Fi driver/firmware dependency.

### Gaps
- No explicit manufacturer statement "no Wi-Fi" for the 2019 models was found; absence is inferred from reviews.

---

## 10. Power: battery life, frequency scaling, what dominates

### Takeaway
Stock HiBy OS gives roughly 25 hours on the 1000 mAh transport V1 and roughly 15 hours on the 1200 mAh V1-A, which implies the digital platform idles at about 40 mA while playing and the DAC/amp roughly doubles that. Rockbox on sibling X1000 devices is reported as about equal to stock, not dramatically better, so a from-scratch Linux system should treat matching stock as the goal.

### Cited Findings
- 2019 V1: 1000 mAh, manufacturer claim of more than 25 hours. V1-A: 1200 mAh, about 15 hours wired, about 25 hours over Bluetooth. — [iXBT V1](https://www.ixbt.com/live/comments/525305), [iXBT V1-A](https://www.ixbt.com/live/comments/592227)
- 2025 Variations V1: 1400 mAh, measured 12.5 h (3.5 mm) and 10 h (4.4 mm). — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- FiiO M3K (X1000E + AK4376A) on stock firmware: rated more than 24 h playback and more than 38 days standby; one reviewer measured 21 h near maximum volume. Reviewers credit the low-power AK4376A and X1000E. — [FiiO M3K parameters](https://fiio.com/m3k_parameters), [Headfonics M3K review](https://headfonics.com/fiio-m3k-review/)
- Rockbox versus stock on the Shanling Q1: one user found battery life "not noticeably better" than Shanling's firmware, another said HiBy OS was better; Rockbox computes runtime from measured battery current on the M3K/Q1, with a noisy estimate. — [Head-Fi Q1 thread](https://www.head-fi.org/threads/shanling-q1-retro-styled-portable-hi-fi-music-player.920927/post-17599562), [Rockbox commit history mirror](https://git.lenord.me/devs/foxbox/commits/commit/b19b95c00fbc42ad10e227d17dce9ffa8cd95f13/firmware/export/config/shanlingq1.h)
- Rockbox has its own X1000 clock driver (`clk-x1000.c`), i.e. PLL/divider control is documented in code. — [Rockbox ingenic_x1000 tree](https://github.com/Rockbox/rockbox/tree/master/firmware/target/mips/ingenic_x1000)

### Inferences
- Average current: V1 transport ≈ 1000 mAh / 25 h ≈ 40 mA; V1-A wired ≈ 1200 / 15 ≈ 80 mA; V1-A over Bluetooth ≈ 1200 / 25 ≈ 48 mA (DAC/amp off, radio on). So with the screen off, the DAC/headphone amp is the largest single consumer on the V1-A, the SoC + RAM + SD is the floor, and a Bluetooth link costs less than the analog stage. The backlight dominates whenever the screen is on.
- To match stock: the CPU must spend most of its time in the MIPS `wait` idle state (tickless kernel, no polling loops, decode in bursts into the PCM ring), the backlight and LCD controller must be fully off during playback, unused clocks gated (LCD, USB PHY, SD between bursts, Bluetooth controller when off), and the AIC/DMA period size made large (for example 50–100 ms periods) so wake-ups are infrequent.
- Frequency scaling: decoding CD FLAC needs only a few percent of 1 GHz, so running the core well below 1 GHz during screen-off playback would save power if the kernel supports it. **(unverified background)** I am not aware of a mainline cpufreq driver for the X1000, so this probably means either changing the CPU divider through the clock framework from a small custom driver, or accepting idle-only savings. On a vendor 3.10 kernel some of this exists already.
- A deep "pause" state (suspend-to-RAM with wake on key) is needed to get anywhere near the multi-week standby figures stock firmware achieves.

### Gaps
- No milliamp-level measurements for X1000 players under HiBy OS or Rockbox were found; no controlled stock-versus-Rockbox runtime comparison exists in the sources.
- Mainline status of X1000 cpufreq, suspend-to-RAM and clock gating was not confirmed.

---

## 11. Recommended audio architecture and ranked risks

### Takeaway
Build one Rust audio daemon that owns all sinks (on-board DAC or S/PDIF, USB DAC, Bluetooth) behind a small "sink" trait, with compressed-domain buffering, a short PCM ring, direct ALSA `hw:` output, DAC control over I2C, and BlueALSA for Bluetooth; put a modern mainline kernel underneath it if at all possible. The top risks are not the Rust code but hardware identification and driver gaps. Everything in this section is my synthesis.

### Cited Findings
- Mainline X1000 I2S support exists (2023); HiBy vendor kernel is 3.10.14; UAC2 gadget feedback arrived around 5.14; BlueALSA is designed for small dedicated audio systems and is already used on a sibling HiBy MIPS player. — [LKML X1000 I2S patch](https://lkml.iu.edu/hypermail/linux/kernel/2305.1/01845.html), [HiBy guide](https://guide.hiby.com/en/docs/products/audio_player), [LKML UAC2 thread](https://lkml.iu.edu/hypermail/linux/kernel/2108.2/07905.html), [hiby-r1-rockbox-bt](https://github.com/bidhata/hiby-r1-rockbox-bt)

### Inferences

**Recommended architecture**

1. Kernel: mainline (X1000 I2S, dwc2, SD, modern BlueZ and UAC2 support) with a board device tree for the V1/V1-A. Keep the vendor 3.10 kernel only as a fallback for bring-up or as a reference for GPIOs, the S/PDIF driver and the Bluetooth attach procedure.
2. Audio daemon (`dacos-audiod`, Rust), threads on one core:
   - Reader: SD → compressed ring (2–8 MB, burst refill).
   - Decoder: Symphonia (FLAC/ALAC/WAV/MP3/AAC-LC) → integer PCM in the source's native rate and width → SPSC PCM ring of 0.5–2 s. Keep the decoder behind a trait so libFLAC or libmad can be swapped in through FFI if measurements require it.
   - Output: real-time priority thread writing to the active sink with large periods; never resamples on wired sinks.
   - Control: a Unix-socket IPC to the UI (play/pause/seek/queue/volume/sink select) that reports the live "bit-perfect" state.
3. Sinks:
   - On-board (V1-A): ALSA `hw:` on the AIC; DAC registers over I2C (mainline codec driver if AK4377 is supported, otherwise a userspace I2C driver in the daemon using the Rockbox AK437x sequences as reference); hardware volume and mute sequencing here.
   - Coax S/PDIF (V1): ALSA `hw:` on the S/PDIF DAI (driver likely needs writing); fixed level by default.
   - USB host: `snd-usb-audio` card, exact-rate `hw_params`, UAC volume if present, DoP framing for DSD if wanted later.
   - Bluetooth: BlueZ + BlueALSA started on demand; PCM written to BlueALSA; codec preference LDAC → aptX HD → aptX → AAC → SBC.
   - USB DAC mode (input, not a sink): `f_uac2` gadget capture → same output thread, with feedback steered from buffer fill.
4. ALSA access from Rust: the `alsa` crate (FFI to alsa-lib, a C library) is the straightforward choice; use only `hw:` devices and ship no plugin configuration. Avoid `cpal` here because it hides the hardware-parameter negotiation that bit-perfect playback depends on. Talking to the PCM character device with raw ioctls from Rust is possible and would remove alsa-lib, but is extra work best deferred.
5. USB mode manager and Bluetooth lifecycle live outside the audio daemon (system service) and tell it which sinks/sources exist.

**Risks and unknowns, ranked**

1. **Device identity and SoC** — 2019 V1 / V1-A (X1000-class, unconfirmed) versus 2025 Variations V1 (likely X1600E, Wi-Fi, CS43131). Everything else depends on this. Mitigation: identify the unit physically and dump the stock firmware first.
2. **Getting any custom kernel onto the device and keeping it recoverable** — boot chain, flash layout and USB-boot recovery for this specific board are outside this note but gate all audio work.
3. **Board-specific audio wiring unknown** — which clock feeds the AIC (PLL versus audio oscillators), whether the DAC is I2S master, DAC I2C address, mute/power GPIOs, and how the coax output is generated. Mitigation: read the stock kernel's board data; probe I2C; inspect the PCB.
4. **S/PDIF output driver on mainline** (transport V1) — probably missing; needs a new ASoC driver from the register description.
5. **Bluetooth controller identity, firmware blob and attach procedure** — unknown chip; without it there is no Bluetooth at all.
6. **Mainline maturity for this board class** — dwc2 dual-role, suspend, cpufreq, SD performance, LCD; individually solvable but each can cost weeks.
7. **USB DAC mode quality** — feedback-endpoint behaviour across Windows/macOS/Android hosts and clock steering without resampling.
8. **Power** — matching stock battery life requires aggressive idle, clock gating and suspend that the stock firmware has had years of tuning for.
9. **Decode performance on MIPS without SIMD** — probably fine for FLAC, less certain for float codecs and LDAC encoding running at the same time as decoding; measure early.
10. **RAM pressure on a 32 MB variant** — kernel + UI + audio + Bluetooth daemons may not fit; 64 MB is comfortable by comparison.
11. **Rust toolchain for MIPS** — target tier and std availability for `mipsel` hard-float; affects every crate including Symphonia.
12. **Codec licensing/patents** (aptX, LDAC, AAC) — acceptable for a private build, a blocker for distribution.
13. **AK4377 specifics** (if V1-A) — mainline driver may not accept the part; pop-free sequencing must be worked out.

### Gaps
- This ranking is judgment, not measurement. Items 2, 6 and 11 are owned by other research areas and are listed here only for their effect on audio.
- No end-to-end example of a mainline-kernel, non-HiBy userspace running on any X1000 music player was found this session; the Rockbox native port is the closest (bare-metal, not Linux).
