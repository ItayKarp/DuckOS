# Every setting found, to choose from

*Made 2026-12-23. The owner: "first write a list of all possible settings options that you can find in either source tempotec or other os's that were built for the tempotec and we'll pick one by one to attack everything in the end, especially sonix player os".*

Pick by number. When one is chosen, its row says so; when it is built, `PRD-status.md` has the evidence and the row here says Done.

## How to read it

- **Stock**: `yes` = a setting of the TempoTec V1's own firmware. `text` = its wording is in the firmware, but it is switched off for the V1 or nothing shows that the V1 has it (the text is shared by all HiBy players).
- **Sonix**: `yes` = in Sonix 1.8.0 for the V1. `fork` = only in Rage-os, a Sonix for the HiBy R1.
- **Others**: `M` = the player of the V1 multitool project; `R` = Rockbox (its settings in general: the V1 port does not run yet, and not every one would work here).
- **DACOS**: what it does today. Empty = nothing.
- **Mine**: a suggested order, not a decision. *First* = small, or a dead row today, and worth having. *Next* = good, more work. *Later* = big, needs the player itself, or for few. *Skip* = would not do.


## Sound: output

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 1 | Output socket | 3.5 mm, 4.4 mm (Sonix also USB-C, Bluetooth) | text | yes |  | Nothing to switch on the V1: its driver does the same for both sockets. The dead row is taken out (2026-12-23) | Skip |
| 2 | Line out | Fixed full level for an amplifier; warns first, gives the volume back after | yes | yes | R |  | Next |
| 3 | Gain | Low, high | yes | yes | M |  | Next |
| 4 | DAC filter | Fast or slow roll-off, each low latency or phase compensated | yes | yes | M R | Done on the Mac 2026-12-23 (Settings, Sound); not heard on the player yet | Done |
| 5 | NOS | The DAC's non-oversampling mode, on or off | text | yes |  | Done on the Mac 2026-12-23 (Settings, Sound); not heard on the player yet | Done |
| 6 | DRE | The DAC's dynamic range enhancement, on or off | text | yes |  |  | Later |
| 7 | DSD output | DoP, native or converted to PCM | yes | yes |  | DSD is not played | Later |
| 8 | DSD gain compensation | 0 to 6 dB | yes | yes |  | DSD is not played | Later |
| 9 | USB audio out | An outside DAC on USB-C (stock: USB as device or host); 48 kHz compatibility | yes | yes |  |  | Later |

## Sound: volume

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 10 | Volume limit | The most the keys can reach; in Sonix one for each socket | yes | yes | M R | Done on the Mac 2026-12-23 (Settings, Sound), one for everything; not tried on the player yet | Done |
| 11 | Volume when turned on | As it was, or a fixed level | yes |  | M | Done on the Mac 2026-12-23 (Settings, Sound: Starting Volume): as it was, never above 40, or 10 to 40 in fives; not tried on the player yet | Done |
| 12 | Volume for each output | Each socket and Bluetooth remembers its own |  | yes |  | Done on the Mac 2026-12-23, always so and with nothing to set: the headphone sockets have one volume and Bluetooth another. The two sockets share theirs, being the same to the driver. Not tried on the player yet | Done |
| 13 | Volume step | How much one press changes: 1, 5 or 10% in Sonix |  | yes | R | Fixed | Next |
| 14 | Volume lock | The volume keys do nothing | text |  |  |  | Later |
| 15 | Volume as voltage | Shows mV or V instead of 0 to 100 |  | yes |  |  | Later |

## Sound: shaping

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 16 | Bit-perfect | One switch that turns all shaping off, and an honest mark when it is |  | fork |  | **The mark** is done on the Mac 2026-12-23: "Bit-Perfect" under the bar on Now Playing, only while it is true. A switch that turns all shaping off would have only the equaliser and Mono to turn off, which each have an off of their own. Not tried on the player yet | Done |
| 17 | ReplayGain | Off, by track, by album; Sonix also by track when shuffled | yes | yes | M R | Set aside 2026-12-23 when the owner asked whether it is wanted: no song in the backups of the card has a loudness tag, so it would do nothing. DACOS would have to measure the songs itself | Later |
| 18 | ReplayGain preamp and clip guard | A few dB up or down; never clip |  | yes | R |  | Next |
| 19 | Sound Check | Apple's loudness tags: adaptive or consistent |  | yes |  |  | Later |
| 20 | Balance | Left and right | yes | yes | M R | Done on the Mac 2026-12-23 (Settings, Sound): a slider, ten steps to each side, the last of which is off. In the DAC on the sockets, in the sound over Bluetooth. Not tried on the player yet, nor which side is which | Done |
| 21 | Mono | Both channels in one |  | yes | R | Done on the Mac 2026-12-23 (Settings, Sound): a switch, for the sockets and Bluetooth; songs are not bit-perfect meanwhile. Not tried on the player yet | Done |
| 22 | Graphic equaliser | 10 bands and presets (Rock, Jazz, Voice and so on) | yes | yes | R | Done on the Mac 2026-12-24 (Settings, Sound, Equalizer): four presets, one's own with names, five or ten bands of 6 dB. Not tried on the player yet | Done |
| 23 | Parametric equaliser | Sonix: 10 bands and two profiles; reads AutoEq files from the card | yes | yes | M R | The graphic one (22) has the filters it needs | Next |
| 24 | MSEB | HiBy's sliders: warmth, bass, voice, air; range 20, 40 or 100 | yes | yes |  |  | Later |
| 25 | Crossfeed | Amount, cut-off and delay, or low, medium and high |  | yes | M R |  | Next |
| 26 | Soundfield (stereo width) | From mono to twice as wide | text | yes | R |  | Later |
| 27 | Bass and treble | Two simple bars |  |  | R | Covered by the equaliser's presets and its five sliders (22) | Done |
| 28 | Compressor, surround, dithering | For noisy places, a wider stage, fine detail |  |  | R |  | Later |

## Playing

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 29 | Gapless | On or off | yes | yes |  | Always on | Next |
| 30 | Crossfade | Off, or 1 to 12 s; blended, or out and then in | yes | yes | R | Done on the Mac 2026-12-24 (Settings, Sound): off, 2, 4, 6, 8 or 12 s, blended. Not between songs that follow each other on an album, or of different quality. Not tried on the player yet | Done |
| 31 | Fade on pause and skip | Off, or up to 2 s |  |  | M R |  | Next |
| 32 | Play mode | In order, shuffle, loop, loop one | yes | yes | M R | On Now Playing | Have it |
| 33 | Continuous shuffle | A new order at each round |  | yes | R |  | Next |
| 34 | After an album | Stop, or go on with the next album or folder | yes | yes | M R | Done on the Mac 2026-12-24 (Settings, Sound): stop, or the next album by the artist and then by the next artist. DACOS has no folders to go on with. Not tried on the player yet | Done |
| 35 | Start where I left off | Song and place after a restart | yes | yes | M R | Always on | Next |
| 36 | Show Now Playing at the start | Instead of Home |  | yes | R |  | Next |
| 37 | Playing speed | Slower or faster at the same pitch (Sonix: audiobooks only) | text | yes | M R |  | Later |
| 38 | A-B loop | Marks two places and repeats between them | text | yes | M R |  | Later |
| 39 | Skip by time | Next and Previous move a set number of seconds |  |  | R |  | Later |
| 40 | Rewind a little after a pause | 0 to some seconds |  |  | R |  | Later |
| 41 | Lyrics | Show them; Sonix also looks for them online | text | yes | M |  | Later |

## Mixes (DACOS's own)

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 42 | Adventurousness | Familiar, Balanced, Adventurous: how much unheard music the mixes have |  |  |  | **Done** (2026-12-23, on the Mac) | Done |
| 43 | How many mixes, how long | 3 to 6 mixes of up to 50 songs |  |  |  | Fixed | Next |
| 44 | When mixes are renewed | 04:00 now |  |  |  | Fixed | Later |
| 45 | Mix by sound | On or off, and how far it has listened |  |  |  | Works with no switch, and stays so: the owner found a switch for it "quite pointless" (2026-12-24) | Dropped |
| 46 | Listening history | Forget it, or rest from recording it |  |  |  |  | Next |

## Library

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 47 | Scan the card again | Now, and by itself at the start | yes | yes | R | By itself at the start, and done on the Mac 2026-12-24 (Settings, Scan for Songs): looks through the card while DACOS runs and says what is new or gone. The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 48 | Sort order | By name, or by when added | text | yes | R | Fixed | Next |
| 49 | Artists list | By album artist or by song artist |  | yes | M | Fixed | Next |
| 50 | Split artists and genres | "A & B" appears under both; a list of names not to split |  | yes |  |  | Later |
| 51 | The, A and An when sorting | Ignored or not |  | yes |  |  | Later |
| 52 | Album grid | Covers instead of rows |  | yes |  |  | Later |
| 53 | Quality marks | Lossy, CD, Hi-Res |  | yes |  |  | Next |
| 54 | Allow deleting songs | From the card, asked each time | yes | yes | M |  | Next |
| 55 | Text encoding of tags | For old files that say nothing of it | text |  | R |  | Later |
| 56 | Arrange the Library page | Which rows, in what order |  | yes | R |  | Later |

## Display

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 57 | Brightness | A bar | yes | yes | M R | In the panel; not in Settings | Have it |
| 58 | Turn off the screen after | 15 s to never | yes | yes | M R | Done | Have it |
| 59 | Always-On Song | The song stays on the dark screen | yes | yes |  | Done; the others show it as a screensaver | Have it |
| 60 | Always-On light | Its own brightness, as a bar in Settings |  |  |  | Only by the finger on the edge | Next |
| 61 | Screensaver pictures and visualisers | Own pictures, bars, tape deck | yes | yes | R |  | Later |
| 62 | Text size | Small, normal, large | yes | yes | R | Done on the Mac 2026-12-24 (Settings, Display). The owner saw the pictures and keeps it; not tried on the player yet | Done |
| 63 | Accent colour | Twelve in Sonix | text | yes | M | Done on the Mac 2026-12-24 (Settings, Display): eight. The owner saw the pictures and keeps them; not tried on the player yet | Done |
| 64 | Light or dark | And OLED black | text | yes | R | Dark only | Next |
| 65 | Battery percentage | Show or hide | yes | yes | R | Done on the Mac 2026-12-24 (Settings, Display, Battery Percent), shown at first. The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 66 | Turn the screen round | By 180 degrees | text | yes | R |  | Next |
| 67 | Less motion | No sliding; saves battery |  |  |  |  | Next |
| 68 | Button-only rows | Smaller rows, for no touch |  |  |  | Planned (FR-UI-9) | Later |
| 69 | Now Playing layout | Eight in Sonix |  | yes | M R | One | Later |
| 70 | Fonts, icon sets, theme files | From the card | text | yes | R |  | Later |
| 71 | Picture and light at power-on | Own picture, 5 to 100% |  | yes |  | The start-up film | Later |
| 72 | Double tap to wake |  | text | yes |  | Sonix says the V1's panel cannot do it | Skip |

## Buttons and touch

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 73 | What each button does | Any key: nothing, play, next, previous, volume | text | yes | M | Fixed since 2026-12-23: Previous, Next and Play are for the music on every page, at the owner's word. The row in Settings that did nothing is gone (2026-12-24) | **First** |
| 74 | Double and long press | An action of their own | text | yes | R | Done on the Mac 2026-12-24 (Settings, Double Press): Play twice likes the song or shuffles, or does nothing of its own, as it begins. The long presses stay as they are. The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 75 | Buttons when the screen is off | All, only volume, or none | yes | yes | M R | Done on the Mac 2026-12-24 (Settings, Screen-Off Buttons): All Buttons at first, Volume Only, or None; Power always works. The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 76 | Holding Power | Menu, or off at once |  | yes |  | Always the menu | Next |
| 77 | In-line remote | One, two or three clicks on a cable | text | yes |  |  | Later |
| 78 | Quick panel | Which switches it has; from the top or the bottom | yes | yes | R | Fixed | Next |
| 79 | Gestures | Swipes on or off |  | yes | R | Always on | Later |
| 80 | Keyboard layout | Ten languages in Sonix |  | yes |  | English and Hebrew | Later |
| 81 | Screenshot | Volume Up and Power | yes | yes | R |  | Next |

## Power

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 82 | Sleep timer | A time, or the end of the song; then pause | yes | yes | M R | Done on the Mac 2026-12-24 (Settings, and the menu of the song that is on). Paused, the player turns itself off after the time of Auto Power Off (no. 83). The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 83 | Turn off when not used | Never, or 30 s to 6 h | yes | yes | M R | Done on the Mac 2026-12-24 (Settings, Auto Power Off): 5, 10 or 30 min, 1, 2 or 6 h, or Never; 30 min at first. The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 84 | Stop if nobody touches it | Music stops after some hours |  |  | M |  | Next |
| 85 | Standby | Deep sleep when idle | text | yes |  | Planned (FR-SYS-4) | Later |
| 86 | Charge limit | Off, 80%, or Smart: full only shortly before the listener's usual time |  | yes |  | Done on the Mac 2026-12-24 (Settings, Charge Limit), off at first. The owner saw the pictures and keeps it. Not tried on the player yet: whether its power chip really holds the charge is to be seen there | Done |
| 87 | Charging current | No more than 500 mA | text | yes |  |  | Later |
| 88 | Status light | Off, how bright, how fast, off in standby | yes | yes |  |  | **First** |
| 89 | Status light with the music | Bass, energy, rainbow |  | yes |  |  | Later |
| 90 | Screen when charging turned off | Shows the battery |  | yes |  |  | Later |

## Bluetooth

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 91 | On, devices, forget |  | yes | yes | M | Done | Have it |
| 92 | Codec | Best, or LDAC, aptX, AAC, SBC | yes | yes |  | Chosen by the system | **First** |
| 93 | LDAC quality | Quality or steady connection | text |  |  |  | Next |
| 94 | Volume follows the headphones | On or off | text |  |  | Always on | Next |
| 95 | Name of the player | What others see | text |  | M | Fixed | Next |
| 96 | Rename a device | Only on this player |  | yes |  |  | Next |
| 97 | AirPods | Battery and noise control |  | yes |  |  | Next |
| 98 | Be a Bluetooth speaker | A phone plays through the player | text | yes | M |  | Later |

## Wi-Fi and the network

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 99 | On, networks, forget |  | yes | yes | M | Done | Have it |
| 100 | Hidden network | Name and password typed |  | yes |  |  | Next |
| 101 | Network details | Address, signal, security | text | yes | M | Only the state | Later |
| 102 | Send music over Wi-Fi | From a browser | text | yes |  | Planned (FR-LIB-12) | Next |
| 103 | AirPlay | The player as a speaker | yes | yes |  |  | Later |
| 104 | DLNA | Both ways in Sonix | yes | yes | M |  | Later |
| 105 | Control from a phone | HiByLink, SonixLink | yes | yes |  |  | Later |
| 106 | Scrobbling | Last.fm, ListenBrainz |  | yes |  |  | Next |
| 107 | Streaming, radio, podcasts | Tidal, Qobuz, Subsonic, stations, feeds | text | yes |  | Streaming is ruled out (PRD §3) | Later |
| 108 | Airplane mode | Both radios off at once |  | yes |  |  | Next |

## USB

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 109 | When plugged in | Ask, charge only, card on the computer, USB DAC | text | yes | M R |  | **First** |
| 110 | Card read-only on the computer |  |  |  | M |  | Later |
| 111 | Player as a USB DAC | With a low-latency switch in Sonix | yes | yes | M R | Planned (FR-PB-10) | Later |

## System

| # | Setting | Choices | Stock | Sonix | Others | DACOS | Mine |
|---|---|---|---|---|---|---|---|
| 112 | Date, time, time zone |  | yes | yes |  | Done | Have it |
| 113 | 12 or 24 hours |  | yes | yes | R | Done on the Mac 2026-12-24 (Settings, Date & Time, 24-Hour Time), on at first. The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 114 | Language | 13 in the stock player, 12 in Sonix | yes | yes | R | English only; planned (FR-SYS-7) | Next |
| 115 | Software update | Look for one, install, go back | yes | yes |  | Done | Have it |
| 116 | Tell me of updates | On or off |  | yes |  | Always on | Next |
| 117 | About | Version, card space, serial number, battery | yes | yes | M | Done on the Mac 2026-12-24: version, card space, battery, songs, albums and artists; no serial number. The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 118 | Card health | A quick reading test |  | yes |  | The read-only repair exists, unseen | Next |
| 119 | Battery history | Hours since charging, use now |  | yes |  |  | Later |
| 120 | Reset settings | And, if wanted, playlists or history | yes | yes | M | Done on the Mac 2026-12-24 (Settings, Reset Settings): every choice in Settings, after a question; music, likes, history, presets, networks, devices and the clock stay. Clearing the history is not offered. The owner saw the pictures and keeps it. Not tried on the player yet | Done |
| 121 | Format the card |  | text |  |  |  | Skip |
| 122 | Developer options | ADB, logs, processes | yes | yes |  |  | Next |
| 123 | Turn features off | Each frees its memory |  | yes |  |  | Later |
| 124 | Games, notes, books, calculator, pet |  | text | yes | M R | Not a music player's work | Skip |

## What the player itself allows

- The sound card has switches for the socket, the DAC filter (0 to 4), NOS, DoP, and left and right volume. So 1, 4, 5 and 20 need no work on samples: they keep the sound bit-perfect. It has **no** switch for gain or DRE by that name; how the stock player and Sonix do those is still to be found.
- The player does not say whether something is in a socket, so the output has to be chosen by hand.
- Equaliser, ReplayGain, crossfade, crossfeed, mono and width change the samples. They are off at first, and DACOS must then not say bit-perfect (FR-PB-9).
- Sonix is under the GPL 3, as DACOS is: its code can be used with its authors named. Its code is C, so mostly it shows how the player wants to be spoken to.

## Where this comes from

- **Stock:** firmware 1.2, read from the maker's own file: `usr/resource/set_functions.json` (which system settings the V1 has; the same in 1.1), and the English texts `sys_set`, `play_settings`, `bluetooth`, `net_settings`, `eq`, `mseb`. For playing and sound there is no such list of what the V1 shows: those are `yes` when the stock program also has the row by name. Firmware 1.3 and 1.4 exist and were not read.
- **Sonix:** [mr-f0xx/sonix-player-tempotec-v1](https://github.com/mr-f0xx/sonix-player-tempotec-v1) 1.8.0, commit `b7eec6ec9c` (2026-12-23): its settings pages in the source, `English.ini`, `FEATURES.md`.
- **Multitool:** [Thundercok/tempotec-v1-multitool](https://github.com/Thundercok/tempotec-v1-multitool), `player/src/ui.c`.
- **Rockbox:** [`apps/settings_list.c`](https://github.com/Rockbox/rockbox/blob/master/apps/settings_list.c); its [V1 port](https://github.com/SunKun1145/tempotec-v1-rockbox) says there is no build that runs.
- **Looked at, with no settings of their own to add:** [mykbas' mod](https://github.com/mykbas/tempotec-v1-mod) and [its 1.4 version](https://github.com/jeromelaliagg/tempotec-v1-1.4-mod) (stock, with the volume warning off and other layouts), [multiboot](https://github.com/SunKun1145/tempotec-v1-multiboot) (which system starts), [kusti420's](https://github.com/kusti420/tempotec-v1) (stock; holding a volume key skips). For the HiBy R1: [Rage-os](https://github.com/hkhrithik007/Rage-os). Other R1 systems were only skimmed.
