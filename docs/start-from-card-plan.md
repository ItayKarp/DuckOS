# Starting by itself from the memory card

**A plan, written 2026-12-20. Step A is done, on the Mac. Nothing has been done on the player.** It is [roadmap stage 3](PRD.md#8-release-plan): DACOS starts when the player is turned on, from the card, and the stock system stays whole behind it.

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

Tried on the Mac with stand-ins for the card (test `without_a_card_or_with_a_bad_one_it_is_a_stock_player`): no card; a card without DACOS; DACOS that took care of it; DACOS that gives up; a spoilt `start.sh`; a card that nobody had mounted, both ways; a card that cannot be read. Only the two where DACOS took care of it do not go on to the stock player. At the most it waits 2 to 3 s. Not tried under the player's own shell (BusyBox).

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
- [x] Read the battery every 20 s, and see whether the cable is in (the battery is then green)
- [x] "Battery Low" in the status bar at 10% and at 5%; at 2%, read three times in a row, the player is turned off
- [x] Paused and left alone for 30 minutes, the player turns itself off, unless the cable is in
- [x] "Start TempoTec" in the power menu
- [x] `start.sh`, and its tests (`crates/dacos/tests/start_script.rs`)
- [x] `os/upt/upt.py insert`: puts the lines into that one file. Done with the 1.1 that is on the player (2026-12-20, `data/firmware/patched-1.1-card/`): of 3,973 entries one differs, nothing of the old script is lost, the kernel is the maker's, and the package unpacks to the same images. Not flashed. No automated test, as for the rest of the tool.

Not there afterwards either, and found in the stock player: the card as a drive on the computer (ADB has taken its place already), the DAC for a computer, AirPlay, DLNA and the equaliser. The stock player has them, one restart away.

## 6. Steps

| | What | Writes to the flash | Goes on when |
|---|---|---|---|
| A | §5, on the Mac. **Done 2026-12-20.** | No | Every test passes |
| B | **Rehearsal.** Over ADB, soon after turning on, the stock player is ended, not frozen, and `start.sh` is run as the hook would run it. Restarting brings the stock player back. | No | Screen, keys, touch, sound, Bluetooth, Wi-Fi, charging and turning off all work without the stock player, for an hour of music |
| C | The patched 1.1 is built, and compared: one file differs | No | It does |
| D | **The flash.** Battery above 80%, the card's contents on the Mac, the maker's 1.1 ready | **Yes: `rootfs`, once** | The owner says yes to this step by name |
| E | Some days of daily use | No | The owner says so |

**The order was told to the owner differently before: first starting from the card, and a flash only some days later.** That cannot be: starting by itself needs step D. What can come before it is step B. The flash that replaces the stock system is another one, after step E.

## 7. Open questions, for step B

- Does the sound work if the stock player has never opened it since the start?
- Who mounts the card, and when?
- Does the battery charge without the stock player, and what does the player do when it is off and the cable is put in?
- How long from pressing Power until Home?
