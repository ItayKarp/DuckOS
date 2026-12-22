# Starting by itself from the memory card

**A plan, written 2026-12-20. Where it stands (2026-12-21): steps A and C are done, step B was run four times and lacks the wired output. The flash (step D) waits for the owner's yes. Nothing on the player's flash has been changed for this.** It is [roadmap stage 3](PRD.md#8-release-plan): DACOS starts when the player is turned on, from the card, and the stock system stays whole behind it.

## 1. What was found

Read from the stock 1.1 system (its root filesystem, unpacked on the Mac) and, without changing anything, from the owner's player.

- `init` runs `/etc/init.d/S??*` in order. The last, `S92_03_start_music_player`, starts `/usr/bin/hiby_player.sh` in the background: it runs `hiby_player`, and restarts the player if that ever ends.
- **No step of the start runs a program or a script from the card or from `/usr/data`, the writable part.** The system itself is read-only. So DACOS cannot start by itself without one change to `rootfs`.
- `sys_server`, another program, has the code that mounts the card at `/usr/data/mnt/sd_0`. Whether it does so without being asked by the stock player is **not known**.
- `bt_init` (`S80`) starts Bluetooth in the background and takes about 15 s by its own waits, so it is not ready when DACOS starts.
- Wi-Fi, the screen, the keys, the DAC's driver and ADB are set up by the kernel modules and scripts before `S92`, not by the stock player.

## 2. The ways to do it

| Way | Changes the flash | For and against | |
|---|---|---|---|
| Start it from the Mac after every start | No | What the test runs do. Not by itself. | For the rehearsal |
| **A few lines at the top of `hiby_player.sh`** | `rootfs`, one file | Everything that may need mending stays on the card. Take the card out and it is a stock player. | **Chosen** |
| DACOS inside `rootfs` | `rootfs`, for every new build | Starts without a card, but each fault needs another flash | No |
| DACOS's own system, no stock player | `rootfs`, all of it | Roadmap stage 5. No stock player to fall back on. | Later |

The change is written the way the first one was ([first-flash-plan.md](first-flash-plan.md)): a `v1.upt` on the card, put in by the player's own updater. `uboot`, the kernel, the recovery system and the settings are not touched.

## 3. The lines

They are [`os/card/hook.sh`](../os/card/hook.sh), and go into `/usr/bin/hiby_player.sh` after its first line. The rest of that file stays as it is. They wait up to 2 s for the card, mount it if nobody has, run `.dacos/start.sh` from it, and go on to the stock player unless that says it has taken care of everything.

Tried on the Mac with stand-ins for the card (test `without_a_card_or_with_a_bad_one_it_is_a_stock_player`): no card; a card without DACOS; DACOS that took care of it; DACOS that gives up; a spoilt `start.sh`; a card that nobody had mounted, both ways; a card that cannot be read. Only the two where DACOS took care of it do not go on to the stock player. At the most it waits 2 to 3 s. **Under the player's own shell too (BusyBox 1.31.1, 2026-12-21):** the lines as they are in the built image, with stand-ins for the card in the player's memory, did the same in all of these cases: 20 to 30 ms with a card that is mounted, 2.2 s with one that is not. The mounting itself was a stand-in there; it was tried by hand before (§6.2).

## 4. What `start.sh` on the card does

It is [`os/card/start.sh`](../os/card/start.sh), and can be changed at any time without a flash.

1. If `.dacos/stock-once` is there: remove it and give up, so the stock player starts this one time. "Start TempoTec" in the power menu makes that file and restarts.
2. Start DACOS.
3. If it ends by itself within 15 s, give up: the stock player starts.
4. If it ends later than that, start it once more; after a second time, give up.
5. If the whole player went down twice in a row within half a minute of starting DACOS, without being told to: the stock player, this one time.
6. If the listener chose Power Off or Restart, wait a minute for the system to go down; if it has not, give up.

What DACOS prints is in `.dacos/run.log`, and the time before in `.dacos/run-before.log`.

Taking the card out while DACOS runs ends it, since the program is read from the card; the stock player should then start. Not tried.

| What goes wrong | What the owner does |
|---|---|
| DACOS does not start, or ends at once | Nothing: the stock player starts |
| DACOS hangs | Hold Power until it is off, take the card out, turn it on: the stock player. The files on the card can then be mended on the Mac. |
| The stock player does not start either | Power + Volume Up with the maker's 1.1 on the card (done once on this player, 2026-12-18) |

## 5. What DACOS needed first

All built on 2026-12-20, and tested on the Mac only. Before, it had always run for some minutes beside a stock player that had set things up and was only frozen.

- [x] Run without an end: `dacos run --alone`. It then logs no keys and touches, both volume keys together do not end it, and the timings it keeps for its report are limited, or they would have filled the memory in some hours.
- [x] Wait for Bluetooth: until the system's `/tmp/bt_init_ok` is there, because the last thing the system does before that is to switch the radio **off** again. A tap on the switch meanwhile is done as soon as it can be.
- [x] Read the battery every 20 s, and at once when the cable goes in or out, and see whether the cable is in (the battery is then green)
- [x] The battery is red at 20% and less (the words "Battery Low" were taken out again on the owner's wish); at 2%, read three times in a row, the player is turned off
- [x] Paused and left alone for 30 minutes, the player turns itself off, unless the cable is in
- [x] "Start TempoTec" in the power menu
- [x] `start.sh`, and its tests (`crates/dacos/tests/start_script.rs`)
- [x] `os/upt/upt.py insert`: puts the lines into that one file. Done with the 1.1 that is on the player (2026-12-20, `data/firmware/patched-1.1-card/`): of 3,973 entries one differs, nothing of the old script is lost, the kernel is the maker's, and the package unpacks to the same images. Not flashed. No automated test, as for the rest of the tool.

Not there afterwards either, and found in the stock player: the card as a drive on the computer (ADB has taken its place already), the DAC for a computer, AirPlay, DLNA and the equaliser. The stock player has them, one restart away.

## 6. Steps

| | What | Writes to the flash | Goes on when |
|---|---|---|---|
| A | §5, on the Mac. **Done 2026-12-20.** | No | Every test passes |
| B | **Rehearsal.** Over ADB, soon after turning on, the stock player is ended, not frozen, and `start.sh` is run as the hook would run it. Restarting brings the stock player back. | No | Screen, keys, touch, sound, Bluetooth, Wi-Fi, charging and turning off all work without the stock player, for an hour of music. **Run four times 2026-12-20; the last 2 h 14 min in one go (§6.1 to §6.4)**. Left: the wired output heard by the owner, and charging seen once more after a day of being on |
| C | The patched 1.1 is built, and compared: one file differs. **Done 2026-12-20, checked again 2026-12-21 (§6.5)** | No | It does |
| D | **The flash.** Battery above 80%, the card's contents on the Mac, the maker's 1.1 ready | **Yes: `rootfs`, once** | The owner says yes to this step by name |
| E | Some days of daily use | No | The owner says so |

**The order was told to the owner differently before: first starting from the card, and a flash only some days later.** That cannot be: starting by itself needs step D. What can come before it is step B. The flash that replaces the stock system is another one, after step E.

### 6.1 The first rehearsal (2026-12-20)

DACOS ran for 38 minutes with the stock player ended, until the owner chose Power Off, which turned the player off. No crash, no restart by `start.sh`.

| | |
|---|---|
| Sound | Songs played to AirPods (AAC), one after another to their ends, also with the screen off. The log does not say whether the wired output was used. |
| Wi-Fi and Bluetooth | Switched on and off from the player; the clock set itself |
| Memory | 27 to 30 MB free all along, not going down |
| Screen | Off and on seven times; the remembered song and place were written at the end |
| **Charging** | **Not seen.** With the cable in, the battery said "Discharging" in every one of 76 readings, and went from 92 to 91%. Under the stock player, minutes later, it said "Charging" at 92%. Why is not known: the stock player writes the charging limits in `/sys/class/power_supply/usb/` when a cable goes in, and the power chip may also simply not begin again this close to full. |
| Found by the owner | The panel opened after every waking of the screen, and short swipes to the right pressed songs. Both were put right the same day (§6.2). |

### 6.2 The second (2026-12-20, 12 minutes)

The same program with the two faults above put right, and the power chip's readings written down every 30 s.

- **It charged all the time the cable was in**, from 94 to 97%, also after the cable had been out for a minute and a half. The charging limits were the same before and after the stock player was ended, so it is not the stock player that makes it charge. What was different in the first run is **not known**: the player had then been on for 21 hours, and whether it was charging before DACOS started was not looked at. DACOS now logs each change of it.
- **The song came back.** Turned off 298 s into a song of 426 s in the first run, it went on from there: the log has it played for another 127 s, to its end.
- The lines of §3 that mount the card were tried on the player by hand, with the card let go of by the stock player: it is mounted as the system does it, with names in Hebrew right.
- The panel stayed away after the screen had been off (the owner: "it worked it was good"), no crash, and Power Off turned it off.

### 6.3 The third (2026-12-20, 38 minutes)

Meant to be an hour, the same program but for a softer green. Ended by the owner with Power Off.

- **No crash.** Between 27.6 and 33 MB stayed available, and no less at the end than in the middle.
- **Music went to AirPods (AAC) with Wi-Fi on and joined** the whole time, seven songs in a row to their ends with the screen off. The log has no error and no second opening of the line; whether it ever stuttered, only the owner can say.
- 4.8% of 1,425 frames came late. The slowest, about 270 ms, are the screen being woken, which takes 241 ms each time.
- The battery was full from beginning to end, so this says nothing new about charging.
- **Turned off with the cable in, it stayed off,** with a black screen, for a little over a minute until it was on again.
- **Not tried:** the wired output. It was never used in this run.

### 6.4 The fourth: two hours in one go (2026-12-20, 2 h 14 min, about two of them on battery)

DACOS 0.4.1 with the song that goes on when another Bluetooth device is chosen. Ended by the owner with Power Off. The log is `data/device/run-2026-12-20-hours.*`.

- **No crash and no restart by `start.sh`**, 728 button presses, 118 plays logged (114 minutes of music). Between 24.4 and 28.9 MB stayed available, and it did not go down with time.
- **Battery: from 98 to 83% in 1 h 38 min, 9.2% an hour, so about 11 hours from full**, with music to AirPods (AAC) and Always-On Song on nearly all the time. Wi-Fi was on for the first part only. There is no run without Always-On Song to compare with, so what it costs by itself is not known.
- **A fault: AirPods that were connected and took no sound.** At 13:46, after a pause of about 14 minutes, BlueZ had the AirPods as connected while BlueALSA had no line for them. The song was played through the headphone socket, where nobody heard it. The owner switched Bluetooth off and on, chose the AirPods again, and had music after just under two minutes. DACOS tried such a line again five times and never asked BlueZ to connect the sound again. Put right the same day on the Mac; not yet seen on the player.
- 5.3% of 4,366 frames came late. Over half of them are the song on the dark screen being drawn anew, which nobody waits for.
- **Not known:** whether the wired output was heard. The log has music on it only in the fault above.
- The player was on again at 21:29, with the stock player. Whether the cable did that or the Power button, only the owner can say.

### 6.5 Before the flash (2026-12-21)

Checked on the Mac and on the player. On the player this only read, but for the stand-ins of §3, which were in its memory and are gone again:

- **The package** (`data/firmware/patched-1.1-card/v1.upt`, MD5 `e3a06bd4995efc845e18b37b5548fc4b`): every chunk is good. Of its 3,973 entries, `usr/bin/hiby_player.sh` is the only one that differs from the system built for the first flash, which has ADB. That file on the player is the one the lines were put into (`bb80d0f8…`). The kernel is the maker's.
- **The way back:** the maker's 1.1 on the Mac has the MD5 the maker gives, and the seven partitions of the backup have the SHA-256 written down then. The backup is still on this Mac only.
- **`start.sh`** on the card is the one in the repository. Its tests and those of the change-over pass (10).
- **The `v1.upt` on the card now is the one of the first flash, without these lines.** It has to be replaced, together with `v1_md5.txt`, or the update would change nothing.

What step D is, in order: the owner's yes; the battery above 80%; the two files on the card replaced and compared by MD5; on the player, with the stock player ("Start TempoTec"), Settings → System → Firmware update → Via SD-card → OK. The first flash failed once part-way and finished on the updater's own second run ([first-flash-plan.md §9](first-flash-plan.md#9-what-happened-2026-12-18)), so a failure on the screen is to be waited out, not switched off. If the player does not start afterwards: Power + Volume Up with the maker's 1.1 on the card.

## 7. Open questions, for step B

- Does the sound work if the stock player has never opened it since the start?
- Who mounts the card, and when? Seen on a start with the cable in (2026-12-20): it was mounted 6.6 s after the kernel started and let go again at 9.9 s, when the stock player offered it to the computer as a drive. It was not mounted again by itself.
- Why did the battery not charge in the first run (§6.1), and what does the player do when the cable is put in while it is off? (With the cable in as it is turned off, it stays off, §6.3.)
- How long from pressing Power until Home?
