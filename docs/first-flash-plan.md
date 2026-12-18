# First flash: getting ADB on the owner's Variations V1

| | |
|---|---|
| **Status** | **Done through Stage 5 (2026-12-18).** The patched 1.1 is on the player, ADB gives a root shell, and all seven partitions are backed up on the Mac and checked (§9). **Stage 6 done too:** `dacos selftest` ran on the player from the RAM disk and matched the Mac (same three checksums, identical frame; 7.4 MB peak). |
| **Written** | 2026-12-18 |
| **Unit** | TempoTec Variations V1 (2025), stock firmware **1.1** (read from its About page by the owner) |
| **Goal** | A root shell over USB (ADB), so that all seven flash partitions can be backed up and DACOS code can be run from the player's RAM |
| **Why a flash at all** | Tapping the "About" title brought up no test-mode popup on this unit. The one V1 owner who documented the process found ADB off in stock firmware and the USB-mode menu hidden, and got ADB by flashing stock firmware with one start-up script renamed. |

This plan breaks one project rule on purpose and says so: the rule is a full backup before anything is written to the player, and here the backup needs ADB, which needs a write. The plan makes that one write as small and as rehearsed as it can be. Every step that touches the player is the owner's to approve, one at a time.

Sources are other owners' notes, not the maker: [tempotec-v1-multitool](https://github.com/Thundercok/tempotec-v1-multitool) (a lab log from one V1 on firmware 1.3), [hiby_os_crack](https://github.com/hiby-modding/hiby_os_crack) (guides for the HiBy R1 family, which say most of it applies to the V1), [tempotec-v1-mod](https://github.com/mykbas/tempotec-v1-mod), and [TempoTec's firmware page](https://www.tempotec.net/pages/firmware-download). Where they disagree or are silent, it is marked **unverified**.

---

## 1. Decisions

1. **Do not update the player first.** Not by OTA, not by SD. Updating is probably one-way: a 1.3 unit refused the 1.2 file. Firmware 1.3 is not published by the maker, so a unit that reaches 1.3 by OTA has no official file to go back to or to patch.
2. **Patch the version the unit already runs: 1.1.** TempoTec publishes 1.1 and 1.2. Patching 1.1 means the flashed system differs from the running one by a single file name. The kernel is the same bytes.
3. **The patch is one rename** in the root filesystem: `etc/init.d/T90adb` becomes `S90adb`, so the stock ADB start-up script runs at boot. Nothing else changes. The kernel image is copied through untouched.
4. **Rehearse the way back before the patch,** using the maker's own unmodified 1.1 file.
5. **Write our own pack and unpack tool** from the documented format rather than run the other owner's scripts: their repository shows no licence, and DACOS needs a `.upt` packer of its own anyway (PRD FR-SAFE). The format is small: an ISO 9660 image holding the kernel and the root filesystem in 512 KiB chunks chained by MD5.
6. **Vendor firmware and flash dumps never go into git.** They live under `data/`, which is ignored.

---

## 2. What the update writes, and what it cannot

From the other owner's flash dump (their unit, firmware 1.3; assumed the same on 1.1, **unverified**):

| Partition | Holds | Written by an SD update? |
|---|---|---|
| mtd0 `uboot` | Boot loader | No. It is not in any `.upt`. |
| mtd1 `kernel` | Main kernel | Yes (same bytes as now) |
| mtd2 `rootfs` | Main system | Yes (one file name differs) |
| mtd3 `kernel2` | Recovery kernel | No |
| mtd4 `rootfs` (recovery) | Recovery system, which applies updates | No |
| mtd5 `ota` | Which system boots next | Yes, last |
| mtd6 `userdata` | Settings | No |

The update is applied by the recovery system, not by the running one, and the boot pointer is written last. So an update that is interrupted or refused leaves the recovery system intact. There is **no automatic fallback**: a main system that does not boot stays that way until recovery is entered by hand.

The update is checked by MD5 only. There is no signature.

---

## 3. Steps

Each numbered stage ends at a stop point. Stages 1 and 2 touch nothing on the player.

### Stage 1: get the files and build the patch (Mac only)

1. Download from TempoTec's page (Google Drive links there): firmware **1.1** and firmware **1.2**, each holding `v1.upt` and `v1_md5.txt`. About 40 MB each (estimated from the image sizes). Also the maker's update-instruction PDF. Needs the owner's yes, as every download does.
2. Check each `v1.upt` against its `v1_md5.txt`. For 1.2 also against the MD5 the other owner recorded (`d3301d3930309b5433331a2aed741652`).
3. Install two tools with Homebrew: `squashfs` (4.6 or later) and `xorriso`. Needs the owner's yes.
4. Write `os/upt/` in this repository: unpack (verify every chunk's MD5, the image sizes and MD5s) and pack (chunks, MD5 chain, `ota_update.in`, ISO image, `v1_md5.txt`).
5. **Prove the tool on the stock file:** unpack 1.1 and pack it again with no change. The kernel and root-filesystem images must come out byte for byte the same as the maker's.
6. Build the patched 1.1. The root filesystem is rebuilt with the same settings as the original (LZO compression, 128 KiB blocks, as read from its header), without extracting it to the Mac's disk, so ownership and device nodes are carried over exactly.
7. **Prove the patch:** list both root filesystems and compare. Exactly one line may differ: `T90adb` → `S90adb`. The kernel must be identical.

**Read from the stock image while it is open** (this needs no ADB and answers several open questions in [hardware.md §7](hardware.md#7-unknowns-to-resolve-on-the-unit)):
- that `etc/init.d/T90adb` exists in 1.1 and what it starts;
- `usr/resource/set_functions.json`: whether `about` and `usb_mode` are off, which would explain why the taps did nothing;
- the C library version, and whether `/lib/ld.so.1`, `libm`, `libpthread`, `libdl` and `libfontconfig` are there;
- the float ABI and NaN encoding of `hiby_player` and `libc`, to compare with the DACOS build;
- the kernel version string and the module list.

**Stop point 1.** Go on only if step 5 is byte-identical and step 7 shows exactly one difference. If `T90adb` is not in 1.1, stop and rethink (patching 1.2 is the next candidate).

### Stage 2: prepare the card and the player

1. Copy the music off the card, or use a second card. The other owner had one card go bad during this kind of work.
2. Charge the player to at least 80%.
3. Keep three folders ready on the Mac, clearly named: stock 1.1, stock 1.2, patched 1.1. Each holds its `v1.upt` and `v1_md5.txt`.
4. The maker's instructions (read 2026-12-18, written for 1.2): copy `v1.upt` and `v1_md5.txt` to the card's top folder; on the player **Settings → System → Firmware update → Via SD-card → OK**; the player restarts, shows the logo and "Updater Upgrading…", then "Updater Succeed", and starts again by itself two seconds later.

### Stage 3: rehearse the way back with the maker's own file

This is a flash, but of the same version the player already runs, from the maker, unmodified. It changes nothing and proves two things: that this unit's updater accepts a 1.1 file from the card, and that the emergency entry works.

1. Put **stock 1.1** (`v1.upt` and `v1_md5.txt`, nothing else ending in `.upt`) in the card's top folder.
2. Power the player off fully.
3. Hold **Power + Volume Up** until a logo or an update screen shows. Reported to start the built-in updater on the V1 by one owner after a real boot loop; another owner could not confirm any key combination. **Unverified on this unit: this step is the test.**
4. Let it finish and boot. Do not unplug or press anything. The other owner measured under a minute.
5. Check that it boots to the normal player, still says 1.1, and still has its settings.

If the key combination does nothing and the player just boots normally: nothing was written. Do the same reflash from the menu instead (Settings → System → Firmware update → Via SD-card → OK), which still proves the file is accepted, and note that the emergency entry is **not proven**. That changes the risk of Stage 4 and is a reason to stop and talk.

**Stop point 2.** Go on only if the stock reflash worked. Best case: it worked through Power + Volume Up, and there is now a proven way back from a system that does not boot.

### Stage 4: flash the patched 1.1

1. Replace the files on the card with **patched 1.1**.
2. Settings → System → Firmware update → Via SD-card → OK (or Power + Volume Up, whichever Stage 3 proved).
3. Wait for it to boot.
4. Check on the player: normal player, plays a song, version 1.1.
5. Check on the Mac: `adb devices` lists a device (reported USB id `18d1:d002`, serial `ingenic_2233`), and `adb shell id` says `uid=0(root)`.

With ADB on, the card no longer shows up on the Mac as a drive. Music then goes on by taking the card out, or over ADB. The other owner warns against using storage mode on this build.

**Stop point 3.** If it boots but there is no ADB, nothing is lost: it is a working stock player. Find out why before trying anything else.

### Stage 5: back up everything, at once

The first thing done with ADB, before any look around.

1. Read `/proc/mtd` and compare with the table in §2.
2. Dump all seven partitions with `nanddump`, in pieces to the player's RAM disk, pulled to the Mac, each piece compared by MD5 on both sides. Nothing is written to flash.
3. Record SHA-256 of each. Check that `kernel` and `kernel2` match each other (they did on the other unit), and that `kernel` matches the kernel image in the 1.1 file.
4. Keep the dump in `data/backup/` and a second copy off this Mac.

This is the backup the project's rule asks for. It is of the patched system, which differs from the factory one by the one file name; the maker's 1.1 file covers the factory `kernel` and `rootfs`, and the dump covers what no file does: `uboot`, the recovery system and `userdata`.

### Stage 6: look, then run

1. Read-only: processor (`/proc/cpuinfo`), memory, loaded modules, mounts, the device tree, whether the clock holds.
2. Copy `dacos` to the RAM disk and run `dacos selftest`. Compare the three checksums with the Mac's (`ed3f610ab2931db4`, `3cb1206d2ba0e299`, `e3e33d59e082b590`). About 27 MB is free on the stock system, so the stock player may be killed; a reboot restores it.

---

## 4. If something goes wrong

| What happens | What it means | What to do |
|---|---|---|
| "Update failed" and the player comes back | The package was refused before anything was written | Nothing is lost. Check the file names and the MD5 file. |
| The progress bar stops at about a fifth | An MD5 does not match | Hold Power to shut down, put a good file on the card, Power + Volume Up. |
| Boots, plays, but no ADB | The rename did not have the effect expected on 1.1 | It is a working stock player. Investigate on the Mac. |
| Does not boot, or loops | The main system is broken; recovery is untouched | Power + Volume Up with **stock 1.1** on the card. This is what Stage 3 rehearsed. |
| Recovery cannot be entered | The last resort is the processor's USB boot mode | Hold Next while plugging in (the R1's method; **unverified on the V1**). Needs Ingenic's Cloner program, which exists for Windows and Ubuntu only, **not for the Mac**, and the V1 image from hiby_os_crack. It rewrites everything including the boot loader and resets the player to factory state. |

---

## 5. Risks that remain

- ~~The emergency entry may not exist as described.~~ **Settled 2026-12-18:** Power + Volume Up from off starts the updater on this unit, and it took the maker's 1.1 from the card. What that does not show: that it still works when the main system is the broken thing (it should, since the updater lives in the recovery system, which an update never writes).
- **The last resort needs a Windows or Linux PC** and has not been tried on a V1 by anyone whose notes were read.
- **Everything about the partitions and the updater comes from a 1.3 unit.** This one is on 1.1.
- **No backup exists until Stage 5.** If Stage 4 goes wrong in a way recovery cannot fix, the factory `uboot` and recovery system of this unit were never saved; the community image would be the only source.
- **A bad card or a flat battery during the write.** Hence the second card and 80%.
- Warranty: flashing modified firmware may void it. That is the owner's to weigh.

A player that does not boot and cannot be recovered is unlikely with a one-file change and an untouched kernel, and it is not impossible.

---

## 6. Going back to stock

Flash the maker's unmodified 1.1 the same way. Reported to work by the guides; the other owner listed it and did not do it. ADB can also be kept off without reflashing by creating `/usr/data/disableadb`.

---

## 7. Results of Stage 1 (2026-12-18)

Everything is under `data/firmware/`, which git ignores.

**The files**

| File | Source | Size | MD5 | Check |
|---|---|---|---|---|
| Stock 1.1 `v1.upt` | TempoTec's page, `TempoTec_V1_1.1_20250813.rar` | 39,841,792 | `54eb228bcd45af09e17e68e6f8f94f78` | Matches its `v1_md5.txt` |
| Stock 1.2 `v1.upt` | TempoTec's Drive folder linked from the page | 39,907,328 | `d3301d3930309b5433331a2aed741652` | Matches its `v1_md5.txt` and the MD5 another owner recorded |
| **Patched 1.1** `v1.upt` | Built here: `data/firmware/patched-1.1-adb/` | 39,831,552 | `87e13adc3ae41a5b73db8a0013dde9a1` | See the proofs below |

The page's direct "V1.2" link serves a different product's firmware (`SonataBHDProV1.2_2025.rar`). It was discarded. **Do not use that link.** The folder link beside it holds the real 1.2.

**The tool:** `os/upt/upt.py` (`unpack`, `pack`, `rename`, `rebuild`, `ls`). It checks every chunk's MD5, the chain, the sizes and the image MD5s on the way in.

**The proofs**

1. **A rebuild changes nothing by itself.** The stock 1.1 root filesystem, taken apart and rebuilt with no change, comes out byte for byte the same as the maker's (MD5 `80d1e284…` both). The same holds for 1.2. So the rebuild step adds nothing of its own.
2. **A repack carries the same contents.** Stock 1.1 packed again holds 82 files, every one identical to the maker's in name and bytes. Only the ISO wrapper differs (made by `xorriso` here, by `genisoimage` at the maker; same volume name, system id and extensions).
3. **The patch is one name.** Of the root filesystem's 3,973 entries, exactly one differs between stock and patched: `etc/init.d/T90adb` is now `etc/init.d/S90adb`, with the same bytes, mode, owner and time. The kernel image is identical to stock (MD5 `9acf8fef…`).
4. **The patched file reads back clean:** unpacked with the same checks, it yields the patched root filesystem and the stock kernel.

**What the stock 1.1 image says**

- `etc/init.d/T90adb` exists, and the start-up runs every script named `S??*` in order. Renamed, it runs after Bluetooth set-up and before the player starts. It calls `adb/S440adb`, which sets up the USB gadget `18d1:d002` and starts `adbd`.
- The ADB scripts are the same files in 1.1 and 1.2. `adbd` itself differs between the two. The other owner's success was on 1.3, so **that `adbd` on 1.1 works is likely, not proven.**
- ADB will not start if a file `/usr/data/disableadb` exists.
- `set_functions.json` has `"about":1` and `"usb_mode":0`. So the About page is there (as the owner saw), and the USB-mode menu, which is what switches ADB on in this firmware, is hidden. Tapping About leads to a developer mode whose options are gain adjustment, volume lock and screenshots, not ADB.
- The player program checks for a file named `hiby_linux_factory_mode` in the card's top folder and has a set of factory test screens (display, touch, keys, card, radio, audio and others). **Not explored, and not recommended blind:** what those tests do to the unit is unknown, and nothing shows that they turn ADB on.

**Facts for DACOS, read from the image** (they close several items in [hardware.md §7](hardware.md#7-unknowns-to-resolve-on-the-unit)):

- C library: glibc 2.22, with `/lib/ld.so.1`, `libm`, `libpthread`, `libdl`, `librt`. No `libfontconfig` and no `libfreetype`.
- `hiby_player` and `libc` are 32-bit little-endian MIPS32r2, O32, hard-float (FP32), legacy NaN: **the same as the DACOS build.**
- Kernel `Linux-4.4.94+`, an uncompressed uImage loaded at `0x80f00000`.
- 29 driver modules, among them `lcd_st7789_8080_8bit`, `cst8xx_touch`, `codec_cs43198_dual`, `x1600_tempotec_v1_sound_card`, `sa_sound_hbc3000`, `axp2101`, `cw2015`, `cywdhd`, `tcs1421_add`, `keyboard_gpio_add`, `leds_sgm31324_add`.
- `libasound` (ALSA) is in the stock system.

**Still not known after Stage 1:** whether this unit's updater accepts an image whose ISO wrapper was made by `xorriso` (the other owner's did, on 1.3), and everything in §5.

---

## 8. What needs the owner's yes, in order

1. ~~Downloading the 1.1 and 1.2 firmware and the PDF from TempoTec's page.~~ Done.
2. ~~Installing `squashfs` and `xorriso` with Homebrew.~~ Done.
3. Stage 3: the stock reflash.
4. Stage 4: the patched flash.
5. Stage 5 onwards: commands on the player over ADB (read-only first).

---

## 9. What happened (2026-12-18)

| Stage | Result |
|---|---|
| 1. Build and prove the patch | Done on the Mac; see §7. |
| 2. Prepare | The card's 259 files copied to `data/card-backup/`. Battery and card were the owner's to check. |
| 3. Rehearsal | The maker's unmodified 1.1 from the card, entered with **Power + Volume Up** from off. The update screen ran and the player came back on 1.1. The emergency entry works on this unit. |
| 4. Patched flash | Started from the menu. The screen shows two bars: the kernel, then the system. **The first attempt stalled on the second bar and then reported a failure; the updater started again by itself and the second run finished.** The player booted normally. Cause of the failed attempt not known; a bad read from the card is the likely one. `adb devices` then showed `ingenic_2233` (USB `18d1:d002`), shell `uid=0(root)`. |
| 5. Backup | `os/backup/dump-partitions.sh` copied all seven partitions (125 MiB) in 55 s to `data/backup/2026-12-18-fw1.1-adb/`. Every 2 MiB piece matched by MD5 on both sides, and a second whole read of each partition on the player matched the copy. |

**Checks on the backup**

- `kernel` (mtd1) begins with the maker's 1.1 kernel image, byte for byte, and is blank after it.
- `rootfs` (mtd2) begins with the patched system image, byte for byte, and is blank after it. So what is on the flash is exactly what was built.
- `kernel2` (mtd3) is identical to `kernel`.
- The recovery system (mtd4, named `rootfs2` on this unit) is a valid squashfs built 2025-08-13, the same day as the 1.1 kernel.
- The boot loader is U-Boot SPL 2013.07, built 2025-08-13.
- The boot flag (mtd5) reads `ota:kernel`.
- `userdata` (mtd6) is a UBI image. It was read while mounted, so it may not be consistent.

**What the updater does, read from the stock scripts:** for each image it erases the target partition first and then copies the image over in 512 KiB pieces, checking each against its MD5 before it is written. A piece that fails ends the run. The boot flag only goes back to the main system after a successful run, so the player returns to the updater until one succeeds. This is why a failed attempt left nothing to repair by hand, and also why the main system is unbootable from the moment an update starts until one finishes.

**Left to do**

- A second copy of `data/backup/2026-12-18-fw1.1-adb/` somewhere other than this Mac (the owner).
- ~~Stage 6: look around, then run `dacos selftest` from the RAM disk.~~ Done 2026-12-18: exit 0, checksums `ed3f610ab2931db4`, `3cb1206d2ba0e299`, `e3e33d59e082b590` as on the Mac; the stock player kept running; the test files were removed from `/tmp`.
- Seen once and not looked into: with the cable in, the card was not mounted on the player. It may be the stock system handing the card to the computer, which cannot happen while ADB holds the port.

