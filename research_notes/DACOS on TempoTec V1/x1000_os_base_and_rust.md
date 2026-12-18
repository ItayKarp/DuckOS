# OS base and Rust toolchain for DACOS on the TempoTec V1 (Ingenic X1000 / X1600-class MIPS)

> **Read this first — the premise needs a correction.** Every source that names the chip says the TempoTec Variations V1 uses an **Ingenic X1600 / X1600E** (64 MB LPDDR2), not an X1000 / X1000E. The X1600 is the X1000's successor in the same XBurst1 MIPS32r2 family, so the general conclusions hold, but the concrete state of mainline Linux, Rockbox, flashing tools and community firmware is different (and in late 2026, much better documented) for the X1600. The notes answer the X1000 questions as asked and add the X1600 facts next to them.
>
> Source quality: the X1600 material comes mostly from small hobby GitHub repositories (several with 0–4 stars, at least one written with AI assistance — it ships `CLAUDE.md`/`AGENTS.md`). They are primary sources with measurements, but nothing in them has been independently verified here. Claims about patches being applied upstream come from one project's own log, not from lore.kernel.org.

## Which chip is actually in the TempoTec V1, and what else is known about its hardware?

### Takeaway
The V1 is an Ingenic X1600(E) device with 64 MB RAM (about 55–57 MB visible to Linux), a 128 MiB-class SPI NAND, a 240x320 screen, two Cirrus DACs and an AXP2101 PMIC, running HiBy OS on a Linux 4.4.94 vendor kernel. It already has an active custom-firmware scene in 2026.

### Cited Findings
- HiFi Oasis lists the V1 as: SoC Ingenic X1600E, RAM 64 MB, 2x CS43131, 2-inch 240x320 touchscreen, 1,400 mAh battery, Bluetooth 5.1 (SBC, AAC, aptX, LDAC, UAT), latest firmware 1.2, last checked 30 Nov 2026. Battery life in hours is not listed. — [HiFi Oasis](https://www.hifioasis.com/dap/tempotec-variations-v1/)
- The hiby-modding project states the HiBy R1, R3 II 2025, R3 Pro II and TempoTec V1 all use `.upt` firmware and an Ingenic X1600E CPU; listed component datasheets include CW2015 (fuel gauge), MP2731 and AXP2101 (charging), AP6212 (wireless). — [hiby-modding/hiby_os_crack](https://github.com/hiby-modding/hiby_os_crack)
- A July 2025 Rockbox forum hardware dump of the V1 lists: X1600(E?) XBurst1 at 1 GHz, 64 MB LPDDR2, dual CS43198, HBC3000 FPGA, AXP2101 PMU, CW2015 gauge, TCS1421 USB controller, `cst8xx_touch`, 2" 240x320 `lcd_st7789_8080_8bit` panel, SGM31324 LED, and a partition list of uboot, two kernels, two squashfs root filesystems, an OTA partition and userdata. The kernel command line uses a read-only squashfs root. The thread has no developer reply about a Rockbox port. — [Rockbox forum topic 55433](https://www.rockbox.org/forums/index.php?topic=55433.0)
- DAC model conflict: HiFi Oasis, the Sonix V1 fork and the V1 multitool say dual CS43131; the Rockbox forum dump and the Compás hardware notes (stock module `codec_cs43198_dual.ko`) say dual CS43198. — [HiFi Oasis](https://www.hifioasis.com/dap/tempotec-variations-v1/); [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke); contradicted by [Rockbox forum](https://www.rockbox.org/forums/index.php?topic=55433.0) and [compas-firmware V1 hardware notes](https://github.com/Starnished66/compas-firmware/blob/main/docs/tempotec-v1-hardware.md)
- The V1 reports 64 MB physical RAM; custom-firmware authors work to a "55.6 MB RAM limit" / "55 MB usable RAM budget". — [tempotec-v1-multitool](https://github.com/Thundercok/tempotec-v1-multitool); [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke)
- V1 buttons: Volume Up/Down and microSD on the left; Power, Previous, Play, Next on the right. Power and one track key are GPIO keys; Play, Next and volume are ADC keys on channel 0. USB role switching uses a TCS1421 Type-C switch. Charger limits are 4400 mV / 100 mA termination. — [compas-firmware V1 hardware notes](https://github.com/Starnished66/compas-firmware/blob/main/docs/tempotec-v1-hardware.md)
- The V1 has an SGM31324 RGB LED controller on I2C bus 0 at 0x30. — [morpthis-kernel](https://github.com/cheesyserg/morpthis-kernel)
- Internal flash on the V1 is NAND with seven partitions; root ADB was obtained by patching firmware 1.3 (`enable-adb`); the device's ADB serial appears as `ingenic_2233`. — [tempotec-v1-multitool](https://github.com/Thundercok/tempotec-v1-multitool)
- Existing V1 custom firmware in 2026: Sonix Player forks (LVGL 9.6 UI, ALSA playback thread, 1,027 commits on one fork), morpthis-player/kernel, Compás (weekly builds for R1, R3 Pro II, R3II 2025 and V1), and a native-C "multitool" player. — [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke); [morpthis-kernel](https://github.com/cheesyserg/morpthis-kernel); [compas-firmware](https://github.com/Starnished66/compas-firmware); [tempotec-v1-multitool](https://github.com/Thundercok/tempotec-v1-multitool)

### Inferences
- "X1600" vs "X1600E" is a packaging/variant distinction; treat the V1 as X1600E unless a board photo says otherwise. Later HiBy R1 units moved to X1600EN/X1600HN with a different Wi-Fi chip ([hiby-custom-kernel](https://github.com/edlf/hiby-custom-kernel)), so board revisions exist in this family and the V1's exact variant should be read off the device (`/proc/cpuinfo`, SoC id) before any flashing.
- The closest sibling to the V1 is the HiBy R1 (same SoC, same PMIC and gauge, same Type-C switch, same touch family). The main differences are the screen (240x320 8080-bus ST7789 vs the R1's 480x800 RGB panel) and the dual-DAC audio path.

### Gaps
- No source found for the **V1-A**: whether it differs from the V1 in SoC, DAC, flash or firmware file name is unknown.
- The DAC model (CS43131 vs CS43198) and whether the V1 has the HBC3000 FPGA in the audio path are unresolved; this may be a revision difference. Check the loaded module names on the actual device.
- NAND chip and exact partition sizes on the V1 were not found (the R1's are documented below and are probably similar).

## Mainline Linux: what is the support level for X1000/X1000E, and for the X1600 that the V1 really uses?

### Takeaway
Mainline has had basic X1000 support since Linux 5.6, but the X1000 device tree still lacks the LCD, SPI-NAND (SFC) and ADC blocks, so a mainline-only X1000 player was never practical without out-of-tree patches. For the X1600 there is no mainline SoC support at all, but a one-person out-of-tree port of **Linux 7.3 to the HiBy R1** (61+ patches, being upstreamed piece by piece in late 2026) has display, touch, audio, SD, SPI-NAND, USB gadget, PMIC, Bluetooth, Wi-Fi and suspend working.

### Cited Findings
- X1000 support landed in the Linux 5.6 cycle together with the YSH & ATIL CU1000-Neo board (X1000/X1000E, 32 or 64 MiB RAM), from Zhou Yanjie's 2019 series, applied to mips-next in January 2020. — [Phoronix](https://www.phoronix.com/news/Ingenic-X1000-Linux-5.6); [patch v8 on Patchwork](https://patchwork.kernel.org/project/linux-mips/patch/1575979363-25956-2-git-send-email-zhouyanjie@wanyeetech.com/)
- Current mainline `x1000.dtsi` has nodes for: CPU (`ingenic,xburst-fpu1.0-mxu1.1`), interrupt controller, CGU clocks, USB PHY, RNG, OST/TCU timers, watchdog, PWM, RTC, pinctrl/GPIO, 3 UARTs, SSI (SPI), 3 I2C, PDMA, 2 MMC, Ethernet MAC, USB OTG, and AIC/I2S (`ingenic,x1000-i2s`). It has **no** LCD/SLCD controller, SFC (SPI flash controller), SADC, internal codec, eFuse or camera node. — [x1000.dtsi in torvalds/linux](https://github.com/torvalds/linux/blob/master/arch/mips/boot/dts/ingenic/x1000.dtsi)
- The mainline Ingenic device-tree directory contains `x1000.dtsi`, `x1830.dtsi`, `cu1000-neo.dts`, `cu1830-neo.dts` and the JZ47xx files; no `x1600.dtsi` was visible. — [arch/mips/boot/dts/ingenic](https://github.com/torvalds/linux/tree/master/arch/mips/boot/dts/ingenic)
- Zhou Yanjie posted a 3-patch SFC series in July 2022 (`spi-ingenic-sfc.c`, with compatibles for X1000, X1600 and X2000; Aidan MacDonald of Rockbox credited). The Patchwork page shows no merged state. — [SFC patch on Linaro Patchwork](https://patches.linaro.org/project/linux-spi/patch/1658508510-15400-4-git-send-email-zhouyanjie@wanyeetech.com/); [series thread on lore](https://lore.kernel.org/all/D7ACE3CD-3189-4988-BB44-F32514C70425@icloud.com/T/)
- The out-of-tree Ingenic-community kernel (branch `v6.1.y`, README updated 2025-03-27, status table dated 2023-08-03) marks X1000 as working for boot, suspend, PDMA, USB OTG, MAC, SSI, SFC, I2C, PWM, MSC, AIC/I2S, analog codec, SLCD and CIM, and lists fixes for upstream bugs (PDMA RAM corruption, UART baud rates, suspend-to-RAM, I2S MCLK on X1000). The same table marks X1600 as unknown or unsupported for almost everything, including I2S and display. — [Ingenic-community/linux](https://github.com/Ingenic-community/linux)
- `mgcrea/hiby-r1-linux` ports mainline Linux 7.3 to the HiBy R1 (X1600E). Working from the R1's own flash as of 2026-10-24: DRM driver for the X1600 LCD controller + LG35583 panel + PWM backlight; CST816S touch and all five keys; CS43131 over I2S at 44.1/48 kHz (96 kHz and above not working); AXP2101, CW2015 gauge, watchdog; SD card; internal SPI-NAND via a new SFC driver (PIO only, no DMA or quad writes); USB serial shell, ADB and mass storage; Bluetooth A2DP via BlueZ/bluez-alsa; Wi-Fi (BCM43430 with `brcmfmac`) gets an address. — [hiby-r1-linux README](https://github.com/mgcrea/hiby-r1-linux); [docs/kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- That port's new code includes an X1600 CGU clock driver (register values taken from the running stock kernel), X1600 pinctrl, SFC, DPU/DRM, PWM, SADC, USB PHY, and fixes to I2S, `cs43130`, `dma-jz4780`, kexec and MMC; the flash build starts from `cu1000-neo_defconfig`. Patches numbered 0001–0061 as of 2026-10-26. — [docs/kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- Upstreaming status recorded by that project (Nov 2026): I2S fix and a `cs43130` fix applied by Mark Brown for 7.5; pinctrl groups applied by Linus Walleij; an MMC fix applied by Ulf Hansson; ADC, display/PWM, i2c, serial and AXP2101 series under review; CGU driver, `MACH_X1600`, board and device tree, watchdog and USB PHY still held back. Reviewers named include H. Nikolaus Schaller, Jonathan Cameron, Uwe Kleine-König and Krzysztof Kozlowski. — [docs/kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- Remaining problems in that port: USB host/OTG not done, UBI on `userdata` not done, LDAC needs a 3 Mbaud UART fix, `clk_ignore_unused` still required, and one unexplained device loss about 2.5 minutes into a mixed-load run. — [docs/kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)

### Inferences
- For the V1, "mainline" realistically means: take the R1 patch set and write a V1 board device tree plus the two V1-specific drivers — a panel/bus driver for the ST7789 on the 8080 (SLCD) interface, and the dual-DAC audio path. The R1's display work targets an RGB panel, so the V1's 8080-bus display is new driver work, not a device-tree tweak.
- Mainline X1000 on its own is a worse starting point than the X1600 patch set: no display and no flash driver in tree after six years.
- The mainline Ingenic area is still alive in 2026 in the sense that maintainers and reviewers respond to X1600 patches within days, but the X1600 SoC support itself is not yet in any release.

### Gaps
- Whether Zhou Yanjie and Paul Cercueil are still active on Ingenic in 2025–2026 could not be confirmed from a source in this session. (From memory, not verified: Paul Cercueil is the listed MAINTAINERS entry for Ingenic JZ47xx SoCs; Zhou Yanjie's last visible series found here are from 2021–2022.)
- No source found for mainline status of an X1000 SLCD/LCD driver, the X1000 internal codec, or battery/AXP192 on X1000 boards.
- The upstream "applied" claims come from the port author's own notes; they were not cross-checked against lore.kernel.org.

## Vendor kernel: which one does HiBy OS ship, is the source available, and is "stock kernel + new root filesystem" a viable shortcut?

### Takeaway
On the X1600 devices HiBy OS runs Ingenic's Linux 4.4.94 SDK kernel with roughly 38 closed HiBy modules. Reusing the stock (or lightly rebuilt) kernel and its modules under a replacement root filesystem is not just viable — it is exactly what every existing V1 custom firmware does, and it is the lowest-risk base.

### Cited Findings
- HiBy OS on the R1/R3 Pro II/V1 uses Linux 4.4.94+ (vermagic `4.4.94+ preempt mod_unload MIPS32_R2 32BIT`); userland is Buildroot 2020.02 with glibc 2.22. — [morpthis-kernel](https://github.com/cheesyserg/morpthis-kernel); [hiby-r1-linux r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)
- The kernel source used by the community is Ingenic's SDK tarball `ingenic-linux-kernel4.4.94-x1600-v6.0-20240606.tar.bz2`, built with the SDK's `mips-gcc720-glibc229` toolchain and `x1600_halley6_module_base_linux_sfc_nand_defconfig`. One project describes it as not redistributable and to be obtained separately; another publishes it as a GitHub release and notes Ingenic's FTP no longer serves it. — [edlf/hiby-custom-kernel](https://github.com/edlf/hiby-custom-kernel); [compas-kernel SDK release](https://github.com/Starnished66/compas-kernel/releases/tag/sdk-x1600-v6.0-20240606)
- The custom-kernel kit applies 18 patches (USB DAC, Type-C, GPIO expander, DSD256-over-DoP rate table, zram LZ4, deadline scheduler, removal of unused subsystems for about 1.1 MB less resident kernel) and re-implements 38 of HiBy's closed modules as open ones: sound cards, I2S/PWM/I2C/MMC controllers, DACs, panels, touch, fuel gauge, AXP2101. — [edlf/hiby-custom-kernel](https://github.com/edlf/hiby-custom-kernel)
- The V1 build (morpthis-kernel) keeps the stock 4.4.94+ version specifically so vendor modules load unchanged, takes the device tree from stock firmware, and was only statically checked before publication. Compás's V1 kernel refresh also "awaits V1 beta-tester hardware validation". — [morpthis-kernel](https://github.com/cheesyserg/morpthis-kernel); [compas-firmware V1 hardware notes](https://github.com/Starnished66/compas-firmware/blob/main/docs/tempotec-v1-hardware.md)
- Firmware format: the `.upt` is an ISO 9660 image with `ota_v0/`; `xImage` and `rootfs.squashfs` are split into 512 KiB chunks named by a chained MD5; rootfs is squashfs (lzo on stock). Flashing is done by copying `v1.upt` (plus `v1_md5.txt` on some builds) to the microSD and running the system update or recovery. — [edlf/hiby-custom-kernel](https://github.com/edlf/hiby-custom-kernel); [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke)
- Unpack/repack tooling exists for these images (`unpack.sh`/`repack.sh`, `upt_unpack.py`/`upt_pack.py`). QEMU emulation of the firmware is described as non-functional (kernel panics). — [hiby_os_crack](https://github.com/hiby-modding/hiby_os_crack); [tempotec-v1-multitool](https://github.com/Thundercok/tempotec-v1-multitool)
- A 2018 kernel list post says Ingenic's own X1000 kernel at the time was based on Linux 4.4 (reported from a search snippet; the "3.10.14" figure in the question was not confirmed by any source found). — [lkml RFC thread](https://lists.openwall.net/linux-kernel/2018/03/07/690)

### Inferences
- For DACOS the practical base is: stock 4.4.94 kernel and stock `.ko` drivers, replace only `/linuxrc` and the root filesystem contents with the Rust system. Display (`/dev/fb0`), touch and keys (`/dev/input/event*`), ALSA and the PMIC/gauge sysfs all keep working without writing any driver.
- The costs of this shortcut: a 2017-era kernel (no io_uring, old cgroup/namespace features, old ALSA), a glibc 2.22 userland ABI if any stock library is reused, and dependence on closed modules whose behaviour (for example codec init done inside `hiby_player`) may have to be reverse-engineered.
- GPL source for the *kernel* is effectively available through the Ingenic SDK; HiBy's own modules are not, so "source available" is partial.

### Gaps
- No evidence was found of a formal GPL source release from HiBy or TempoTec for these devices.
- Which kernel the older X1000-based HiBy OS players (HiBy R3 Pro, Shanling Q1, FiiO M3K) ship, and where their source drops live, was not confirmed in this session.
- Whether audio on the V1 works without `hiby_player` initialising the codec is listed as unverified even on the R1 ([r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)).

## Bootloader, USB boot ROM and tools: how do people flash and unbrick these players?

### Takeaway
There are three layers of recovery: the firmware's own SD-card updater, a recovery kernel + rootfs in separate flash partitions started by a key at power-on, and the SoC's mask-ROM USB boot mode, which works even with empty flash. As long as the `uboot` partition and the recovery pair are left alone, a bad kernel or rootfs is recoverable from an SD card; the ROM mode is the last resort and for the V1 a cloner recovery image is published.

### Cited Findings
- On the R1 the boot chain is a U-Boot SPL in falcon mode (about 16 KB used of a 512 KB `uboot` partition) that loads a legacy uImage directly from the `kernel` slot (load/entry 0x80F00000 on stock) with no display init before Linux. Holding Volume Up at power-on, or an `ota:kernel2` flag, boots the recovery slot (`kernel2` + `rootfs2`), where HiBy's `recoveryd` installs `r1.upt` or `update.upt` from the SD card. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- "The recovery code lives in U-Boot, which no image modifies", so a kernel that fails to boot can always be recovered via Power + Volume Up with the `.upt` on the SD card (stated for R1/R3 Pro II). — [edlf/hiby-custom-kernel](https://github.com/edlf/hiby-custom-kernel)
- USB boot ROM on the X1600: holding Next while the R1 resets makes it enumerate as `Ingenic USB BOOT DEVICE`, USB ID `a108:eaef`; it can also be entered from Linux with `devmem 0x100000cc 32 0x42575302; sync; reboot -f`. A `usbboot.py` tool boots a kernel into RAM without writing flash. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- The community unbricking guide covers the R1, R3 II 2025 and **TempoTec Variations V1**, with recovery cloner images in the repository. It uses Ingenic Cloner 2.5.80.2 (Windows or Ubuntu builds only), loads two preloaders, erases NAND, then writes bootloader, kernel and rootfs in about a minute. If recovery mode still boots, the guide says to use that instead. — [hiby_os_crack UNBRICKING.md](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/UNBRICKING.md)
- A reported failure: on a newer R1 (v2 firmware) the cloner stalled at stage 2; the reply said the v2 bootloader expects an extra `ota_compatibility.in` file. — [hiby_os_crack issue #50](https://github.com/hiby-modding/hiby_os_crack/issues/50)
- Other tools that turned up: an Ingenic U-Boot build for the R1/R3 Pro II with fastboot, and an `ingenic-flash-tool` release titled "Native X1600EN flashing". — [edlf/hiby-uboot-old](https://github.com/edlf/hiby-uboot-old); [will-tm/ingenic-flash-tool v0.7.0](https://github.com/will-tm/ingenic-flash-tool/releases/tag/v0.7.0)
- On X1000 players, Rockbox's `jztool` uses the same kind of ROM mode ("a built-in feature of the CPU", USB ID A108:1000): hold a per-device key while plugging in USB, `jztool fiiom3k load bootloader.m3k` runs the Rockbox bootloader purely in RAM, and from its menu the original boot partition can be backed up, replaced or restored. Prebuilt binaries exist for Windows, macOS and Linux. — [Rockbox JztoolInstall](https://www.rockbox.org/wiki/JztoolInstall.html)
- Rockbox added "jztool enchancements for X1600 SoCs" on 2026-09-16. — [Rockbox MajorChanges](https://www.rockbox.org/wiki/MajorChanges)

### Inferences
- Because the ROM USB mode can load code into RAM, the safest development loop on the V1 is USB-boot a test kernel/initramfs into RAM and never write flash until it works; the R1 project's `usbboot.py`/Rockbox-based `jztool` are the macOS-friendly route, since Ingenic's Cloner has no macOS build.
- The USB-boot key on the V1 is probably one of the track keys (the R1 uses Next), but this is a guess; the software `devmem` method needs root ADB first.
- Rule for DACOS: never write `uboot`, `kernel2`, `rootfs2` or `ota`. With those intact, any DACOS mistake is fixable with the stock `v1.upt` on a microSD card.

### Gaps
- The V1's own USB-boot key combination and recovery key combination were not found in a source (Compás's V1 notes list both as not stated).
- Whether mainline U-Boot supports the X1000 or X1600 was not answered by any source found. (From memory, not verified: mainline U-Boot's Ingenic support covers only the JZ4780/CI20; X1000/X1600 U-Boot exists only in Ingenic's vendor tree and forks.)
- No documentation of the wire protocol of the Ingenic boot ROM was collected; the Rockbox `utils/jztool` source is the reference to read.

## Rockbox: status of the native X1000 port in 2026, what its bootloader offers, and is Rockbox a realistic base?

### Takeaway
Rockbox's native X1000 ports (FiiO M3K, Shanling Q1, AIGO Eros Q/K and clones) are stable, shipped in Rockbox 4.0 (April 2025) and still maintained in late 2026 — and Rockbox gained initial native **X1600** support and a "complete" native HiBy R1 port in October 2026. Rockbox is the best existing driver reference and a proven tiny-RAM player, but it is a C single-address-space firmware with no Bluetooth, so it fits DACOS as a reference or as a bootloader, not as a base for a multi-process Rust system.

### Cited Findings
- Rockbox 4.0 was released on 1 April 2025 and added the AIGO Eros Q/K, FiiO M3K and Shanling Q1 among others. — [Hackaday](https://hackaday.com/2025/04/19/rockbox-4-0-released/)
- Eros Q/K hardware (first revision): X1000 at 1.0 GHz with 32 MB in-package LPDDR, 1 Gbit NAND (ATO25D1GA), AXP192 PMU, PCM5102A DAC, 320x240 2" LCD, 1300 mAh battery. Later revisions changed DAC (ES9018K2M), LCD controllers, PMU (AXP2101) and Bluetooth chip. — [Rockbox AIGOErosQK wiki](https://www.rockbox.org/wiki/AIGOErosQK)
- The native port is "the preferred way" on Eros Q/K; a hosted port (Rockbox running as an app on the original Linux firmware) also exists. Bluetooth and USB-DAC mode are missing in both; the native port needs a FAT32 card (no exFAT). — [Rockbox AIGOErosQK wiki](https://www.rockbox.org/wiki/AIGOErosQK)
- Dual boot on Eros Q: Power boots Rockbox, Play + Power boots the original firmware, Volume Up + Power opens the Rockbox bootloader menu (USB mode, restore backup, vendor recovery). Installation is by vendor-style `update.upt` or by `jztool` over USB. — [Rockbox AIGOErosQK wiki](https://www.rockbox.org/wiki/AIGOErosQK)
- Rockbox git history shows the X1000 bootloader gained multiboot in March 2022 and Linux-boot fixes (command-line passing, USB) in July 2022; an original-firmware boot option was added for the Eros Q in April 2022. Original-firmware boot works on the Q1 but hangs the kernel on the M3K, where it is disabled. — [rockbox.git log for firmware/target](https://git.rockbox.org/cgit/rockbox.git/log/firmware/target?id=1b383ef480); [jztool README mirror](https://git.lenord.me/devs/foxbox/src/branch/master/utils/jztool)
- 2025–2026 Rockbox changes relevant here: "New hosted port for the Hiby R1 and R3ProII DAPs" (2025-12-27); "Support USB DAC mode on the Hiby R1" (2026-07-22); "jztool enchancements for X1600 SoCs" (2026-09-16); "Initial support for the Ingenic X1600 SoC" (2026-10-21); "hibyr1: complete the native R1 port" (2026-10-30); "ErosQ hardware variations are now entirely detected at runtime" (2026-11-14); "Retire 'unusable' hosted port for the FiiO M3K" (2026-10-24). No entry mentions TempoTec. — [Rockbox MajorChanges](https://www.rockbox.org/wiki/MajorChanges)
- One V1 project mentions that its native C player replaced "an earlier Rockbox experiment" on the V1. — [tempotec-v1-multitool](https://github.com/Thundercok/tempotec-v1-multitool)

### Inferences
- Chain-loading Linux from the Rockbox X1000 bootloader is demonstrated (that is how "boot original firmware" works). A `no_std` Rust image could be loaded the same way if packaged as Rockbox expects, but on the V1 it is unnecessary: the stock SPL already loads any legacy uImage from the `kernel` slot, and the ROM can load one over USB.
- Rockbox as the OS base — pros: boots in a couple of seconds, runs comfortably in 32 MB, best-in-class power management on these SoCs, mature codecs, and (since October 2026) real X1600 clock/NAND/LCD/audio code to read. Cons: no process model, no memory protection, cooperative-style threading in C, no Bluetooth or Wi-Fi stack, FAT32-only native storage, and none of DACOS's architecture (separate Rust services, SQLite, A/B updates) maps onto it.
- A native Rockbox port to the V1 now looks tractable for the Rockbox project (R1 native port exists; V1 differs in panel and DAC), which would give the user a second, independent working firmware to compare against.

### Gaps
- No measured battery-life or boot-time comparison between HiBy OS and Rockbox on X1000/X1600 players was found.
- The exact payload format the Rockbox X1000/X1600 bootloader accepts for a third-party kernel was not read from source.
- Whether a Rockbox V1 target is in progress is unknown (no forum reply, no MajorChanges entry).

## Other OS options on MIPS32 with ~32–64 MB RAM (brief)

### Takeaway
No evidence was found of a maintained RTOS port (RT-Thread, Zephyr, NuttX) or a Rust-native kernel for the X1000/X1600; minimal Linux (Buildroot-style) is the only option with drivers for this hardware.

### Cited Findings
- HiBy OS itself is a Buildroot 2020.02 userland on Linux 4.4.94, i.e. the "minimal Buildroot Linux" option is what the device already ships. — [hiby-r1-linux r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)
- A mainline kernel plus a small initramfs and "the app of your choice" is a working configuration on the sibling R1. — [hiby-r1-linux](https://github.com/mgcrea/hiby-r1-linux)

### Inferences
- A bare-metal or RTOS route would mean writing NAND, display, I2S, DAC, PMIC, USB and (hardest) Bluetooth support from scratch; Rockbox is the only non-Linux system that has done most of that for this SoC family.

### Gaps
- A search for RT-Thread, NuttX and Zephyr support for Ingenic X1000 returned nothing usable. (From memory, not verified: RT-Thread once carried an X1000 BSP; Zephyr's MIPS support is limited to generic/QEMU targets; none of Redox, Tock or Hubris target MIPS32.)
- OpenWrt support for X1000/X1600 was not researched.

## Rust on 32-bit little-endian MIPS in 2026: tiers, std, float ABI, known breakage, cross-compiling from macOS

### Takeaway
Every MIPS target is Tier 3 in Rust: no rustup-installable std, so nightly plus `-Zbuild-std` (or a self-built toolchain) is mandatory. It works in practice — a 2026 project runs Rust apps on the R1 — but the choice of libc matters enormously: Rust's built-in `mipsel-unknown-linux-musl` and `-uclibc` targets are soft-float, and soft-float audio decoding was measured at roughly one-ninth the speed of the hard-float glibc target.

### Cited Findings
- All MIPS targets are Tier 3 on the current platform-support page: `mipsel-unknown-linux-gnu` (std ✓, host tools ✓, "kernel 4.4, glibc 2.23"), `mipsel-unknown-linux-musl` (std ✓, musl 1.2.5), `mipsel-unknown-linux-uclibc` (std ✓), `mipsel-unknown-none` (no_std only, "Bare MIPS (LE) softfloat"), `mipsel-mti-none-elf` (no_std, "Bare MIPS32r2 (LE) softfloat"). Tier 3 means "the Rust project does not build or test automatically... Official builds are not available." — [Rust platform support](https://doc.rust-lang.org/nightly/rustc/platform-support.html)
- The MIPS Linux targets were demoted from Tier 2 to Tier 3 in rust-lang/rust PR #113274 (Rust 1.72, 2023). — [docs commit referencing the demotion](https://cdn05042023.gitlink.org.cn/dnrops/rust/commit/fccf9ec22488c778df012345f58c5f49be756fce)
- The `mipsel-unknown-linux-gnu` target page: maintainer @LukasWoodtli; "Rust does not ship pre-compiled artifacts for this target"; cross-compiling needs a mipsel GNU C toolchain. — [mipsel-unknown-linux-gnu target page](https://doc.rust-lang.org/nightly/rustc/platform-support/mipsel-unknown-linux-gnu.html)
- Target specs: `mipsel-unknown-linux-gnu` is `cpu = mips32r2`, features `+mips32r2,+fpxx,+nooddspreg` (hard float, O32), `max_atomic_width = 32`. `mipsel-unknown-linux-musl` is `+mips32r2,+soft-float`, `max_atomic_width = 32`. — [gnu target spec](https://doc.rust-lang.org/nightly/nightly-rustc/src/rustc_target/spec/targets/mipsel_unknown_linux_gnu.rs.html); [musl target spec](https://doc.rust-lang.org/nightly/nightly-rustc/src/rustc_target/spec/targets/mipsel_unknown_linux_musl.rs.html)
- All these targets carry a footnote that NaN handling is non-compliant (signalling-NaN bit inverted relative to what Rust expects; issue #68925). — [Rust platform support](https://doc.rust-lang.org/nightly/rustc/platform-support.html)
- The R1 mainline project builds its apps as MIPS32r2 hard-float against glibc 2.22 using the Rust target string `mipsel-unknown-linux-gnu.2.22`, and says musl is unsuitable because it is soft-float on MIPS: measured MP3 decoding was 16.5x real time hard-float versus 1.9x soft-float. `/proc/cpuinfo` on the X1600E reports an FPU. — [hiby-r1-linux r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md); [kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- No 64-bit atomics: `std::sync::atomic::AtomicU64` does not exist on 32-bit MIPS, and crates that use it fail with E0432; the standard fix is `portable-atomic` (with its fallback) gated on `target_has_atomic = "64"`. Reported in 2025–2026 for gotatun, helix, smithay, tokio-tar and others. — [mullvad/gotatun issue #209](https://github.com/mullvad/gotatun/issues/209); [helix PR #16403](https://github.com/helix-editor/helix/pull/16403)
- A 2026 report shows `cargo +nightly check -Z build-std=std,panic_abort` passing for `mipsel-unknown-linux-musl` after one dependency was patched for atomics (compile check only, not a linked binary). — [Amperstrand/fips issue #162](https://github.com/Amperstrand/fips/issues/162)
- `ring` 0.17.7 compiles for `mipsel-*` (little-endian) while big-endian `mips-*` failed at the time. — [briansmith/ring issue #1866](https://github.com/briansmith/ring/issues/1866)
- LLVM's MIPS backend: in a September 2024 LLVM review, a reviewer stated there was no maintainer for MIPS and no buildbots. — [cfe-commits thread, PR #107744](https://lists.llvm.org/pipermail/cfe-commits/Week-of-Mon-20240916/622003.html)
- MXU (Ingenic's SIMD extension): support exists in QEMU's emulator and the Linux kernel has emulation for a few MXU load opcodes; nothing found shows MXU support in LLVM/Clang. The X1000 CPU is described in mainline as `xburst-fpu1.0-mxu1.1`. — [QEMU mxu_translate.c](https://qemu.googlesource.com/qemu/+/refs/tags/v7.2.5/target/mips/tcg/mxu_translate.c); [kernel patch thread](https://lkml.iu.edu/hypermail/linux/kernel/2306.1/01814.html); [x1000.dtsi](https://github.com/torvalds/linux/blob/master/arch/mips/boot/dts/ingenic/x1000.dtsi)
- Buildroot's Rust support for MIPS has historically been awkward: a 2020 thread found the rustc target option was only enabled with a glibc toolchain and that the uClibc MIPS target was Tier 3 and unsupported there. — [Buildroot list thread](https://lore.kernel.org/buildroot/CAPAYC_zexzuMfp9F=d8KL-jS8TxQF1sqh07W_zT9J9AiK0rjgA@mail.gmail.com/)
- On macOS the R1 project builds the kernel inside an arm64 Docker image and keeps the kernel tree in a Docker volume because Linux needs a case-sensitive filesystem; Compás's packaging lists Linux as a requirement. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md); [compas-firmware](https://github.com/Starnished66/compas-firmware)

### Inferences
- Recommended target for DACOS userspace: `mipsel-unknown-linux-gnu` (hard-float), nightly with `-Zbuild-std=std,panic_abort`, pinned nightly version, linking against glibc 2.22 if stock libraries are reused or against a newer glibc if DACOS ships its own root filesystem. The `.2.22` suffix in the R1 project's target string is the cargo-zigbuild convention for pinning a glibc version, which suggests cargo-zigbuild (Zig as the cross linker) works from a Mac for this target; the document does not name the tool, so treat this as a strong hint rather than a confirmed recipe.
- If static musl binaries are wanted, a custom target JSON (musl with hard-float, matching a hard-float musl build from Buildroot) is required; Rust's stock musl target would silently give soft-float and wreck decoder performance.
- No MXU from Rust: all DSP (resampling, EQ, decoding) runs on scalar MIPS32r2 with a single-precision-oriented FPU. Budget CPU accordingly: MP3 at 16.5x real time implies FLAC and plain PCM are easy, while heavy DSP (high-quality resampling, convolution, DSD-to-PCM) on a single 1 GHz core needs care and fixed-point paths are worth considering.
- Being Tier 3 with an unmaintained LLVM backend means miscompilations or std breakage can land in any nightly without anyone noticing; pin the toolchain and keep an on-device test suite.
- Buildroot is still fine for the kernel, busybox, glibc, BlueZ and image assembly; build the Rust binaries outside Buildroot's Rust package (plain cargo with the Buildroot cross-gcc as linker) and copy them into the rootfs overlay.

### Gaps
- No source was found for the MIPS build status of `rusqlite` (bundled SQLite), `symphonia`, `cpal`/`alsa`, `rustls` or `aws-lc-rs`. Expectation only: C-backed crates (`rusqlite` bundled, `alsa-sys`) need nothing more than the cross C compiler; pure-Rust `symphonia` should build; `aws-lc-rs` on MIPS32 is doubtful, so prefer `ring`. One search snippet said tokio and crossbeam already gate on `target_has_atomic = "64"`; not verified against their source.
- Current (2026) state of Buildroot's `rust`/`rust-bin` packages for mipsel was not confirmed; the cited thread is from 2020.
- Whether `cross` (cross-rs) still ships a working mipsel image in 2026 was not checked.
- No 2025–2026 statement on LLVM MIPS backend maintenance was found; the cited remark is from 2024.

## Memory budget: what does a minimal Linux and a Rust system cost on 32/64 MB?

### Takeaway
On the X1600's 64 MB, a mainline kernel leaves about 57 MB visible and about 50 MB free at a bare console; the stock player alone holds about 14 MB resident, and a full LVGL-based replacement firmware runs in 15–18 MB. A four-process Rust design is feasible in 64 MB if each process is kept small and the system is treated as having about 30–35 MB for all of DACOS; on a true 32 MB X1000 it would not be.

### Cited Findings
- R1 (64 MB, `mem=64M@0x0`), mainline kernel: 56,960 KB total and 49,864 KB free at the console; about 49 MB before the player starts; 34.7 MB available with the author's player running; 12.9 MB available with Wi-Fi on; `MemAvailable` never below 8.3 MB in mixed-load runs. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md); [r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)
- Stock HiBy OS on the R1: about 15 MB free while `hiby_player` runs, about 19 MB available under the stock player; a stopped `hiby_player` keeps 14 MB resident. — [r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md); [kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- Sonix on the V1: "55.6 MB RAM limit", typical active use 15–18 MB, at most 2 decoded artwork images in RAM, 8 recycled list rows, glibc `mallopt`/`malloc_trim` tuning, dual 240x32 partial RGB565 line buffers instead of a full framebuffer, ALSA thread at SCHED_FIFO 80 with 300 ms pre-roll. — [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke)
- Every community kernel for these devices adds compressed RAM swap: 24 MiB zram with LZ4 and swappiness 100 (HiBy custom kernel, morpthis, Compás), or 20 MB with swappiness 20 (Sonix). — [edlf/hiby-custom-kernel](https://github.com/edlf/hiby-custom-kernel); [morpthis-kernel](https://github.com/cheesyserg/morpthis-kernel); [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke)
- Kernel trimming on the vendor kernel (dropping mac80211, NTFS, GBK codepage, Bluetooth AMP) saved about 1.1 MB resident; replacing the closed 860 KB Wi-Fi module with `brcmfmac` (165 KB) saved more. — [edlf/hiby-custom-kernel](https://github.com/edlf/hiby-custom-kernel)
- The mainline R1 flash kernel is 5.16 MB compressed against a 5 MiB slot limit; the SD-card kernel is about 12.4 MB uncompressed with Wi-Fi built in. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- The Eros Q's X1000 has 32 MB RAM and runs Rockbox natively. — [Rockbox AIGOErosQK wiki](https://www.rockbox.org/wiki/AIGOErosQK)

### Inferences
- Budget sketch for 64 MB (derived from the figures above, not measured): about 7 MB lost to kernel/reserved, about 50 MB free at idle; allow 8–10 MB for BlueZ + bluez-alsa + Wi-Fi when radios are on; leave 8 MB headroom for page cache; that leaves roughly 30 MB for all DACOS processes, UI buffers and SQLite.
- Design consequences: (1) one multi-call binary or at most two processes (audio daemon + everything else) rather than four independently linked Rust binaries — each separate static Rust binary duplicates std and allocator overhead, and a multi-call binary shares text pages; (2) `panic = "abort"`, `opt-level = "s"`/`"z"` for non-DSP crates with `opt-level = 3` only on decoder/DSP crates, LTO, `codegen-units = 1`, strip; (3) no general async runtime in the audio path — plain threads and blocking I/O; a current-thread executor at most elsewhere; (4) cap SQLite with `PRAGMA cache_size` at 1–2 MB and avoid `mmap`; (5) a 240x320 RGB565 frame is only about 150 KB, so the UI can afford a real back buffer, but decoded album art must be bounded.
- zram swap is reasonable (all community firmwares use it); swap on the SPI NAND is a bad idea for wear and latency. zram costs CPU on a single core, so the audio thread should be `mlockall`-ed and real-time priority.
- A true 32 MB X1000 device would leave on the order of 15–20 MB after the kernel, which is not enough for Linux + BlueZ + a multi-process Rust system; there Rockbox-style firmware is the realistic choice.

### Gaps
- No measured RSS for a minimal Rust daemon on MIPS was found; the Rust numbers above are engineering judgement.
- No source measured busybox-only idle memory on the vendor 4.4.94 kernel.

## Storage and root filesystem on SPI NAND: UBI/UBIFS vs squashfs, A/B updates, wear

### Takeaway
The R1 (and by all signs the V1) has a 128 MiB SPI NAND already laid out as main kernel+rootfs plus a recovery kernel+rootfs — effectively a built-in "A plus rescue" scheme. DACOS should reuse that layout (read-only squashfs for the system, UBIFS only for small mutable data, music and database on the SD card) instead of inventing symmetric A/B slots.

### Cited Findings
- R1 flash: Winbond W25N01GV, 128 MiB, 128 KiB erase blocks, 2048-byte pages. Partitions: `uboot` 512 KB; `kernel` 5 MB; `rootfs` (stock squashfs 37.5 MB, slot described as 45 MB); `kernel2` 5 MB (recovery kernel); `rootfs2` 24 MB (recovery); `ota` (boot-slot flag); `userdata` (UBI/UBIFS, mounted at `/usr/data`); a 3 MiB `hiby` area at 0x7d00000. Only `kernel` and `rootfs` are writable at the MTD layer in the mainline port. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md); [r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)
- Stock root is a read-only squashfs on a bad-block-aware MTD block device (`root=/dev/mtdblock_bbt_ro2 rootfstype=squashfs ro`). — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- Sonix shrinks its V1 root image from about 50 MB to about 20 MB by stripping binaries and using squashfs with XZ; the mainline R1 system image is 14.3 MB. — [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke); [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- The R1 mainline project sidesteps flash wear and bricking risk for updates: the flash kernel kexecs a newer kernel from the SD card, falls back to the flash kernel if the card kernel fails to come up, and Volume Down forces the flash kernel. Persistent app state lives on the SD card because `/usr/data` is in RAM there. — [hiby-r1-linux README](https://github.com/mgcrea/hiby-r1-linux); [r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)
- The V1 has no user-accessible internal storage; music lives on microSD (exFAT/FAT32). — [HiFi Oasis](https://www.hifioasis.com/dap/tempotec-variations-v1/); [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke)

### Inferences
- A/B feasibility: two symmetric slots of (5 MB kernel + ~20 MB squashfs) fit inside the existing `rootfs` + `rootfs2` space only if the partition table and the bootloader's slot logic are changed — which means touching `uboot`, the one thing that should never be touched. Lower-risk equivalent: slot A = `kernel` + `rootfs` (DACOS), rescue = untouched stock `kernel2` + `rootfs2`; updates are written to slot A only after verification, and the `.upt` + recovery path is the rollback. An optional second level is the R1 project's trick: a small, rarely-updated flash system that boots the real system image from the SD card with automatic fallback.
- Use squashfs (xz or zstd if the kernel has it; the 4.4 vendor kernel limits choices) for the system and UBIFS for a few MB of settings. Put the SQLite library database on the SD card or, if on NAND, use WAL with infrequent checkpoints; a 128 MiB SLC SPI NAND tolerates occasional writes well, but a constantly rewritten database is the main wear risk.
- Image size discipline matters: the kernel slot is 5 MiB and the mainline kernel is already within about 78 KB of it.

### Gaps
- V1-specific partition sizes and NAND part number were not found.
- No UBI overhead or endurance figures for this NAND were collected.
- Whether the stock SPL verifies anything about the kernel image (CRC only vs signature) was not established; community kernels boot, so no signature check is implied.

## Boot time and power: cold boot, suspend, battery life

### Takeaway
Linux on this hardware reaches a usable userspace in roughly 7–11 seconds from reset in the measurements available, and suspend-to-RAM works on the X1600 once the vendor's DRAM self-refresh sequence is ported (about 14 mA at the USB input suspended versus 78 mA idle). No trustworthy battery-life comparison between HiBy OS and Rockbox was found.

### Cited Findings
- Mainline R1 timings: serial shell about 3 s after the kernel is entered (USB boot); ADB back about 7–8 s after a reboot from the flash kernel; "kernel up about 11 s after reboot" in the device notes; wake from suspend 0.65 s, of which 425 ms is the display powering up. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md); [r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)
- Suspend on the X1600: mainline Ingenic suspend did not work, so the vendor DRAM self-refresh sequence was ported; wake sources are the Power key and RTC alarm; 31 of 31 wakes in one test series. Measured at the 5 V USB input with charging off: 78 mA idle with the player running, 14 mA suspended. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- The stock SPL boots Linux directly (falcon mode) with no display initialisation before the kernel. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- The out-of-tree Ingenic-community kernel lists suspend as working on X1000. — [Ingenic-community/linux](https://github.com/Ingenic-community/linux)
- V1 battery: 1,400 mAh. — [HiFi Oasis](https://www.hifioasis.com/dap/tempotec-variations-v1/)
- Sonix's boot tuning on the V1 consists of the performance governor, disabling autostart daemons and raising priority; no boot duration is published. — [sonix-player-by-qirke](https://github.com/qir3k/sonix-player-by-qirke)

### Inferences
- Rough battery arithmetic from the R1 numbers (an estimate, not a measurement): 78 mA at 5 V is about 0.39 W at the input; a 1,400 mAh 3.8 V cell holds about 5.3 Wh, suggesting on the order of 12–14 hours of screen-on idle if conversion losses are ignored, before DAC/amp load. Real playback life depends mostly on the DAC/amp path and whether the SoC can idle between audio buffers.
- For DACOS, the boot-time levers are: keep the SPL falcon path, a small kernel, a squashfs root, a Rust PID 1 that draws the first frame before starting Bluetooth/Wi-Fi/database scan. Suspend-to-RAM with fast wake (well under 1 s) matters more for perceived speed than shaving cold boot.

### Gaps
- No published stock HiBy OS cold-boot time for the V1, and no playback battery-life figure in hours for the V1 under HiBy OS, were found.
- No HiBy OS vs Rockbox battery comparison on any X1000/X1600 player was found.
- Whether suspend works reliably on the vendor 4.4.94 kernel under a custom userspace on the V1 is untested in the sources ("sleep/wake" is on Compás's list of things still needing on-device testing).

## Recommended lowest-risk bring-up sequence

### Takeaway
Start from the stock kernel and its drivers, get root ADB and full flash backups, and replace userspace one piece at a time with Rust; treat a mainline kernel as a later, optional track built on the HiBy R1 patch set. Never write the bootloader or recovery partitions.

### Cited Findings
- Root ADB on the V1 is achievable by repacking stock firmware with an `enable-adb` patch; NAND partitions can be dumped over ADB with recorded hashes. — [tempotec-v1-multitool](https://github.com/Thundercok/tempotec-v1-multitool)
- A full ROM-level recovery image for the V1 exists for the Ingenic cloner; SD-card recovery works as long as bootloader and recovery partitions are intact. — [hiby_os_crack UNBRICKING.md](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/UNBRICKING.md)
- The stock system exposes standard Linux interfaces an app can use directly: `/dev/fb0` (RGB565), `/dev/input/event*`, ALSA card 0, backlight and battery sysfs; the stock launcher script reboots the device when `hiby_player` exits. — [hiby-r1-linux r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)
- Rust apps built for `mipsel-unknown-linux-gnu` (glibc 2.22, hard-float) run on this userland. — [hiby-r1-linux r1-device.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md)
- A kernel can be booted into RAM over USB without writing flash, and UART2 is the console at 3,000,000 baud. — [hiby-r1-linux kernel.md](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)

### Inferences
Suggested order (each step is reversible until step 7):
1. **Identify the unit.** Confirm V1 vs V1-A, firmware version, SoC id and DAC module names before trusting any guide. Keep the stock `v1.upt` and the cloner recovery image.
2. **Root shell + backups.** Flash an ADB-enabled repack of stock; dump all MTD partitions and hash them; record `/proc/mtd`, `/proc/cpuinfo`, loaded modules, `/sys/firmware/fdt`.
3. **Toolchain proof.** Cross-build a Rust hello-world (nightly, `-Zbuild-std`, hard-float gnu target), push over ADB, run it. Then a test that exercises float maths and atomics.
4. **Hardware probes from Rust, stock system still running.** Draw to `/dev/fb0`; read touch and keys; then stop `hiby_player` and play a sine wave through ALSA to learn what codec setup the stock player was doing.
5. **Audio daemon first, UI second.** Bring up the Rust audio path (decode → ALSA) as a standalone binary with real-time priority; measure CPU per format. Then the UI process against the framebuffer.
6. **Swap userspace on the SD card before touching flash.** Run DACOS from the card under the stock kernel and init (chroot or launcher replacement) so a reboot always returns to stock.
7. **Own rootfs.** Build a squashfs with Rust PID 1 + stock kernel modules, package as `.upt`, flash only `rootfs` (and later `kernel`). Verify SD-card recovery works before relying on it.
8. **Later/optional: mainline track.** Port the R1 Linux 7.x patch set to the V1 (device tree, 8080-bus panel, dual DAC), USB-boot it to RAM for testing, and only then consider flashing it.
9. **Bluetooth and Wi-Fi last**, reusing stock BlueZ/bluez-alsa/wpa_supplicant binaries first, as the R1 project does.

### Gaps
- Whether opening the V1 exposes usable UART pads (for the 3 Mbaud console) was not found; USB gadget serial/ADB is the documented route.
- No one in the sources has published a hardware-validated custom *kernel* for the V1 specifically; V1 kernels were statically checked or awaiting testers as of the pages read.
