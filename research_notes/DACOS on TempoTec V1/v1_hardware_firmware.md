# TempoTec V1 / V1-A: hardware, stock firmware, boot chain and hackability (state of the world: 18 Dec 2026)

Reading guide for the report writer:

- **"V1" is two unrelated products.** Gen 1 = the 2019 "TempoTec V1" (transport) and "V1-A" (with DAC). Gen 2 = the 2025 "TempoTec Variations V1" (X1600E, dual CS43131, Wi-Fi). Almost every 2026 community project is for Gen 2. Each finding below is tagged **[Gen 1]** or **[Gen 2]**.
- Evidence tags: **CONFIRMED** = read from a device or firmware by a named source (root shell, NAND dump, I2C register read, firmware unpack). **VENDOR/REVIEW** = spec sheet or review, no teardown. **INFERENCE** = mine or the source's reasoning.
- Head-Fi, Headfonics, Audiophile-Heaven and Penon blocked automated fetching (403 / bot challenge). Head-Fi items below come from search-result snippets only and are marked as such.
- Most Gen 2 device evidence comes from single-owner GitHub repos created Oct–Dec 2026 (one unit, one person each). They agree with each other on the important points, but none is a vendor document.
- I did not download or run any firmware or binaries.

## 0. Which device is "V1 / V1-A"? (identity problem found during research)

### Takeaway
There are two hardware generations sharing the name. The task's premise (V1 = transport with no DAC, V1-A = adds DAC) describes the discontinued 2019 Gen 1. The device on sale in 2025–2026, and the one with a live modding scene, mainline-ish kernel work and an unbrick image, is the Gen 2 "Variations V1", which has no "-A" variant. The owner must confirm which unit they hold before any design work.

### Cited Findings
- [Gen 1] The original V1 (reviewed 3 May 2019) is a digital source with no audio circuitry: its 3.5 mm jack is coaxial only, there is no headphone output, and it has two microSD slots and a 1000 mAh battery — [iXBT user review, 2019-05-03](https://www.ixbt.com/live/comments/2334215)
- [Gen 1] The V1-A (reviewed July–Oct 2019) adds analogue output via an AKM AK4377ECB while keeping the body, two microSD slots and HiBy firmware; the original V1 was "transport only" — [Porta-Fi, 2019-10-25](https://porta.fi/tempotec-v1-a-player-review-almost-caught-ideal/); [iXBT user review, 2019-07-17](https://www.ixbt.com/live/comments/592172)
- [Gen 2] The "TempoTec Variations V1" reviewed in Sept 2025 is a different machine: 2x CS43131, 3.5 mm + 4.4 mm, Wi-Fi 4, one microSD slot, 1400 mAh, MSRP $89; the review does not mention a V1-A — [HiFi Oasis review, published 2025-09-18, updated 2025-11-21](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- [Gen 1] Head-Fi posters report TempoTec confirmed production of the (original) V1 has ceased with "an upgrade planned" — [Head-Fi "Tempotec V1 & V1A" thread, search snippet only](https://www.head-fi.org/threads/tempotec-v1-v1a.923042/page-15)
- TempoTec's firmware page (read Dec 2026) lists "TempoTec Variations V1" firmware V1.1 and V1.2 and has **no V1-A entry** and no Gen 1 firmware — [TempoTec firmware download page](https://www.tempotec.net/pages/firmware-download)
- A 2021–2022 tool lists "Tempotec V1 / V1-A" as one target (key `v1`) alongside HiBy R3/R3 Pro, Hidizs AP80, Shanling M0, i.e. Gen 1 — [snoopy112/FW-tool README, repo created 2021-06-07, last push 2022-09-27](https://github.com/snoopy112/FW-tool)

### Inferences
- If the unit was bought new in 2025–2026 it is almost certainly Gen 2, and "V1-A" does not apply. If it really is a V1-A, it is a 2019 device with a different SoC family, kernel, firmware format and no Wi-Fi.
- Both generations use a firmware file called `v1.upt`, but the container formats differ completely (section 7). Tools for one must not be used on the other.

### Gaps
- No source states an official relationship between the 2019 V1/V1-A and the 2025 Variations V1 beyond the shared name and form factor.

## 1. SoC: which Ingenic chip, architecture, clock, FPU, SIMD, RAM; same in V1 and V1-A?

### Takeaway
Gen 2 is an Ingenic X1600-family SoC with 64 MB of RAM (which is the X1600E variant by Ingenic's own product split), MIPS32r2 little-endian o32, 1.0 GHz XBurst1 with FPU; the chip marking itself has not been read by anyone I found. Gen 1's SoC is not confirmed by any source; X1000/X1000E is a reasonable inference from its firmware format and siblings only.

### Cited Findings
- [Gen 2] CONFIRMED (root shell on a unit, 2026-12-01): kernel cmdline `mem=64M@0x0`, about 57 MB visible to Linux (MemTotal 56,936 kB), about 27 MB available with the stock player idle — [Thundercok/tempotec-v1-multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] CONFIRMED (firmware 1.2 unpack): sound-card module is named `x1600_tempotec_v1_sound_card`; kernel vermagic `4.4.94+ preempt mod_unload MIPS32_R2 32BIT`; firmware 1.3 carries `compatibility=tempotec_v1_x1600_auto` — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] The same source lists "E variant" as still unconfirmed pending a chip-marking read — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] Sonix (95-star community firmware, runs on V1) states "Ingenic X1600 (MIPS32r2 core, o32 ABI, glibc 2.22 compatibility)" — [mr-f0xx/sonix-player-tempotec-v1 README](https://github.com/mr-f0xx/sonix-player-tempotec-v1)
- [Gen 2] hiby_os_crack states its covered devices (R1, R3 II 2025, R3 Pro II, Tempotec V1) "all use the .upt firmware format and have an Ingenic X1600E CPU" — [hiby-modding/hiby_os_crack README](https://github.com/hiby-modding/hiby_os_crack)
- [Gen 2] HiFi Oasis lists "X1600E (unconfirmed but most likely)" in the review and "Ingenic X1600E, 64MB RAM" in its DAP database — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/); [HiFi Oasis DAP database entry](https://www.hifioasis.com/dap/tempotec-variations-v1/)
- [Gen 2] A Linux 7.4 board-support project describes the three players (HiBy R1, R3 II 2025, TempoTec V1) as "Ingenic X1600/X1600E (64 MB RAM, SPI NAND)" — [ajiekc905/hiby-kernel-7.4 README, 2026-12-07](https://github.com/ajiekc905/hiby-kernel-7.4)
- X1600 family (vendor): X1600 has 32 MB LPDDR2 in package, X1600E has 64 MB LPDDR2; both pair a 1.0 GHz XBurst1 core (FPU, MMU) with a 240 MHz XBurst0 core — [Mouser / Lumissil X1600/E product page](https://www.mouser.ee/new/lumissil/lumissil-x1600-aiot-processors); package 159-BGA 9x9 mm — [DigiKey X1600E listing](https://www.digikey.co.uk/en/products/detail/lumissil-microsystems/X1600E/19721694)
- X1000 family (for Gen 1 context): XBurst1, 1000 MHz, FPU, BGA190, in-package LPDDR 32/64 MB — [Wikipedia, Ingenic Semiconductor](https://en.wikipedia.org/wiki/Ingenic_Semiconductor); the original 2015 X1000 announcement gives 32 MB LPDDR in package — [CNX Software, 2015-09-22](https://www.cnx-software.com/2015/09/22/ingenic-x1000-mips-processor-and-x1000-phoenix-board-target-iot-and-embedded-applications/)
- Sibling evidence only: the TempoTec V3 (2023) is an X1000E, 1.0 GHz, 64 MB SiP LPDDR, and its bootloader identifies as HiBy "R3II (Ingenic XBurst X1000 SoC)"; the 2025 V3 Blaze moved to X1600E — [Rockbox forum topic 54868, vitt13, 2024-05-19 to 2025-06-15](https://www.rockbox.org/forums/index.php?topic=54868.0)

### Inferences
- [Gen 2] 64 MB RAM + `x1600` driver names = X1600E in practice, because the plain X1600 only has 32 MB. Confidence high, but not a chip-marking read.
- [Gen 2] Rust target implication: `mipsel-unknown-linux-gnu` / `-musl` class (MIPS32r2, little-endian, o32, hard-float is plausible because the core has an FPU; the stock userland ABI float mode was not stated by any source).
- [Gen 1] SoC is probably X1000 or X1000E: FW-tool handles `v1` in exactly the same code path as HiBy R3/R3 Pro and Hidizs AP80 (SYSTEM.UBI images), and TempoTec's next HiBy-OS player (V3) was X1000E. This is inference; no teardown, boot log or firmware string for Gen 1 was found.
- [Gen 1] V1 and V1-A very likely share one SoC, since one firmware tool target and one Head-Fi thread cover both and the V1-A is described as the V1 plus an analogue stage. Not confirmed.

### Gaps
- No chip-marking photo, FCC internal photo or teardown found for either generation. I found no FCC ID for any TempoTec V1.
- SIMD: hiby_os_crack bundles Ingenic "XBurst ISA MXU" manuals, but no source I read states which MXU revision the X1600E implements or whether the stock toolchain uses it. The X1600/X1600E datasheet (Mouser PDF) timed out, so MXU version, cache sizes and exact MIPS ISA revision are unverified beyond "MIPS32_R2" in the vermagic.
- Whether the XBurst0 240 MHz secondary core is used by the stock firmware (an `rtos` image slot exists in the updater, see section 7) is unknown.

## 2. Storage: internal flash and microSD

### Takeaway
Gen 2 has a small SPI (SFC) NAND, 125 MiB across seven MTD partitions with 128 KiB erase blocks, no user-visible internal storage, and one microSD slot. Gen 1 has two microSD slots; its internal flash is undocumented.

### Cited Findings
- [Gen 2] CONFIRMED (`/proc/mtd`, 2026-12-01): `flashtype=nand`, 7 MTD partitions, 125 MiB total, 128 KiB erase blocks. Layout: mtd0 `uboot` 512 KiB; mtd1 `kernel` 5 MiB; mtd2 `rootfs` 45 MiB (squashfs, read-only root, `root=/dev/mtdblock_bbt_ro2`); mtd3 `kernel2` 5 MiB (recovery kernel); mtd4 `rootfs` 24 MiB (recovery rootfs); mtd5 `ota` 512 KiB (boot selector); mtd6 `userdata` 45 MiB (UBIFS at `/usr/data`) — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] The cloner recovery package for this family uses config `x16xx_sfc_nand_linux.cfg` (SFC = SPI flash controller NAND) — [hiby_os_crack guides/UNBRICKING.md](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/UNBRICKING.md)
- [Gen 2] Kernel partition limit: the 7.4 kernel build refuses an `xImage` over the 5 MB kernel partition — [ajiekc905/hiby-kernel-7.4](https://github.com/ajiekc905/hiby-kernel-7.4)
- [Gen 2] No internal user storage; microSD up to 2 TB (vendor claim); one slot, exFAT / FAT32 — [HiFi Oasis DAP database](https://www.hifioasis.com/dap/tempotec-variations-v1/); [Sonix README](https://github.com/mr-f0xx/sonix-player-tempotec-v1)
- [Gen 2] SD host: an owner saw card resets and FAT corruption during heavy small-file writes over ADB, and concluded the likely cause was a failing card, not the V1 host (not confirmed with a second card) — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 1] Two microSD slots, each up to 256 GB (vendor claim repeated by reviewer) — [iXBT V1-A review, 2019-07-17](https://www.ixbt.com/live/comments/592172)
- Sibling only (TempoTec V3, X1000E): Winbond W25N01GV 1 Gbit SPI NAND — [Rockbox forum topic 54868](https://www.rockbox.org/forums/index.php?topic=54868.0); FiiO M3K (X1000E): ATO25D1GA 1 Gbit SPI SLC NAND — [Rockbox wiki FiioM3K, r22 2025-04-05](https://www.rockbox.org/wiki/FiioM3K)

### Inferences
- [Gen 2] 125 MiB of partitions suggests a 1 Gbit (128 MiB) SPI NAND, the same class as the V3 and M3K. The exact part number is unknown.
- [Gen 2] A custom OS must fit kernel in 5 MiB and rootfs in 45 MiB unless the partition table (set by u-boot `mtdparts=`) is changed, or boot the real system from microSD as the multiboot project does.

### Gaps
- NAND part number, page size and OOB layout for Gen 2 not found. Gen 1 flash type and size not found.

## 3. Display and touch

### Takeaway
Both generations have a 2.0-inch 240x320 capacitive touchscreen. For Gen 2 the panel is confirmed as an ST7789 on an 8-bit 8080 (SLCD) bus at 16 bpp with a Hynitron CST8xx single-touch controller. Gen 1 controller details are unknown.

### Cited Findings
- [Gen 2] CONFIRMED (`lsmod`, `/sys/class/graphics/fb0`): ST7789, driver `lcd_st7789_8080_8bit`, mode 240x320p-60, 16 bpp, stride 480, virtual 240x640 (double buffer) on `/dev/fb0` — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] CONFIRMED (stock scripts): touch driver `cst8xx_touch` (Hynitron `hyn_ts`), reports 0–240 x 0–320, no flip or swap, one contact — [Starnished66/compas-firmware docs/tempotec-v1-hardware.md](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md)
- [Gen 2] Sonix draws RGB565 straight to the framebuffer for video and uses LVGL 9.6 for UI on the 240x320 portrait panel — [Sonix README](https://github.com/mr-f0xx/sonix-player-tempotec-v1)
- [Gen 2] A Rockbox hosted-target patch needed to read the touchscreen as multi-touch protocol (patch `0003-...-read-the-touch-screen-as-multi-touch-prot`) and treats the panel as 240x320, 200 dpi with the 2.0" diagonal "assumed, not measured" — [multitool archive/rockbox/README.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/archive/rockbox/README.md)
- [Gen 2] In the Linux 7.4 port the display stack is the Ingenic SDK `fb_stage` fbdev driver, not DRM; a "V1 panel" driver is part of the tree — [ajiekc905/hiby-kernel-7.4](https://github.com/ajiekc905/hiby-kernel-7.4)
- [Gen 2] Review spec: "2-inch, 240x320 touchscreen" — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- [Gen 1] 2-inch IPS, 320x240, capacitive touch — [iXBT V1-A review](https://www.ixbt.com/live/comments/592172); [Porta-Fi](https://porta.fi/tempotec-v1-a-player-review-almost-caught-ideal/)

### Inferences
- [Gen 2] "IPS" is not confirmed for Gen 2 (Sonix calls it a "QVGA TFT panel"); the "IPS" claim comes from Gen 1 reviews.
- A 240x320 RGB565 framebuffer is 153,600 bytes per frame, which suits a software-rendered Rust UI on this CPU.

### Gaps
- Backlight control path and LCD reset/GPIO numbers for Gen 2 were not captured in the notes I read (the Rockbox patch references `/sys/class/backlight/...` but the excerpt was cut off).
- Gen 1 LCD controller and touch controller unknown.

## 4. Audio: DAC, amp, outputs, sample rates, clocks

### Takeaway
Gen 2: two Cirrus CS43131 (confirmed by I2C device-ID read, despite the vendor kernel module being named `codec_cs43198_dual`), 3.5 mm single-ended and 4.4 mm balanced, driven through a HiBy `sa_sound_hbc3000` audio layer; USB DAC in and USB audio out both work. Gen 1 V1: no DAC, coax + USB digital out only. Gen 1 V1-A: single AK4377ECB with 3.5 mm out.

### Cited Findings
- [Gen 2] CONFIRMED (I2C read on device, 2026-12-02): two codecs at 0x30 and 0x33 on bit-banged i2c-3; device-ID registers read `43 13 10` on both = CS43131, "not CS43198"; register layout matches Linux `cs43130.c` — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] Stock driver stack: `codec_cs43198_dual.ko` behind `sa_sound_hbc3000`, plus `x1600_tempotec_v1_sound_card`; the stock player selects the port itself (`ot_device_analog_switch_port headset` / `balance`) — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md); [compas-firmware hardware notes](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md)
- [Gen 2] Conflict: compas-firmware's notes say "two CS43198 DACs" based on the module name; reviews, Sonix and the I2C ID read say CS43131 — [compas-firmware](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md); contradicted by [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] Output power: 3.5 mm 123 mW @ 32 ohm, 4.4 mm 215 mW @ 32 ohm (vendor figures) — [HiFi Oasis DAP database](https://www.hifioasis.com/dap/tempotec-variations-v1/)
- [Gen 2] Vendor format claims: native DSD256, PCM up to 384 kHz/32-bit, MQA 8x — [The Audio Store listing, via search snippet](https://www.theaudiostore.in/collections/hi-res-certified-audio-gear/products/tempotec-variations-v1-portable-digital-audio-player-wireless-usb-dac)
- [Gen 2] Jack detection: no working jack-detect signal found. `/sys/class/switch` has `headset` only and always reads 1; stock `sa_sound_switch` is loaded with `sass_headset_det_gpio=-1` and every `balance` field -1; CS43131 HP-detect appeared not wired (unconfirmed) — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] Audio driver quirk: `sa_hgl_dma` allocates an 8 MiB physically contiguous DMA buffer (order-11) every time the player opens it; after boot the largest free block is 1 MiB, so restarting `hiby_player` without a reboot yields static. "The tight resource is contiguous memory, not total memory" — [multitool docs/recovery.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/recovery.md)
- [Gen 2] USB: Type-C with bidirectional USB DAC and USB audio out; the stock kernel has `dwc2`, `snd-usb-audio`, a `uac_sa` gadget function for USB-DAC mode — [Sonix README](https://github.com/mr-f0xx/sonix-player-tempotec-v1); [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] No coaxial output is mentioned in the review spec list — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- [Gen 1 V1] No DAC; 3.5 mm jack is coaxial S/PDIF only; USB-C digital out to an external DAC; up to 384 kHz/32-bit and DSD256 — [iXBT V1 review, 2019-05-03](https://www.ixbt.com/live/comments/2334215)
- [Gen 1 V1-A] AK4377ECB (integrated oscillator and headphone amp per reviewer), 60 mW @ 16 ohm, SNR 125 dB, 3.5 mm phone/line out, USB DAC mode, USB digital out incl. DSD, coax via adapter from USB-C; claimed "764 kHz/32-bit" and DSD256 — [iXBT V1-A review, 2019-07-17](https://www.ixbt.com/live/comments/592172); [Porta-Fi, 2019-10-25](https://porta.fi/tempotec-v1-a-player-review-almost-caught-ideal/)

### Inferences
- [Gen 2] The module name `codec_cs43198_dual` is shared with the HiBy R3 Pro II (which really has CS43198, per hiby-mods docs); CS43131 and CS43198 are register-compatible family parts, which explains one driver for both.
- [Gen 1] The task's candidate chips (ES9219, CS43131, AK4493) are all wrong for the V1-A: it is AK4377ECB. CS43131 belongs to Gen 2. There is no 4.4 mm or 2.5 mm balanced output on the V1-A in any source I could read.
- "764 kHz" in the iXBT V1-A review is probably a typo for 768 kHz; treat as vendor marketing.

### Gaps
- MCLK / oscillator arrangement (crystal count, 44.1k vs 48k families, whether the SoC AIC or the DAC PLL is master) is not documented for either generation. "hbc3000" also names an FPGA-related audio block on the V3; whether Gen 2 V1 has any FPGA/CPLD is unknown.
- Amp stage: no discrete headphone-amp chip is named for Gen 2 (CS43131 has an integrated headphone driver; whether anything follows it is unverified).
- ALSA control names, the mixer path for 3.5 vs 4.4 mm selection and mute GPIOs for Gen 2 are known to exist in the Rockbox `hibyr1` target and the 7.4 kernel tree but I did not extract them.

## 5. Radios: Bluetooth and Wi-Fi

### Takeaway
Gen 2 **has Wi-Fi**: a Broadcom/Cypress BCM43438-A1 (AP6212A-class) SDIO combo giving 2.4 GHz 802.11 b/g/n plus Bluetooth, with the proprietary Broadcom BSA Bluetooth stack on stock. Gen 1 has Bluetooth 4.0 (two-way, LDAC/aptX/AAC) and no source mentions any Wi-Fi.

### Cited Findings
- [Gen 2] CONFIRMED (`/lib/firmware`, `dmesg`, `lsmod`): BCM43438 A1 / CYW43438 on SDIO, FullMAC driver `cywdhd`, Wi-Fi firmware `fw_bcm43438a1.bin`, BT patch `BCM4343A1_*.hcd` loaded by `brcm_patchram_plus` — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] Stock daemons: `bsa_server` + `hciattach` (Broadcom BSA stack), `wpa_supplicant` — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] hiby_os_crack lists the wireless controller for this family as AP6212 — [hiby_os_crack](https://github.com/hiby-modding/hiby_os_crack)
- [Gen 2] Vendor/review: "WiFi 4, 2.4GHz"; Bluetooth "5.1" with SBC, AAC, aptX, LDAC, UAT — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- [Gen 2] Bluetooth is bidirectional (transmit to headphones and receive from a phone); Sonix adds AirPlay, DLNA renderer/caster, Wi-Fi file transfer on this hardware — [Sonix README](https://github.com/mr-f0xx/sonix-player-tempotec-v1)
- [Gen 2] In the Linux 7.4 port, Wi-Fi and BT are brought up "using the stock user-space tools and firmware files inside the chroot", and Wi-Fi runs on the regulatory data built into the stock firmware blob — [ajiekc905/hiby-kernel-7.4](https://github.com/ajiekc905/hiby-kernel-7.4)
- [Gen 2] Rockbox's hosted HiBy port does not support Bluetooth, Wi-Fi or USB-DAC mode (must boot the original firmware for those) — [Rockbox wiki HibyPort, r6 2026-10-17](https://www.rockbox.org/wiki/HibyPort)
- [Gen 1] Bluetooth 4.0, two-way (receiver and transmitter), LDAC, aptX, AAC; firmware 1.2 had unstable Bluetooth; no Wi-Fi mentioned — [iXBT V1-A review](https://www.ixbt.com/live/comments/592172); [Porta-Fi](https://porta.fi/tempotec-v1-a-player-review-almost-caught-ideal/)
- Sibling only (TempoTec V3): AzureWave AW-NM372SM = BCM43438A1; a Head-Fi reviewer argued its Bluetooth is really 4.2, not the advertised 5.1 — [Rockbox forum topic 54868](https://www.rockbox.org/forums/index.php?topic=54868.0); [Head-Fi V3 thread, search snippet](https://www.head-fi.org/threads/tempotec-v3-dap-small-powerful-functional-with-hiby-os.971088/page-26)

### Inferences
- [Gen 2] The advertised "Bluetooth 5.1" is doubtful: BCM43438 is a Bluetooth 4.x-era chip. Treat the version claim as marketing.
- [Gen 2] LDAC / aptX / UAT encoders live in the closed BSA stack and HiBy player. An all-Rust userspace on BlueZ would get SBC and AAC easily; LDAC encode is possible with open libldac; aptX and UAT are licensing/closed-source problems. This is my inference, not a sourced finding.
- [Gen 2] The out-of-tree `cywdhd` driver is tied to the 4.4.94 vendor kernel; mainline `brcmfmac` supports BCM43438 on other boards, and the 7.4 port reports Wi-Fi and BT working on the R1, but which driver it uses was not stated in the README.

### Gaps
- Gen 1 Bluetooth chip is unknown. UAT support on Gen 1 not confirmed by a source I could read.
- Whether Gen 2 supports 5 GHz: all sources say 2.4 GHz only.

## 6. Buttons, volume control, battery, USB, charging

### Takeaway
Gen 2 has six side buttons (no wheel), four of them on an ADC resistor ladder, a 1400 mAh cell managed by an AXP2101 PMIC and CW2015 fuel gauge, and one USB 2.0 High-Speed OTG controller (DWC2) behind a TCS1421 Type-C switch. Gen 1 has similar buttons, 1000 mAh (V1) or 1200 mAh (V1-A).

### Cited Findings
- [Gen 2] CONFIRMED (stock module scripts): ADC ladder on channel 0 (`keyboard_adc.ko`): PLAYPAUSE 0 mV, NEXTSONG 2200, VOLUMEUP 1750, VOLUMEDOWN 1115 (±100); GPIO keys: POWER on PC31 active-low, PREVIOUSSONG on PC28 active-high; both GPIO keys wake the device — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] Physical layout: left flank Volume Up, Volume Down, microSD slot; right flank Power, Previous, Play, Next. The kernel labels the two skip keys backwards (KEY_NEXTSONG = physical Previous), as on the R3 Pro II — [compas-firmware hardware notes](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md)
- [Gen 2] ADC keys are only reported while a process is reading `/dev/input`, so holding a volume key before the reader starts is missed — [SunKun1145/tempotec-v1-multiboot README, 2026-12-13](https://github.com/SunKun1145/tempotec-v1-multiboot)
- [Gen 2] Volume is buttons plus software/DAC volume; an SGM31324 RGB status LED is present (`leds_sgm31324_add`) — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] Battery 1,400 mAh (vendor) — [HiFi Oasis DAP database](https://www.hifioasis.com/dap/tempotec-variations-v1/); PMIC `axp2101`, fuel gauge `cw2015`; stock loads `charge_voltage_limit=4400 charge_term_current=100` — [compas-firmware hardware notes](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md)
- [Gen 2] CONFIRMED USB: VID:PID `22e1:0101`, USB 2.0 High Speed (480 Mb/s), mass-storage only in normal mode exporting only the microSD; one UDC (`13500000.otg`), so ADB, USB storage and USB DAC are mutually exclusive gadgets; host mode drivers present (`usb-storage`, `usbhid`, `snd-usb-audio`), no `cdc_acm`, no USB networking — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md); [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] TCS1421 Type-C switch (`tcs1421_add.ko`, CFG GPIOs PA20/PA21) as on the R1 — [compas-firmware hardware notes](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md)
- [Gen 2] Dimensions 87.2 x 41.8 x 13.75 mm; weight listed as 196 g — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- [Gen 1] Buttons: power + LED on top, volume on the left with the two microSD slots, three playback buttons on the right; 80 x 45 x 12 mm, 80 g (V1-A), 54 g (V1); battery 1200 mAh (V1-A, ~15 h wired / 25 h BT, ~2.5 h charge), 1000 mAh (V1); USB-C with OTG, USB DAC, card reader — [Porta-Fi](https://porta.fi/tempotec-v1-a-player-review-almost-caught-ideal/); [iXBT V1-A](https://www.ixbt.com/live/comments/592172); [iXBT V1](https://www.ixbt.com/live/comments/2334215)

### Inferences
- The 196 g weight for a device this size looks like an error in the review (Gen 1 weighed 54–80 g); do not rely on it.
- With only six keys and a small touchscreen, the UI must be touch-first; Rockbox developers raised the same concern for the similar V3 ([Rockbox forum topic 54868](https://www.rockbox.org/forums/index.php?topic=54868.0)).

### Gaps
- Whether the Gen 2 USB-C port supplies 5 V VBUS in host mode is an open question in the multitool notes. Charging current limits and whether a separate MP2731 charger is present on the V1 (it is on other HiBy X1600E boards) are not confirmed.

## 7. Stock firmware: version, .upt format, kernel, bootloader, partitions, integrity, update flow

### Takeaway
Gen 2 runs HiBy OS on Linux 4.4.94+ (Ingenic SDK, gcc 5.2, glibc 2.22, Buildroot 2020.02.1, BusyBox) with a closed `hiby_player` binary. Its `v1.upt` is an unsigned ISO 9660 image holding a kernel `xImage` and a `rootfs.squashfs` split into MD5-chained 512 KiB chunks; updates are applied by a separate recovery OS in flash. Gen 1 uses the older HiBy `.upt` layout (ISO with `SYSTEM.UBI`, `uimage.bin`, `uboot.bin`, `update.txt`, `version.txt`), MD5 only.

### Cited Findings
- [Gen 2] Versions: TempoTec's page lists V1.1 (`TempoTec_V1_1.1_20250813`) and V1.2 (`TempoTec_V1_1.2_202603261850`, adds PEQ and BT media info) as newest; V1.0 cannot OTA and must be updated from the TF card — [TempoTec firmware page](https://www.tempotec.net/pages/firmware-download); [mykbas/tempotec-v1-mod](https://github.com/mykbas/tempotec-v1-mod). A V1.3 exists that shipped by OTA only and is not on the download page — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] CONFIRMED kernel string (fw 1.2): `Linux version 4.4.94+ (zcz@androidserver3) (gcc 5.2.0, Ingenic r3.2.1-gcc520 2017.12-15) #36 PREEMPT Thu Mar 26 18:47:48 CST 2026`; no IKCONFIG; loadable modules work — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md). HiBy's own docs describe the platform as "X1600E (Linux 4.4.94 + HiBy OS)" — [HiBy guide, X1600 models, via search snippet](https://guide.hiby.com/en/docs/question/audio_player/x1600_r)
- [Gen 2] CONFIRMED container: ISO 9660 (volume `CDROM`, Rock Ridge + Joliet) with `ota_config.in` (`current_version=0`), `ota_v0/ota_update.in` (per image: `img_type`, `img_name`, `img_size`, `img_md5`), `ota_v0/ota_md5_<name>.<md5>` manifests, chunk files `<name>.<NNNN>.<md5 of previous chunk>` (chunk 0000 named with the whole image's MD5), and sentinel `ota_v0/ota_v0.ok`. fw 1.2: `xImage` 3,731,520 B (u-boot legacy uImage, gzip payload) and `rootfs.squashfs` 35,762,176 B (SquashFS 4.0, lzo, 131072 block). File is 39.9 MB and ships with a `v1_md5.txt` — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md); same format documented independently for the R3 Pro II — [hiby-mods docs/FIRMWARE_FORMAT.md](https://github.com/hiby-modding/hiby-mods/blob/main/docs/FIRMWARE_FORMAT.md)
- [Gen 2] CONFIRMED: "No signature. Integrity is MD5 only"; the version check in the updater script is commented out; an unpatched repack is byte-identical to stock — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] From fw 1.3, a new `ota_v0/ota_compatibility.in` (`compatibility=tempotec_v1_x1600_auto`) is required: the recovery updater `recoveryd` refuses packages without a matching value, so a 1.2 package fails on a unit whose recovery is 1.3 — [multitool docs/recovery.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/recovery.md)
- [Gen 2] CONFIRMED (NAND dump): the `.upt` never contains or writes u-boot, the recovery OS or `userdata`. `kernel2` is byte-identical to `kernel`; mtd4 is a ~10 MB squashfs recovery OS (Buildroot 2020.02.1, `/usr/bin/recoveryd` "Linux recovery updater. Version: 1.0"). The 512 KiB `ota` partition holds a space-padded string: `ota:kernel2` boots recovery, anything else boots the main OS. Flow: player finds `<sd>/v1.upt` → writes `ota:kernel2` → reboots to recovery → recovery verifies the MD5 chain and writes `kernel` and `rootfs` with `flash_erase` + `nandwrite` → sets `ota:kernel` — [multitool docs/recovery.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/recovery.md)
- [Gen 2] Boot chain as implied by the cloner package: `spl.bin` (first stage) → `uboot.bin` → kernel; partition table comes from u-boot's `mtdparts=` — [hiby_os_crack guides/UNBRICKING.md](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/UNBRICKING.md); [multitool docs/recovery.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/recovery.md)
- [Gen 2] Rootfs: BusyBox init; order `S10mdev`, `S11module_driver_default`, `S21mount_ubifs`, `S30dbus`, `S39_recovery.recovery`, `S40network`, `S43wifi_bcm_init_config`, `S50sys_server`, `S80_bt_init`, `S92_03_start_music_player`; board drivers are out-of-tree `.ko` files in `/module_driver/` each with a loader script; `/usr/bin/hiby_player.sh` runs the player and reboots when it exits — [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] Serial console: `ttyS2` at 3,000,000 baud 8N1; `/etc/inittab` has `console::respawn:-/bin/sh`, i.e. a root shell with no login on the UART — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] Update procedure: copy `v1.upt` to the microSD root, Settings → Firmware Update → Via SD Card (charge to 80%+) — [mykbas/tempotec-v1-mod](https://github.com/mykbas/tempotec-v1-mod)
- [Gen 1] Old-format evidence: a Head-Fi poster unpacked the Gen 1 `.upt` with xorriso and listed `system.ubi`, `uboot.bin`, `uimage.bin`, `update.txt`, `version.txt`; one owner updated to "1.5" yet the device still reported "1.15" — [Head-Fi "Tempotec V1 & V1A" thread p.16, search snippet only](https://www.head-fi.org/threads/tempotec-v1-v1a.923042/page-16)
- [Gen 1] FW-tool treats `v1` like `ap80`, `r2`, `r3`, `r3pro`, `x3ii`: extracts `SYSTEM.UBI` with `ubi_reader`, rebuilds with `mkfs.ubifs`, and patches the `rootfs={... md5=...}` entry in the update text file — [snoopy112/FW-tool FW_tool.py](https://github.com/snoopy112/FW-tool/blob/HEAD/FW_tool.py)
- [Gen 1] Official firmware reached at least 1.3 and 1.5; V1-A units shipped with 1.2 — [Head-Fi thread, search snippets](https://www.head-fi.org/threads/tempotec-v1-v1a.923042/page-4)
- Sibling only (TempoTec V3, X1000E, same old format): kernel Linux 3.10.14; U-Boot SPL 2013.07; `UPDATE.TXT` uses sections like `bootloader={ name=uboot, file_path=autoupdate/uboot.bin, md5=... }` — [Rockbox forum topic 54868](https://www.rockbox.org/forums/index.php?topic=54868.0)

### Inferences
- [Gen 2] The format is fully understood and unsigned, so a custom kernel + rootfs can be delivered as an ordinary `v1.upt` without touching the bootloader. Constraints: 5 MiB kernel, 45 MiB rootfs, and the recovery OS's compatibility string.
- [Gen 2] hiby_os_crack mentions a `security/` folder in the cloner package "likely related to secure boot, which Hiby does not use"; combined with unsigned OTA, there is no evidence of any boot-time signature enforcement. Not proven for the boot ROM stage.
- [Gen 1] Kernel is probably Linux 3.10.14 with U-Boot 2013.07 like the X1000E V3; no direct evidence.

### Gaps
- U-Boot version, environment and whether u-boot offers a console/abort on Gen 2 are undocumented (nobody in my sources has located the UART pads).
- Gen 1 partition layout, kernel version and bootloader are not documented anywhere I could read. Gen 1 official firmware downloads are no longer on TempoTec's page.
- HiBy kernel source: hiby-mods says source "may be available at github.com/hiby-music"; I did not verify what is published there or whether TempoTec has honoured GPL requests.

## 8. Recovery and unbrick: recovery mode, Ingenic USB boot ROM, tools

### Takeaway
Gen 2 has two recovery layers: (1) the built-in recovery OS, entered with Power + Volume Up from off, which reflashes `v1.upt` from the card and has been used to fix boot loops; (2) the Ingenic boot-ROM USB mode with Ingenic's Cloner 2.5.80.2, for which the community hosts a ready TempoTec V1 recovery image — but the V1's button combo for USB boot is not written down in anything I read. Gen 1 has no documented unbrick route.

### Cited Findings
- [Gen 2] Power + Volume Up while off starts the built-in updater; tested after a real boot loop using the official `v1.upt` — [mykbas/tempotec-v1-mod](https://github.com/mykbas/tempotec-v1-mod); also relied on by [SunKun1145/tempotec-v1-multiboot](https://github.com/SunKun1145/tempotec-v1-multiboot)
- [Gen 2] An SD update cannot overwrite u-boot or the recovery OS, and the slot pointer is written last, so a failed or interrupted flash leaves recovery intact. No bootloader fallback counter was found: a main kernel that panics will boot-loop until recovered by key combo — [multitool docs/recovery.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/recovery.md); [ajiekc905/hiby-kernel-7.4](https://github.com/ajiekc905/hiby-kernel-7.4)
- [Gen 2] USB-boot unbrick: hiby_os_crack hosts `firmwares/tempotec_v1/recovery_cloner/TempoTec_V1_1.0_cloner_2.5.80.2.zip` and the Ingenic Cloner 2.5.80.2 for Windows and Ubuntu. The guide says recovery images exist "for the R1, R3 II 2025 and TempoTec Variations v1". The package holds `spl.bin`, `uboot.bin`, `kernel.bin`, `kernel2.bin`, `rootfs.squashfs`, `rootfs2.squashfs`, `u-boot.bin` and an `x16xx_sfc_nand_linux.cfg` with DDR type and partition table. Flashing erases NAND and factory-resets the device; about one minute — [hiby_os_crack guides/UNBRICKING.md](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/UNBRICKING.md)
- [Gen 2] Only the R1 combo is documented there (hold Next-track while connecting USB, or Power + Next); the guide tells readers to "know the bootrom key combo" for their device — [hiby_os_crack guides/UNBRICKING.md](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/UNBRICKING.md)
- [Gen 2] One V1 owner still lists "Ingenic boot-ROM USB boot mode is reachable" as unconfirmed on their unit (look for USB vendor `a108`) — [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 2] All seven NAND partitions can be dumped from a root ADB shell (owner did so, with hashes) — [multitool README](https://github.com/Thundercok/tempotec-v1-multitool)
- Sibling only (TempoTec V3, X1000E): USB boot = Power + Forward (LED blinks blue); stock recovery = Power + Backward. One V3 was reported hard-bricked in Oct 2025 (stops at "U-Boot SPL 2013.07", USB boot combos not working) — [Rockbox forum topic 54868](https://www.rockbox.org/forums/index.php?topic=54868.0)
- Sibling only (X1000 Rockbox native ports): bootloader install, backup and restore go through `jztool`, which supports only X1000-based players (FiiO M3K, Shanling Q1, Eros Q) and is used over the same USB boot ROM mode — [Rockbox jztool.js](https://amachronic.github.io/jztooljs); [Rockbox wiki FiioM3K](https://www.rockbox.org/wiki/FiioM3K)

### Inferences
- [Gen 2] Because the TempoTec V1 cloner image exists and was "updated for cloner 2.5.80.2", someone has used USB boot on a V1; the combo is probably Next (or Power + Next) held while plugging in, by analogy with the R1 and V3. Unverified; must be tested before any bootloader experiment.
- [Gen 2] `jztool` does not apply (X1000 only). The right tool is Ingenic Cloner; open tools such as `ingenic-boot`/`usbboot` are not mentioned for X1600 in any source I read.
- Safe development path that never risks u-boot: boot candidate kernels by `kexec` from stock (the 7.4 project does this) or run the new userspace from microSD via a hook in the stock rootfs (the multiboot project does this).

### Gaps
- V1-specific USB-boot button combo or test pad: not documented.
- UART pad location on the Gen 2 PCB: unknown (open question in the multitool notes; needs a 3 Mbaud adapter).
- Gen 1: no cloner image, no documented USB-boot combo, no jztool target.

## 9. Existing mods, root access, Rockbox

### Takeaway
As of December 2026 the Gen 2 Variations V1 is one of the better-explored HiBy OS devices: root ADB, repack tools, at least three replacement players (Sonix/LVGL, a native C player, a private "Compás" firmware), an archived hosted Rockbox target, a multiboot hook, and an out-of-tree Linux 7.4 kernel that boots on a V1. Nobody has published an all-Rust userspace or a from-scratch distribution. Gen 1 only has an old XVortex custom firmware and generic repack tools.

### Cited Findings
- [Gen 2] Root ADB: stock ships `/etc/init.d/T90adb` disabled; tapping "About" about 10 times enables test mode / ADB on HiBy OS; or rename to `S90adb` in a repacked rootfs. Gadget ID `18d1:d002`, old Ingenic `adbd` (shell and pull work, `exec-out` does not). ADB excludes USB storage and USB DAC while active — [hiby_os_crack guides/ACCESSING_ADB.md](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/ACCESSING_ADB.md); [multitool docs/firmware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md)
- [Gen 2] Sonix Player for TempoTec V1 (GPL-3.0, 95 stars, created 2026-10-06, pushed 2026-12-17): replacement player UI in LVGL 9.6 built on the vendor kernel and rootfs — "not a Linux distribution or a kernel replacement". Adds streaming, DLNA, AirPlay, PEQ, Wi-Fi transfer, OTA from GitHub, a WASM browser emulator of the V1, WebUSB workbench. Fork of Jepl4r/sonix-player — [mr-f0xx/sonix-player-tempotec-v1](https://github.com/mr-f0xx/sonix-player-tempotec-v1)
- [Gen 2] Linux 7.4 (Letux) board support for HiBy R1, R3 II 2025 and TempoTec V1: device trees, V1 panel and sound-card drivers, CST8xx touch, AXP2101, SPI-NAND driver transplanted from the Ingenic 6.6 SDK, `v1_defconfig`, initramfs. Status for V1: "running 7.4 on the author's unit; fewer hours on it than the other two". It mounts the stock rootfs read-only, starts radios with stock tools, then runs `<card>/player/run.sh`. `hiby_player` cannot run on it (needs the 4.4 module ABI). Drivers "not in a form that could be sent upstream". Created 2026-12-07, 2 stars, one unit, one tester — [ajiekc905/hiby-kernel-7.4](https://github.com/ajiekc905/hiby-kernel-7.4)
- [Gen 2] Multiboot: replaces `/usr/bin/hiby_player.sh` with a hook that reads `boot.txt` on the card, loop-mounts `sonix/rootfs.squashfs`, chroots and starts the alternate player, with automatic fallback to stock if it exits within 15 s; verified on a V1 with fw 1.3 — [SunKun1145/tempotec-v1-multiboot, 2026-12-13](https://github.com/SunKun1145/tempotec-v1-multiboot)
- [Gen 2] "Pocket Linux Lab": root ADB, full NAND backup, `.upt` pack/unpack scripts, a native C music player (FLAC/MP3/WAV/AIFF via ALSA, gapless) that "replaced the stock HiBy player and the earlier Rockbox experiment" — [Thundercok/tempotec-v1-multitool, created 2026-12-08](https://github.com/Thundercok/tempotec-v1-multitool)
- [Gen 2] Rockbox: an owner built a hosted `tempotecv1` target cloned from the official HiBy R1 hosted target (same input driver names, battery driver and ALSA codec controls; differences are 240x320 screen, `/usr/data/mnt/sd_0` mount point, 6 MiB `memory=`, SGM31324 LED, USB VID 22E1). Kept as patches on Rockbox commit `bd3aa60` (2026-12-01); archived 2026-12-10, not upstream — [multitool archive/rockbox/README.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/archive/rockbox/README.md)
- [Gen 2] Official Rockbox supports only HiBy R1 and R3 Pro II as a **hosted** port (runs on the stock Linux; installed by patching the stock `.upt`; no BT, Wi-Fi or USB-DAC inside Rockbox); the TempoTec V1 is not listed — [Rockbox wiki HibyPort, r6 2026-10-17](https://www.rockbox.org/wiki/HibyPort)
- [Gen 2] UI/theme mods: mykbas builds on official 1.1 and 1.2 changing only `settings.json` and layout files (created 2026-08-11) — [mykbas/tempotec-v1-mod](https://github.com/mykbas/tempotec-v1-mod); a zram-swap kernel refresh and custom firmware "Compás" with V1 hardware notes — [Starnished66/compas-firmware](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md)
- [Gen 2] Generic tooling: hiby-mods mod tool (tested on R3 Pro II only) and hiby_os_crack unpack/repack scripts, X1600E datasheet and Halley6 dev-board docs; QEMU emulation there is non-functional (kernel panic) — [hiby-modding/hiby-mods](https://github.com/hiby-modding/hiby-mods); [hiby-modding/hiby_os_crack](https://github.com/hiby-modding/hiby_os_crack)
- [Gen 2] Head-Fi threads exist for the device and for installing custom firmware (not readable by my tools) — [Head-Fi "Tempotec Variations V1"](https://www.head-fi.org/threads/tempotec-variations-v1.977431/page-21); [Head-Fi "How do you install custom TempoTec V1 firmware?"](https://www.head-fi.org/threads/how-do-you-install-custom-tempotec-v1-firmware.980658/)
- [Gen 1] XVortex custom firmware for the V1/V1A built on official v1.5 (fonts, English strings, higher indexed-file limit); at least one user could not install it by renaming — [Head-Fi "Tempotec V1 & V1A" thread, search snippet only](https://www.head-fi.org/threads/tempotec-v1-v1a.923042/)
- [Gen 1] Generic repack tools for the old format: FW-tool (lists Tempotec V1 / V1-A) and SuperTaiyaki's hiby-firmware-tools (R3 Pro, tested; rewrites checksum; last push 2023-05-20) — [snoopy112/FW-tool](https://github.com/snoopy112/FW-tool); [SuperTaiyaki/hiby-firmware-tools](https://github.com/SuperTaiyaki/hiby-firmware-tools)
- Sibling only: a V3 hardware-info thread on the Rockbox forum has had no port started as of Oct 2025; a V3 Blaze (X1600E) community firmware exists — [Rockbox forum topic 54868](https://www.rockbox.org/forums/index.php?topic=54868.0); [carmine-bin/tempotec-v3-blaze-mod](https://github.com/carmine-bin/tempotec-v3-blaze-mod)

### Inferences
- For "Linux kernel + all-Rust userspace" on Gen 2, the hard parts already have working references: kernel (stock 4.4.94 with vendor `.ko` drivers, or the 7.4 tree), delivery (`.upt` repack or SD chroot), recovery (Power + Vol Up), UI sizing (Sonix, Rockbox target), audio path quirks (multitool notes). The missing piece is the userspace itself.
- Lowest-risk first milestone: keep the stock kernel, modules and init scripts, and replace only `hiby_player` with a Rust binary launched from the card via the multiboot hook. A full custom rootfs and then the 7.4 kernel can follow.
- Memory budget for the Rust player on stock kernel: about 27 MB available with `hiby_player` (12 MB RSS) running, so roughly 35–39 MB once it is gone; no swap on stock; contiguous-memory fragmentation matters more than total.

### Gaps
- I could not read the Head-Fi threads, 4PDA or Reddit; there may be more mods and failure reports there. No 4PDA thread surfaced in search.
- No published Rust code targeting this device or any X1600 HiBy player was found.
- The 7.4 kernel README does not say whether audio through the CS43131 pair works on the V1 specifically (it lists 3.5/4.4 mm audio as working for the R3 II and "audio" for the R1).

## 10. Closest better-documented hardware sibling

### Takeaway
For Gen 2 the reference device is the HiBy R1 (X1600E, same vendor kernel, same Type-C switch, PMIC, fuel gauge, touch-driver family, key drivers and Wi-Fi/BT module class), with the HiBy R3 II 2025 / R3 Pro II and Ingenic's Halley6 dev board as secondary references. For Gen 1 the references are the X1000E HiBy OS players (HiBy R3/R3 Pro, Hidizs AP80, TempoTec V3) and the Rockbox native X1000 ports (FiiO M3K, Shanling Q1, Eros Q).

### Cited Findings
- [Gen 2] The V1 Rockbox target reuses the R1 target tree unchanged because "its key codes and input driver names, battery driver and ALSA codec controls are the same" — [multitool archive/rockbox/README.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/archive/rockbox/README.md)
- [Gen 2] "The V1 has the R1's TCS1421 Type-C switch"; touch driver is also Hynitron as on the R1; the R1 is single-DAC while the V1 is dual-DAC with two jacks — [compas-firmware hardware notes](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md)
- [Gen 2] One kernel source tree builds for R1, R3 II 2025 and V1; the R1 is the most mature ("flashed, in daily use; Wi-Fi, BT, audio, keys, headset detect, USB host DAC") — [ajiekc905/hiby-kernel-7.4](https://github.com/ajiekc905/hiby-kernel-7.4)
- [Gen 2] hiby_os_crack carries R1 specs, R1/R3 II/V1 cloner images, and Halley6 (X1600 dev board) hardware, schematic, Linux 4.4 kernel and U-Boot development documents — [hiby_os_crack](https://github.com/hiby-modding/hiby_os_crack)
- [Gen 2] The V3 Blaze 2025 firmware "looks identical to the Hiby R1 firmware apart from hardware drivers" — [Rockbox forum topic 54868, 7o9, 2025-06-08](https://www.rockbox.org/forums/index.php?topic=54868.0)
- [Gen 1 reference] FiiO M3K: X1000E, 64 MB, 1 Gbit SPI NAND, ST7789-class LCD, AK4376A DAC, AXP192, FT6236 touch; Rockbox runs natively with dual boot — [Rockbox wiki FiioM3K](https://www.rockbox.org/wiki/FiioM3K)

### Inferences
- Halley6 documentation plus the R1 is the practical "datasheet" for Gen 2 bring-up; the R1 is also cheap enough to serve as a sacrificial development unit.

### Gaps
- No schematic or board photos of the V1 itself were found.

## 11. Price, availability, and whether a newer TempoTec model is an easier target

### Takeaway
Gen 2 launched around August–September 2025 at $89 MSRP and still receives firmware in 2026; I could not verify a current December 2026 price or stock level. Gen 1 is discontinued. No newer TempoTec model looks like an easier target than the Gen 2 V1 itself.

### Cited Findings
- [Gen 2] MSRP $89 USD; review published 2025-09-18 — [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/)
- [Gen 2] Firmware activity: V1.1 build dated 2025-08-13, V1.2 build dated 2026-03-26, and a V1.3 kernel built 2026-10-13 distributed by OTA — [mykbas/tempotec-v1-mod](https://github.com/mykbas/tempotec-v1-mod); [multitool docs/hardware.md](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md)
- [Gen 1] V1-A sold for about $110 in 2019; production reported ceased — [Porta-Fi](https://porta.fi/tempotec-v1-a-player-review-almost-caught-ideal/); [Head-Fi thread, search snippet](https://www.head-fi.org/threads/tempotec-v1-v1a.923042/page-15)
- Other TempoTec players: V3 (2023, X1000E, Linux 3.10.14, dual AK4493SEQ, 320x480, FPGA in the audio path); V3 Blaze (2025, X1600E, Linux 4.4.94+, firmware `V3_ANALOG_2025`); V6 (Android 8.1 per its firmware file name `..._8.1_user_update.zip`) — [Rockbox forum topic 54868](https://www.rockbox.org/forums/index.php?topic=54868.0); [TempoTec firmware page](https://www.tempotec.net/pages/firmware-download)

### Inferences
- The V3 / V3 Blaze add an FPGA (GOWIN GW1NZ / "HBC3000") in the audio path that a custom OS would have to handle, and they have far less community work; the V6 is an Android device and a different project entirely. The Gen 2 V1 is the easiest TempoTec target today. A HiBy R1 is arguably easier still because the 7.4 kernel and official Rockbox port are most mature there.

### Gaps
- TempoTec's product page returned HTTP 429 and my price search returned nothing relevant, so the December 2026 street price, stock status and any 2026 TempoTec DAP launches are unverified.
