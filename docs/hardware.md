# DACOS: Target Hardware (TempoTec Variations V1)

Draft v0.2 · 2026-12-18 · Part of the [DACOS PRD](PRD.md)

> **What changed in v0.2.** DACOS no longer targets a custom board. It targets an existing player: the **2025 TempoTec Variations V1**. This document is now an inventory of that device, not a design. The v0.1 custom-hardware design (i.MX 8ULP, ES9039Q2M, Kaleido 3 e-ink) is kept in [archive/v0.1-custom-hardware](archive/v0.1-custom-hardware/hardware.md).

> **How far to trust this page.** Nothing here was measured by this project. Most facts come from a handful of one-person GitHub repositories created between October and December 2026, each based on a single unit. They agree with each other on the important points, but none is a vendor document. **Stage 0 of the [roadmap](PRD.md#8-release-plan) re-reads every fact below from the owner's own unit before it is relied on.** Each row carries an evidence level.

**In one line:** a 1 GHz single-core MIPS Linux computer with 64 MB of RAM, no GPU, a 2-inch 240×320 touch LCD, six buttons, two CS43131 DACs, and one 2.4 GHz Wi-Fi + Bluetooth chip. Its firmware is unsigned, and other hobbyists already run replacement players on it.

---

## 1. Which "V1" this is

"TempoTec V1" names two unrelated generations. Tools and firmware for one must never be used on the other, even though both use an update file called `v1.upt`.

| | **2025 Variations V1 (the DACOS target)** | 2019 V1 / V1-A (not supported) |
|---|---|---|
| Tell-tale | 3.5 mm **and 4.4 mm** jacks, Wi-Fi | Two microSD slots, no Wi-Fi |
| SoC | Ingenic X1600E | Unconfirmed (X1000-class by inference only) |
| DAC | 2× CS43131 | None (V1) / AK4377ECB (V1-A) |
| Modding | Active scene in 2026, documented firmware format, recovery image published | One old custom firmware, no documented unbrick route |

---

## 2. Block diagram

```mermaid
flowchart TB
    BAT["Li-ion 1400 mAh"] --> PMIC["AXP2101 PMIC<br/>+ CW2015 fuel gauge"]
    PMIC --> SOC

    subgraph SOC["Ingenic X1600E"]
        CPU["XBurst1 MIPS32r2<br/>1.0 GHz, FPU, single core"]
        RAM["64 MB LPDDR2<br/>(in package)"]
        SFC["SFC → SPI NAND 125 MiB"]
        SLCD["SLCD (8080 bus)"]
        AIC["I2S"]
        OTG["USB 2.0 OTG (DWC2)"]
        MSC["SD/SDIO hosts"]
    end

    SLCD --> LCD["ST7789 LCD 240×320<br/>RGB565"]
    TOUCH["Hynitron CST8xx touch (I2C)"] --> CPU
    KEYS["6 keys<br/>2 GPIO + 4 on an ADC ladder"] --> CPU
    AIC --> DAC["2× CS43131<br/>I2C 0x30 / 0x33"]
    DAC --> J35["3.5 mm"]
    DAC --> J44["4.4 mm balanced"]
    MSC --> SD["microSD (music)"]
    MSC -->|SDIO + UART| RADIO["BCM43438-A1<br/>Wi-Fi b/g/n 2.4 GHz + Bluetooth"]
    OTG --> TYPEC["USB-C via TCS1421 switch"]
```

---

## 3. Inventory

| Part | What is known | Evidence |
|---|---|---|
| SoC | Ingenic X1600 family: MIPS32r2 little-endian (o32), 1.0 GHz XBurst1 core with hardware FPU. No usable SIMD from Rust (LLVM has no MXU support). | Module names and kernel `vermagic` on one unit. **Chip marking never photographed**; "X1600E" is inferred from the 64 MB RAM. |
| RAM | 64 MB (`mem=64M`). About **57 MB visible to Linux**; about **27 MB free with the stock player idle**. | Root shell on one unit |
| Flash | SPI NAND, 125 MiB, 128 KiB erase blocks, 7 MTD partitions (see §4). Part number unknown. | `/proc/mtd` and a full dump by one owner |
| Display | ST7789, 240×320, 16 bpp RGB565, 8-bit 8080 bus, `/dev/fb0` with a 240×640 virtual area. About 200 ppi, 30.5 × 40.6 mm active area. | `lsmod`, sysfs, stock scripts; ppi is arithmetic |
| Touch | Hynitron CST8xx, single touch, evdev | Stock modules |
| DAC / amp | 2× Cirrus CS43131 (integrated headphone drivers) at I2C 0x30 and 0x33. Outputs: 3.5 mm and 4.4 mm balanced. | I2C device-ID read. The vendor module is named `codec_cs43198_dual`, which is why some notes say CS43198. |
| Audio driver layer | HiBy `sa_sound_hbc3000` on top of ALSA card 0. Output port is switched with a vendor control (`ot_device_analog_switch_port headset` / `balance`). | Module list, stock scripts |
| Radios | Broadcom BCM43438-A1 (AP6212A-class) on SDIO: 2.4 GHz 802.11 b/g/n + Bluetooth. Stock uses the closed `cywdhd` Wi-Fi driver. For Bluetooth it runs **BlueZ with BlueALSA** (seen on the owner's unit 2026-12-19, §5); Broadcom's BSA programs are on the system too but are not started. | `/lib/firmware`, `dmesg`, process list. The advertised "Bluetooth 5.1" is doubtful for this chip. |
| Buttons | Six. Left: Volume Up, Volume Down. Right: Power, Previous, Play, Next. Power and one skip key are GPIO keys (can wake the device); the other four sit on an ADC ladder. | Stock module scripts |
| Power | AXP2101 PMIC, CW2015 fuel gauge, 1400 mAh cell | Drivers confirmed; capacity is the vendor spec |
| USB | One USB 2.0 High-Speed OTG controller (DWC2) behind a TCS1421 Type-C switch. ADB, mass storage and USB-DAC modes exclude each other. | Stock scripts, USB descriptors |
| Storage for music | One microSD slot | Vendor spec |
| Stock software | HiBy OS: Linux **4.4.94+** (Ingenic SDK, PREEMPT, gcc 5.2), glibc 2.22, Buildroot 2020.02.1, BusyBox init, closed `hiby_player` | Firmware 1.2 unpack |
| Stock battery life | 12.5 h on 3.5 mm, 10 h on 4.4 mm | One review measurement |

---

## 4. Flash layout and what DACOS may write

| MTD | Name | Size | Contents | DACOS may write? |
|---|---|---|---|---|
| 0 | `uboot` | 512 KiB | Bootloader | **Never** |
| 1 | `kernel` | 5 MiB | Main kernel (`xImage`) | Only through a `.upt`, and only from roadmap stage 6 |
| 2 | `rootfs` | 45 MiB | Main root filesystem (squashfs) | Only through a `.upt` |
| 3 | `kernel2` | 5 MiB | Recovery kernel | **Never** |
| 4 | recovery `rootfs` | 24 MiB | Recovery OS (applies updates) | **Never** |
| 5 | `ota` | 512 KiB | Slot flag used by the updater | **Never by hand** |
| 6 | `userdata` | 45 MiB | UBIFS, mutable | Yes (small settings and backups only) |

The reasoning behind these rules, the update file format and the recovery procedure are in [Software architecture §3](software-architecture.md#3-flashing-recovery-and-the-rules-that-never-bend).

---

## 5. Quirks that shape the design

These matter more than the headline specifications.

| Quirk | Consequence for DACOS |
|---|---|
| The audio driver allocates an **8 MiB physically contiguous buffer on every open**. After boot the largest free block is about 1 MiB, so re-opening the device without a reboot gives static. "The tight resource is contiguous memory, not total memory." | The audio process opens the ALSA device **once at boot and never closes it**. It must be written to not need restarting. |
| The four ADC-ladder keys are only reported while some process is reading the input device. A key held before the reader starts is missed. | The shell keeps `/dev/input/event*` open at all times. |
| The kernel labels the two skip keys backwards relative to where they physically sit. | Swap the two key codes in exactly one place. |
| No working jack-detect signal has been found. The stock switch driver is loaded with its detect GPIO set to −1 and always reports a headset. | No auto-pause on unplug and no automatic 3.5/4.4 mm switching until a signal is found. Output selection was to be a user setting, but the board has nothing to select (§7, ports). |
| Only Power and one skip key are wake sources. | "Press Play in a pocket while suspended" needs Power (or that skip key) first, or the device stays in a light idle state instead of full suspend while paused. |
| One USB controller. | File transfer (mass storage) and ADB cannot be active together; USB-DAC mode is deferred (see [Software §8](software-architecture.md#8-audio-engine-dacos-audiod)). |
| With Wi-Fi up, a sibling device (HiBy R1) had only about 13 MB of RAM available. | Radios are off by default; the audio read-ahead buffer shrinks while they are on. |

---

**Bluetooth as the stock system runs it** (read from the owner's unit over ADB, 2026-12-19; nothing was connected and no sound was sent):

- At boot `bt_init` starts `dbus-daemon`, switches the radio on through rfkill, loads the chip's patch with `brcm_patchram_plus --enable_hci --baudrate 3000000 --no2bytes --patchram /lib/firmware/bt_bcm/BCM4343A1_001.002.009.1010.1030.hcd /dev/ttyS0`, then starts `/usr/libexec/bluetooth/bluetoothd -E -C`, `bt-agent -c NoInputNoOutput` and `/usr/bin/bluealsa -p a2dp-source --a2dp-volume`, sets the adapter's name from `/usr/resource/bt_name`, powers the adapter **off** and touches `/tmp/bt_init_ok`. The address is kept in `/usr/data/bt_macaddr.txt`. So the daemons are always running, with the adapter off, and `hci0` exists.
- `bt_enable` is `bt-adapter --set Powered On` and `--set Discoverable On`; `bt_disable` the reverse.
- Sound: an ALSA device `bt_alsa_sink` (a `plug` over a `bluealsa` PCM with the device's address, profile `a2dp`, codec `ldac`), written to `/usr/data/alsa.conf` for the chosen device.
- On the system: `bluetoothctl`, `bt-adapter`, `bt-device`, `bluealsa-cli`, `bluealsa-aplay`; `libbluetooth`, `libldacBT_enc` and `libldacBT_abr`, `libldacdec`, `libopenaptx`, `libsbc`. Also `bsa_server` and `bt_enable_bsa.sh`, not used.
- **How the stock system runs it** (its scripts, read 2026-12-19): `bt_init` at boot starts the bus, loads the chip's firmware over `/dev/ttyS0` at 3 Mbaud (`brcm_patchram_plus`, low-power mode on), then `bluetoothd -E -C`, `bt-agent -c NoInputNoOutput` and `bluealsa -p a2dp-source --a2dp-volume`, and leaves the radio powered off. `bluealsa_profile a2dp-source|a2dp-sink` kills `bluealsa` and starts it again in the other role. **`bt_suspend` kills all of it, the bus included, and `bt_resume` starts it again**, so a program that holds a connection to the bus must be ready to make it anew. BlueZ keeps remembered devices in `/usr/data/bluetooth`. Nothing logs: there is no syslog daemon.
- **`bluealsa` can crash, and BlueZ can fall silent** (2026-12-19): when the owner's AirPods were connected from DACOS (paired, trusted, then `Device1.Connect`) with the stock player frozen, `bluealsa` died of a null read in `g_str_hash` (a GLib hash lookup with no key), BlueZ answered the connect with "Resource temporarily unavailable", and then answered nothing at all for more than four minutes, while `dbus-daemon` went on answering. Nothing restarts `bluealsa`. Cause of the crash not known.
- **The vendor's `bluetoothd` waits for the stock player** (found 2026-12-19). On each change of a profile's state (`src/service.c`, `change_state`) and in its media-player code it connects to the local socket `/var/run/sys_client`, which `hiby_player` listens on (`sys_server` uses it too), sends a line ("BT:CHANGE ...") and blocks in `recv` for the answer. With `hiby_player` stopped (`kill -STOP`, as DACOS's test runs do) the answer never comes and BlueZ stops serving D-Bus until the player runs again: that was the silence above. If the socket is not there the connect fails and BlueZ carries on, so the test runs move it aside (`mv`) while the player is frozen and move it back after. A DACOS system image either has nobody listening there or listens itself, which would also be a way to hear of connections without polling. `bluetoothd` also inherits the stock player's open files (fonts, input devices): it is started from inside it.
- **A run with that socket moved aside ended in the player restarting itself** (2026-12-19, five minutes, stock player frozen). Cause not known, and the player keeps no record of a crash: there is no `pstore` and no last kernel log. What is there: a watchdog device (`/dev/watchdog`, "ingenic watchdog probe success" at boot) that no program holds open in the stock state, and `kernel.panic` = 10, so the kernel restarts 10 s after a panic. The stock player has a call named `system_if_reboot_machine`. In the same run the sound device refused every track. A second run made the same way (120 s, a connection held for 57 s of it) went well and did not restart, so the move does not by itself do this; what did is not known. A plain run straight after, without the move, played songs and did not restart. No library on the player names the socket (the sound library, `libasound.so.2.0.0`, does not), so the sound device refusing was not the sound library looking for it; the programs that name it are `hiby_player`, `bluetoothd`, `sys_server`, `bluealsa` and the `bt-adapter`, `bt-connect`, `bt-device` and `bt-media` tools.
- **The stock player writes `/usr/data/alsa.conf` when a Bluetooth device connects** (seen 2026-12-19, written while the AirPods were connected with the stock player running): a `pcm.bluealsa:DEV=<address>` entry of type `bluealsa`, profile `a2dp`, codec `ldac`. The system's own `/usr/share/alsa/alsa.conf` does not load that file, so DACOS's use of `libasound` does not read it; `/etc/alsa/conf.d/20-bluealsa.conf` is loaded.
- **The Wi-Fi driver must not be unloaded** (tried 2026-12-23, with both radios off and nobody using it). `rmmod cywdhd` works and frees 1.3 MB, but leaves a platform device behind: loading it again fails after 37 s with "File exists" and a kernel warning in `dhd_module_init`. Until the player is turned off there is then no `wlan0`, and no power switch for Bluetooth's half of the chip either, which this driver provides (`rfkill0`). `reboot` did not get the player through after that: it stayed on the USB bus without answering ADB.
- **What the radios and the stock programs hold** (2026-12-23, memory available after each was ended, caches dropped each time): `dmrd` 0.5 MB, the first `dbus-daemon` (`--system`; nobody is connected to it) 0.2, `wpa_supplicant` and `udhcpc` 0.5, Bluetooth's four programs 1.8. `sys_server` starts `dmrd`, when the stock player asks for it.
- Versions and behaviour (2026-12-19): BlueZ 5.54, BlueALSA 4.1.1; the system bus is at `/var/run/dbus/system_bus_socket`; the adapter is `/org/bluez/hci0`, named "TempoTec V1", with no remembered devices on the owner's unit. Asked over D-Bus to power on, it was on 0.9 s later; a classic-Bluetooth search found its first device after about 3 s. BlueALSA offers no PCM until a device is connected.
- **BlueALSA's interface, as read from the player's binary** (2026-12-19; strings, not yet a call): service `org.bluealsa`; no `GetPCMs` call, the lines are listed by `org.freedesktop.DBus.ObjectManager.GetManagedObjects` on `/org/bluealsa`, as objects like `/org/bluealsa/hci0/dev_XX_XX_XX_XX_XX_XX/a2dpsrc/sink` with interface `org.bluealsa.PCM1`: properties `Device`, `Sequence`, `Transport`, `Mode`, `Running`, `Format` (16-bit number; 0x8210 is 16-bit little-endian), `Channels`, `Sampling`, `Codec`, `CodecConfiguration`, `Delay`, `SoftVolume`, `Volume`; methods `Open` (answers two file descriptors: a pipe and a command socket), `GetCodecs`, `SelectCodec`. Commands on the socket are text: `Drain`, `Drop`, `Pause`, `Resume`, answered `OK`. `/org/bluealsa` itself has `Manager1` with `Version`, `Adapters`, `Profiles`, `Codecs`. The vendor added strings of its own ("BT:CODEC %s Sampling %d", "BT:CHANGE %s AudioSource playing") beside the stock player's socket name, so BlueALSA reports to the stock player too. DACOS's Bluetooth sound is written to this reading (`dacos-bt`, `sound.rs`).
- **What BlueALSA did when called** (2026-12-19, the owner's AirPods, stock player running): the listing and `Open` are as read. `Open` does not answer until the stream with the headphones has started: 4.0 s the first time, 0.4 s the next; a caller that gives up sooner makes BlueALSA drop the stream. The AirPods' line is **AAC, 48,000 Hz, 2 channels, format 0x8210**, so this BlueALSA is built with AAC. `Volume` read 0x7f7f before the line opened and 0x0101 after (1 of 127 each side); BlueZ had a `Volume` for the stream, and setting BlueALSA's `Volume` property to 0x2424 was accepted and read back. Five seconds of 16-bit stereo were taken from the pipe in 5.5 s, `Drain` included, for 0.55 s of `bluealsa`'s processor time.
- **BlueALSA stalls when memory is short** (same day): with 9 MB available (an 11 MB test program on the RAM disk, the stock player running) it took about 2 s of sound in 7 s and then none; it was waiting on reads of its own code from the squashfs, 1,469 of them, with ten times more kernel time than its own. With 20 MB available it kept up. The card is mounted without `noexec` and with every file executable (`fmask=0022`), so a test program can be run from it instead of from RAM.
- **Beside DACOS's interface** (2026-12-19, two minutes of songs to the AirPods, stock player frozen, DACOS run from the card): 16.5 MB stayed available, `bluealsa` used about 9% of one core encoding AAC, and a new line opened in 0.4 to 0.6 s each time. After `Pause` on the command socket BlueALSA stops reading the pipe: a writer that goes on writing fills it (about a third of a second of sound) and then waits. In a second run each skip told it `Pause`, `Drop`, `Resume` on the same line: all three were answered `OK`, sound went on being taken and encoded, and the owner heard nothing more until the headphones were connected again. A five-tone check then showed it is not those words: with BlueALSA told nothing, a tone sent after one second of nothing sent was not heard either, though BlueALSA took it at the pace of playing, while a tone that followed another without a gap was heard. So a gap in the sound sent loses the sound in the AirPods until they are connected again. Why is not known. It is not their volume: BlueALSA held it where DACOS had set it (36 of 127) through a second check, and setting it again after the gap brought nothing back. With silence sent in place of the gap the sound was kept: the owner heard a tone after a pause of a second and a half of silence, and one after the line had been closed and opened again on the same connection (0.2 s to open).
- **BlueZ and a device's volume** (2026-12-20, read out of the player's `bluetoothd` and recorded with its `btmon`). `MediaTransport1.Volume` is there for every stream. Setting it stores the number and answers with success, then tries to send; without a remote control's channel, or with a target older than AVRCP 1.4, nothing is sent and nothing said. Setting the same number again does nothing. Changes made on the device are passed on only while a media player is registered with BlueZ. Commands go out one at a time, each waited for 10 s and tried twice, and a target that says it is a player (category 1) is first asked for its settings, play status and song: the owner's JBL Charge 5 (AVRCP 1.6, features 0x0003) does not answer the last two, which holds everything back for 40 s. The AirPods (1.5, features 0x0002) are not asked. The service records with these numbers are kept in `/usr/data/bluetooth/<adapter>/cache/<address>`. `btmon`, `hcidump`, `dbus-monitor` and `strace` are on the stock system.
- **Memory:** with DACOS running from the RAM disk beside the frozen stock player, `bt-adapter -i` could not create a thread and then spun at about 92% of the processor until it was stopped. The stock helper programs are GLib programs and cannot be relied on in what is left of 64 MB.

## 6. Recovery options, weakest last

| Layer | How | Status |
|---|---|---|
| Run from the microSD | A hook in the stock root filesystem starts DACOS from the card and falls back to the stock player if it exits within 15 s | Proven by a community multiboot project on this device |
| Built-in recovery | **Power + Volume Up from off** makes the recovery OS reflash `v1.upt` from the card | One owner cured a real boot loop this way; another project lists the combination as "not stated". **Rehearse it before relying on it.** |
| USB boot ROM | Ingenic Cloner 2.5.80.2 with a community-hosted V1 image reflashes everything | **Unverified on the V1.** The button combination is not documented (the HiBy R1 uses Next held while plugging in), and Cloner has Windows and Ubuntu builds only, no macOS build. Do not count on it. |

A sibling TempoTec V3 was reported hard-bricked in October 2025 with no working USB-boot combination. Treat a damaged bootloader as permanent.

---

## 7. Unknowns to resolve on the unit

- [ ] SoC marking (X1600 vs X1600E): not looked at. Firmware version: **1.1** on the owner's unit. Read over ADB 2026-12-18: machine `ingenic,x1600_halley6_module_base`, XBurst with FPU, ISA `mips1 mips2 mips32r2`, no extra instruction sets listed, BogoMIPS 1099, 64 MB (56.9 MB usable), kernel `4.4.94+ #245 PREEMPT` built 2025-08-13.
- [ ] UART pads (`ttyS2` at 3,000,000 baud gives a root shell; nobody has located the pads)
- [ ] USB boot-ROM key combination
- [ ] Audio master-clock arrangement (SoC PLL or dedicated oscillators), and whether an "HBC3000" FPGA sits in the audio path. **An HBC3000 block is there** (read from the unit 2026-12-19): the module `sa_sound_hbc3000` is loaded with JTAG pins PA28 to PA31 and a power pin PA14, has a crystal power-down setting, and logs `hbc3000_set_samplerate samplerate:44100` when a stream is prepared. So the sample clock is set through it. What it is physically, and the oscillators behind it, are not known.
- [ ] Whether the rate can change with the device kept open, and what each way sounds like and costs. Read from the stock 1.2 modules (2026-12-21): the rate is set through the clock chip at `hw_params` (it is stopped and started again), the board's driver has a `hw_free`, and the audio port module sends silence at each set-up and refuses one while its last stop is unfinished. Plan and reasons in [software-architecture.md §8](software-architecture.md#8-audio-engine-dacos-audiod).
- [ ] Which sample rates and formats `hw_params` really accepts. Read from the unit 2026-12-19: playback device 0 offers **S16_LE and S24_LE** (16 to 32 bits a sample), one or two channels, rates from 8,000 to 768,000 Hz, periods of 512 to 262,144 frames, memory-mapped or plain writes. Only 16-bit 44.1 kHz stereo has been played. Which of the higher rates really work is not known.
- [x] What codec set-up `hiby_player` does itself, i.e. whether audio works with the stock player stopped. **It does, with the stock player frozen (2026-12-19):** the kernel drivers do the set-up. A tone played with the stock `aplay` on `hw:0,0`, after setting the mixer controls by hand, was heard by the owner through the 4.4 mm jack. The stock player itself plays through the same device (`/dev/snd/pcmC0D0p`). Not tried with the stock player absent altogether.
- [ ] Whether the panel's tearing-effect (TE) signal is wired and whether the driver offers a vsync wait or page flip. **Page flip: yes** (2026-12-18). The framebuffer `jzfb` is 240×320, 16-bit RGB 5-6-5, 480 bytes a row, with a 240×640 virtual screen: two pages, flipped with `FBIOPAN_DISPLAY`. A flip blocks for 16.8 ms every time (one 60 Hz frame). The owner watched 30 s of slides and scrolling drawn this way and saw no tearing. **The 16.8 ms is the length of the transfer** (2026-12-19): a flip takes it however long after the last one it is asked for, so there is no beat to wait for. The processor is free meanwhile; send from a thread of its own and draw the next frame.
- [ ] Jack detection. On the unit (2026-12-19) `/sys/class/switch` has only `headset`, reading 1, and `sa_sound_switch` is loaded with every detect pin at -1, as other owners found: nothing tells software whether a plug is in.
- [x] Whether the clock survives power-off (battery-backed RTC in the PMIC). One observation 2026-12-18: shortly after a restart the clock read 1 March 2020. Never set, or not kept; not yet told apart. 2026-12-19: it read 2 March 2020, 09:34 to 09:50, during the first logged plays, so it runs on between restarts; DACOS marks plays made under it as undated. Read the same evening: `/dev/rtc0` keeps UTC and the system takes its time from it at the start. DACOS can set both now; whether it goes on while the player is off is seen once it has been set. **It does** (2026-12-23): turned off and on by hand, the device files the system made in its first seconds were dated rightly, before DACOS or Wi-Fi ran. Not tried: a long time off, and a battery that ran empty.
- [ ] Whether the USB-C port supplies 5 V in host mode
- [ ] Suspend-to-RAM reliability under a custom userspace
- [ ] Whether there is a vibration motor (none reported)
- [x] The float ABI and NaN encoding of the stock binaries. Read from the maker's 1.1 image (2026-12-18): `hiby_player` and `libc` are MIPS32r2, O32, hard-float (FP32), legacy NaN, loader `/lib/ld.so.1`. The DACOS build is the same.
- [x] That `/lib/ld.so.1`, `libm.so.6`, `libpthread.so.0` and `libdl.so.2` exist in the stock rootfs at glibc 2.22: they do, in the maker's 1.1 image (2026-12-18). `libfontconfig` and `libfreetype` do not, so DACOS must carry its own fonts (it does: Inter and Noto Sans Hebrew, 2026-12-19). `libasound` is there.
- [x] Whether `dacos selftest` runs at all. **It does (2026-12-18):** run from `/tmp` over ADB, exit 0, the same three checksums as the Mac and an identical frame; 348 ms for the daily job on the invented library, 7.4 MB peak ([software-architecture.md §4](software-architecture.md#4-toolchain)).

**Seen on the owner's unit so far (2026-12-18, from the Mac, nothing run on the player):**

- In the stock system's storage mode the player is a plain USB mass-storage device: vendor `0x22e1`, product `0x0101`, named "V1 U-DISK", one interface (class 8), high speed (480 Mb/s). Only the memory card is exposed; there is no ADB interface in this mode.
- With a USB-C to USB-C cable and the wrong mode, the Mac and the player only charge each other and no USB device appears.
- Firmware **1.1** (the owner read it from the About page). Tapping the About title does not bring up a test mode on it, so there is no ADB without a flash; see [first-flash-plan.md](first-flash-plan.md).
- From the maker's 1.1 image, not yet from the unit: kernel `Linux-4.4.94+`; 29 driver modules including `lcd_st7789_8080_8bit`, `cst8xx_touch`, `codec_cs43198_dual`, `x1600_tempotec_v1_sound_card`, `sa_sound_hbc3000`, `axp2101`, `cw2015`, `cywdhd` and `tcs1421_add`; the USB-mode menu that would switch ADB on is hidden by `"usb_mode":0` in `usr/resource/set_functions.json`. Full list in [first-flash-plan.md §7](first-flash-plan.md#7-results-of-stage-1-2026-12-18).
- Over ADB (2026-12-18): the partition table matches §4 (`uboot` 512 KiB, `kernel` 5 MiB, `rootfs` 45 MiB, `kernel2` 5 MiB, `rootfs2` 24 MiB, `ota` 512 KiB, `userdata` 45 MiB; 128 KiB erase blocks). The recovery system's partition is named `rootfs2` on this unit. Boot loader U-Boot SPL 2013.07. With the stock player running, about 19 MB of memory is available and the RAM disk at `/tmp` holds up to 27.8 MB. A full backup of all seven partitions is on the Mac.
- The screen, over ADB (2026-12-18): bytes written to `/dev/fb0` appear on the panel, right way up and in the right colours (the owner saw a DACOS frame). While the stock system has the screen asleep, a page flip is refused with "device or resource busy"; writing `0` to `/sys/class/graphics/fb0/blank` wakes the panel and `4` puts it back. The backlight is `/sys/class/backlight/backlight_pwm0/brightness`, 0 to 101 (the stock system had it at 35, and at 0 when asleep). A black picture leaves the light on, so DACOS's Power key writes both files (light out, then panel asleep; panel awake, a new picture, then the light). The panel loses its picture while asleep and wakes with random dots in its memory, so the light has to wait for a picture. A program that dies with the panel asleep leaves it so: whatever started it has to write `0` to `blank` before anything else can draw. The stock player holds `/dev/fb0`, `/dev/sa_hgl_dma` and four input devices (`/dev/input/event0` to `event3`) open. Pausing it with a stop signal and continuing it afterwards works and avoids restarting it.
- The stock ADB service can get stuck using the whole processor (seen 2026-12-19): one thread of `adbd` ran flat out while no shell was open, load average 2.1, and DACOS's self-test ran at half speed beside it. It is the thread that served a long `adb shell` (the five-minute runs), and it starts to spin when that shell ends; why is not known. Mildest cure: `renice 19 -p <that thread's id>` (list the ids and their processor time under `/proc/<adbd>/task/`), after which DACOS runs at full speed beside it. While a long shell is open a second `adb shell` may answer "error: closed". `adbd` is started by `/sbin/adbserver.sh`, which starts it again if it ends. Ending it clears it: `kill` on its pid, the script starts a new one, and the link is back in about 3 seconds with `/tmp` untouched (done 2026-12-19 with the owner's leave). Check `/proc/loadavg` before trusting any timing taken on the player. **Ending `adbd` has a cost:** the USB link drops and returns, the stock player treats that as a cable being plugged in, shows its USB screen and unmounts the card (`/usr/data/mnt/sd_0` is then empty). The card can be mounted read-only elsewhere meanwhile (`mount -t exfat -o ro /dev/mmcblk0p1 /tmp/card`), with the stock player frozen, and must be unmounted before the stock player is resumed.
- **A file can be read wrong without an error** (2026-12-22). In a program that had run from the card for a day, the page at 0xd5b000 had its second half replaced by the first half of the next page: 2 KiB (four sectors) were left out in one reading. The kernel (4.4.94) logged nothing. Memory written and read back six times (4 MiB) was right, and the file on the card was right as soon as nothing used it. While a program runs, its pages stay as they were read, and `echo 3 > /proc/sys/vm/drop_caches` does not take them out: a checksum of a running program's file is one of what is in memory. So check a new file after that command and before starting it, and suspect this when a thread spins or DACOS ends with a segmentation fault: compare the file's checksum while it runs with the one it was installed with. **The same can turn the card read-only** (2026-12-23, while songs were read for the model test, with no writing by it): the kernel logged `exFAT-fs: ERR: invalid access to FAT free cluster (entry 0x00004380)` and, as the mount asks (`errors=remount-ro`), stopped all writing. Read straight from the card that entry was right (0x4381, the first of its sector), two readings of the start of the table were the same, the volume was not marked dirty, the song read whole twice with one checksum, and the ends of all 813 files could be read. From then on nothing DACOS does is kept, plays included, until the card is mounted again. `mount -o remount,rw` on the card's folder, after dropping the caches, was enough, with DACOS running all the while. DACOS does the same by itself since 2026-12-23 (`crates/dacos/src/card.rs`; not tried on the player yet).
- The buttons (2026-12-18, read by `dacos fbdemo --live` while the owner pressed them): `md-gpio-keys` (`/dev/input/event0`) carries Power (key 116) and the lower skip key (165); `jz adc keyboard` (`event2`) carries the upper skip key (163), Play (164), Volume Down (114) and Volume Up (115). **The skip keys are named backwards:** the one the stock system treats as Previous reports `KEY_NEXTSONG` (163) and Next reports `KEY_PREVIOUSSONG` (165); confirmed on this unit. Only key-down and key-up are reported, no repeats. The touch panel is `hyn_ts` on `event1` and the headset remote `earpods_adc` on `event3`; neither has been read by DACOS. A program can take an input device for itself (`EVIOCGRAB`), which keeps the paused stock player from acting on the same presses.
- The touch panel (2026-12-19, read by `dacos run` while the owner used it): `hyn_ts` on `/dev/input/event1`, driver module `cst8xx_touch`, one finger. It sends a tracking number, `ABS_MT_POSITION_X` and `_Y`, `BTN_TOUCH`, then a sync mark. **Positions are screen pixels, 0 to 239 across and 0 to 319 down, with nothing flipped or swapped, although the input device states a range of 720×1280.** A moving finger is reported every 21 ms (2026-12-19), slower than the screen's 16.8 ms a picture. The true range is in the driver's parameters (`cst_x_coords_max` 240, `cst_y_coords_max` 320). A position is only sent when it changes.
- Battery (2026-12-19): `/sys/class/power_supply` lists two batteries. `battery` is the fuel gauge and reads the real charge; `axp_battery` always reads 0. The kernel has the channel on which it tells of changed devices (`NETLINK_KOBJECT_UEVENT`), and the stock player listens on it (seen in `/proc/net/netlink`, 2026-12-20); the cable is told of there, too (2026-12-21).
- The fuel gauge gives no current. Its own registers are finer than what the kernel shows (2026-12-21, `i2cget -y -f 0 0x62 <register>`, reading only): the charge in 1/256 of a percent (4 and 5) and the voltage in steps of 0.305 mV (2 and 3, 14 bits). After a full charge the charge stays at 100% for about 26 minutes on battery at rest.
- **Charging can be stopped** (2026-12-24, read out of the maker's 1.1 driver `axp2101.ko`; **not yet tried on the unit**). `/sys/class/power_supply/axp_battery/charger` takes 0 or 1. 0 sets the constant charging current (register 0x62 of the AXP2101) to 0 mA, 1 sets it back to the current in use before; reading it gives 1 while it charges, and it read 1 in all 838 readings recorded in December. A thread of the driver sets the current again a few seconds after a cable goes in, **without the file showing it**, so 0 has to be written again and again. The fuel gauge's `status` goes by the cable and the current limit of `usb`, so it is expected to say "Charging" all the same. The driver sets the usual current whenever it is loaded, so a restart undoes it. The cell is charged to 4.4 V (`axp2101.sh`). With a 500 mA limit and DACOS playing, 94 to 97% took 5 to 6 minutes a percent.
- Sound, read from the unit without playing anything (2026-12-19): one ALSA card, `hiby-sound-card`, with playback device 0 `x1600-i2s-pcm cs43198-hifi-0` (the DACs) and device 1 on a dummy codec. The stock system has `aplay` and `amixer` (1.2.1) and no `/proc/asound`. Eight mixer controls: `Left Playback Volume` and `Right Playback Volume` (0 to 255), `Mute Output`, `Soft Mute`, `Digital Filter` (0 to 4), `NOS_EN`, `DOP_EN`, `Output Port Switch` (0 to 7; it read 5 with nothing playing). **From another owner's player and Rockbox, not yet tried here:** the volume controls are DAC attenuation in half-decibel steps where **0 is the loudest and 255 the quiet end**, they always read back as 0, and port 2 is the 3.5 mm jack and 3 the 4.4 mm one. The idle stock player holds `/dev/sa_hgl_dma` open and no PCM device.
- Sound, played and heard (2026-12-19). Settings that work: `DOP_EN` off, `Output Port Switch` **2**, the two volume controls, `Mute Output` off, then play 16-bit 44.1 kHz stereo on `hw:0,0`.
  - **Volume: lower is louder.** The owner heard the same tone get louder at 120, 100, 80 and 60. By other owners' notes the steps are half a decibel and 0 is full volume; the step size has not been measured here. The controls always read back as 0, so software must remember what it set.
  - **Ports, from the driver's own log:** 0 none, 1 and 2 "headset", 3 "balanced", 4 "I2S to S/PDIF", 5 to 7 none. The stock player selects **2** while the owner listens through the 4.4 mm jack, and sets "none" when paused. **There is nothing to switch between the two jacks (2026-12-23).** Read from the driver itself (`/module_driver/x1600_tempotec_v1_sound_card.ko`, stock 1.2, function `codec_board_ot_put`): for ports 1, 2 and 3 it makes the same calls in the same order with the same values (DAC power, FPGA on, its outputs 28 and 20 off and then on); only the line in the log differs. Ports 0 and 4 do differ. The DAC driver's own pin for choosing an output (`cs43198_po_sel_gpio`) is set to none. So both jacks should be live together whenever something plays, each with its own wiring to the DACs. Sonix, which switches jacks on other players, always ends up on port 2 on the V1, since no 4.4 mm plug is reported. Heard so far: only the 4.4 mm jack; the 3.5 mm one has not been tried with DACOS.
  - **The DAC's filter** (2026-12-23, read from the driver itself, `codec_cs43198_dual.ko`, stock 1.2, function `cs43198_digital_filter_put`): `Digital Filter` 0 is fast roll-off with low latency, 1 fast and phase compensated, 2 slow with low latency, 3 slow and phase compensated; anything above 3 is taken as 0. The driver writes `number << 6 | 2` to register 0x090000 of both DACs and keeps it in the table it sends them at the start of every stream, so a choice lasts until another is made or the driver is loaded again. It starts with 0. The control reads back as nothing. `NOS_EN` on writes 0x22 to the same register instead, so none of the four is used; the driver then only remembers the filter and goes back to it when NOS is off. Each time it is set, on or off, `cs43198_nos_en_put` first waits 150 times 1 ms without letting go of the processor. Sonix's remark that this control does nothing is about the HiBy R1's driver. Not heard on the player yet, nor whether a change while music plays can be heard as a click.
  - **The HBC3000 is a small FPGA** (JTAG id `0x0900281b`) that the driver loads over JTAG each time an output is enabled, in about a quarter of a second. It logs "user code error: ffffffff, should be: 763c" every time, at the stock system's own start-up too, and sound works regardless.
  - The stock player keeps the sound device for about 30 s after its playback is paused, then frees it and sets the port to none. Until then no other program can open it.
  - DACOS's own code has played through this path (`dacos play`, a FLAC from the card, 2026-12-19). Not checked by ear: that left and right are the right way round, and whether starting or stopping makes a click.
- The card is 256 GB, exFAT. The stock system keeps a play-count database on it at `.temp/most_played.db` (SQLite; one table, `most_played`: path, name, a count and two numbers that look like positions in the track, no dates).

---

## 8. Reference devices and projects

| What | Why it matters |
|---|---|
| **HiBy R1** (X1600E) | Closest sibling: same kernel family, Type-C switch, PMIC, fuel gauge, input drivers and radio class. Has a one-person mainline Linux 7.3 port and an official native Rockbox port (October 2026). |
| Sonix (`mr-f0xx/sonix-player-tempotec-v1`) | An LVGL 9.6 replacement player running on the V1's vendor kernel in 15–18 MB. Proves the "stock kernel + new player" pattern on this exact panel. |
| `Thundercok/tempotec-v1-multitool` | Hardware, firmware and recovery notes read from a real unit; a native C player with gapless FLAC through ALSA. |
| `SunKun1145/tempotec-v1-multiboot` | The run-from-microSD hook with fallback to stock. |
| `hiby-modding/hiby_os_crack` | Firmware tools, ADB and unbricking guides, the Cloner image, Ingenic Halley6 dev-board documents (the nearest thing to a datasheet). |
| Rockbox X1600 / R1 port | The best driver source to read. Not a base for DACOS (single address space, no Bluetooth or Wi-Fi). |

---

## 9. What the v0.1 hardware plan had that this device does not

| v0.1 plan | On the V1 |
|---|---|
| i.MX 8ULP, 1–2 GB RAM, GPU, audio DSPs | X1600E, 64 MB, no GPU, no DSP |
| Always-on M33 co-processor for buttons | None; buttons are read by Linux |
| Colour e-ink (Kaleido 3) with zero-power sleep screen | Backlit IPS LCD; screen off when idle |
| ES9039Q2M + 4× OPA1622, selectable low-jitter oscillators | 2× CS43131 with integrated drivers; clocking undocumented |
| QCC5181 module (aptX Lossless/Adaptive, LC3), Wi-Fi 6 | One BCM43438: SBC/LDAC/aptX via open encoders, 2.4 GHz Wi-Fi 4 |
| Volume wheel, hold slider, assignable Action button | Six keys; lock and extra actions are done in software |
| eMMC with A/B slots, verified boot | 125 MiB SPI NAND, stock recovery as the rescue slot, unsigned updates |
| ~4000 mAh, ≥ 24 h target | 1400 mAh; stock measures 10–12.5 h |

---

## Sources

- Device notes read from real units: [multitool hardware](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/hardware.md) · [multitool firmware](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/firmware.md) · [multitool recovery](https://github.com/Thundercok/tempotec-v1-multitool/blob/HEAD/docs/recovery.md) · [Compás V1 hardware notes](https://github.com/Starnished66/compas-firmware/blob/HEAD/docs/tempotec-v1-hardware.md)
- Replacement players and boot hooks: [Sonix](https://github.com/mr-f0xx/sonix-player-tempotec-v1) · [multiboot](https://github.com/SunKun1145/tempotec-v1-multiboot) · [tempotec-v1-mod (recovery used on a real boot loop)](https://github.com/mykbas/tempotec-v1-mod)
- Sibling device: [hiby-r1-linux device notes](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/r1-device.md) · [kernel notes](https://github.com/mgcrea/hiby-r1-linux/blob/main/docs/kernel.md)
- Unbricking: [hiby_os_crack unbricking guide](https://github.com/hiby-modding/hiby_os_crack/blob/main/guides/UNBRICKING.md)
- Specs and measurements: [HiFi Oasis database](https://www.hifioasis.com/dap/tempotec-variations-v1/) · [HiFi Oasis review](https://www.hifioasis.com/reviews/tempotec-variations-v1-review/) · [Mouser X1600/E page](https://www.mouser.ee/new/lumissil/lumissil-x1600-aiot-processors) · [TempoTec firmware page](https://www.tempotec.net/pages/firmware-download)
- Full research report with all citations: [reports/DACOS on TempoTec V1.md](../reports/DACOS%20on%20TempoTec%20V1.md)
