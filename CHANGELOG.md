# Changelog

## [0.6.0](https://github.com/ItayKarp/DuckOS/compare/v0.5.0...v0.6.0) (2026-12-24)

### ⚠ BREAKING CHANGES

* **audio:** Previous, Next and Play no longer move through lists or choose from them. Use your finger on the screen for that. No picture: it is what the buttons do

### Highlights

#### Say what kind of music a song or an artist is

When DACOS has a song wrong, you can put it right yourself. Hold a finger on the song in any list, or on the heart while it plays, and choose Kind of Music.

- Pick one of sixteen kinds, for only this song or for all by its artist. Held on an artist in Artists, it is for all their songs.
- Your word goes before everything DACOS works out: the song is only in mixes of the kind you chose.
- Today's mixes are made again at once, and the song that is on plays on.
- It is remembered for good. Automatic, at the top, takes it back.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/fb6d1ec637f1c774e052387366344ad285012411/crates/dacos-ui/tests/golden/taste_kinds.png" width="200" alt="The kinds to choose from"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/fb6d1ec637f1c774e052387366344ad285012411/crates/dacos-ui/tests/golden/taste_kind_for.png" width="200" alt="For the song, or for the artist"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/fb6d1ec637f1c774e052387366344ad285012411/crates/dacos-ui/tests/golden/taste_kind_said.png" width="200" alt="It says what it is from now on"> |
| :---: | :---: | :---: |
| The kinds to choose from | For the song, or for the artist | It says what it is from now on |

<sub>([fb6d1ec](https://github.com/ItayKarp/DuckOS/commit/fb6d1ec637f1c774e052387366344ad285012411))</sub>

#### A sleep timer

Pauses the music by itself, after 10 minutes to 2 hours or at the end of the song. It gets quieter over the last 30 seconds. It is in Settings and in the menu of the song that is on, and both say how much time is left.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/sleep_timer_30.png" width="200" alt="Half an hour, and what is left of it"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/fb6d1ec637f1c774e052387366344ad285012411/crates/dacos-ui/tests/golden/sleep_timer_song_menu.png" width="200" alt="In the menu of the song"> |
| :---: | :---: |
| Half an hour, and what is left of it | In the menu of the song |

<sub>([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))</sub>

#### Choose the size of the text and the accent colour

Settings, Display has both, and each changes at once.

- Text Size is Small, Normal or Large, in the lists and in the player.
- Accent Color is one of eight, for what is selected or playing.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/look_large_songs.png" width="200" alt="Songs with large text"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/look_purple_panel.png" width="200" alt="The panel in purple"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/look_blue_colors.png" width="200" alt="The eight colours"> |
| :---: | :---: | :---: |
| Songs with large text | The panel in purple | The eight colours |

<sub>([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))</sub>

#### An equaliser with presets you can save and name

Settings, Sound, Equalizer changes how the music sounds: Bass Boost, Less Bass, Clearer Voices, Softer Treble, or a preset of your own.

- Make up to 20 presets, each with a name you give it. A new one begins as the one that was on.
- Move five sliders with your finger, or ten if you want to be exact, and hear the change at once.
- Off leaves the music exactly as it is in the file.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/equalizer_sliders.png" width="200" alt="Five sliders for a preset of your own"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/equalizer_ten.png" width="200" alt="Ten sliders to be exact"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/settings_equalizer.png" width="200" alt="The presets"> |
| :---: | :---: | :---: |
| Five sliders for a preset of your own | Ten sliders to be exact | The presets |

<sub>([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))</sub>

#### A charge limit that learns when you listen

A battery that is not kept full wears out more slowly. Settings, Charge Limit stops charging at 80%, or is Smart.

- Smart holds the battery at 80% and fills it up just before the time you usually listen. It learns that from a week of your own listening.
- The player runs from the cable while the charge is held.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/charge_limit_smart.png" width="200" alt="The choices"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/charge_limit_settings.png" width="200" alt="In Settings"> |
| :---: | :---: |
| The choices | In Settings |

<sub>([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))</sub>

### Also new

#### Mixes

- **Choose how adventurous your mixes are** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Adventurousness says how much of your mixes is music you have but have not played yet. Another choice makes today's mixes again.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/settings_adventurousness.png" width="200" alt="The three choices"><br><sub>The three choices</sub>
- **Israeli music has a mix of its own** ([fb6d1ec](https://github.com/ItayKarp/DuckOS/commit/fb6d1ec637f1c774e052387366344ad285012411))<br>Songs in Hebrew, or tagged Israeli, make a mix of their own, once there are 20 of them by 4 artists. Hebrew rap goes to Hip-Hop.

  - An artist who writes their songs in English letters may not be recognised. Kind of Music puts that right for all their songs.
- **Mixes by how the songs sound** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>DACOS can listen to your songs and put together those that sound alike, also songs you have hardly played. It does so while the player is on the cable with the screen off and no music on, and stops when you need it.

  - It needs a file that is not part of DACOS yet, because of its licence. How you will get it is not decided. Without it the mixes are as before.

#### Library

- **Scan the card for songs while DACOS runs** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Songs you copy to the card no longer wait for the next start. Settings, Scan for Songs looks through the card and says how many are new or gone. New ones are in your lists at once, and in the mixes from the next day.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/scan_found.png" width="200" alt="Twelve new songs were found"><br><sub>Twelve new songs were found</sub>

#### Screens and touch

- **About says how full the card is** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, About shows the version, the free space on the card, the battery, and how many songs, albums and artists you have.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/about.png" width="200" alt="The page About"><br><sub>The page About</sub>
- **Choose which buttons work with the screen off** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Screen-Off Buttons leaves all of them, only the volume, or none, for a player in a pocket. Power always works.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/dark_buttons.png" width="200" alt="The three choices"><br><sub>The three choices</sub>
- **Count the hours to 12 or to 24** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Date & Time, 24-Hour Time switches between 20:07 and 8:07 PM.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/hours_12.png" width="200" alt="Hours to twelve"><br><sub>Hours to twelve</sub>
- **Hold a setting to read what it does** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Hold a finger on a setting whose name does not say it all, and a panel tells you what it does, what you will notice and where it does nothing.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/explained_crossfade.png" width="200" alt="What Crossfade does"><br><sub>What Crossfade does</sub>
- **Press Play twice to like the song or shuffle** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Double Press gives a second quick press of Play a job, also with the screen off. It is Off until you choose something.

  - Like Song only ever likes, so pressing it again takes nothing away.
  - While it is on, a single press waits about a third of a second.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/double_press.png" width="200" alt="What pressing Play twice does"><br><sub>What pressing Play twice does</sub>
- **Put every setting back to how it began** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Reset Settings asks first and then does it. Your music, likes, history, sound presets, Wi-Fi networks and Bluetooth devices stay.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/reset_asked.png" width="200" alt="It asks first"><br><sub>It asks first</sub>
- **The battery without its figure** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Display, Battery Percent takes the figure out of the battery.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/battery_percentage_off.png" width="200" alt="Only the battery"><br><sub>Only the battery</sub>

#### Sound

- **Balance and Mono** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Sound, Balance turns the left or the right side down, for ears or headphones that are not equally loud. Mono plays both sides in both ears, for listening with one.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/settings_balance_left.png" width="200" alt="A little to the left"><br><sub>A little to the left</sub>
- **Choose the DAC's filter, or NOS** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Sound has the four filters of the DAC, and a switch for NOS, which turns its smoothing off. Both are for wired headphones, and the difference is small.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/settings_dac_filter.png" width="200" alt="The four filters"><br><sub>The four filters</sub>
- **Fade songs into each other** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Sound, Crossfade lets a song fade out while the next one fades in, over 2 to 12 seconds. Songs that follow each other on an album still play as they were made.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/settings_crossfade.png" width="200" alt="How long the fade is"><br><sub>How long the fade is</sub>
- **Go on with the next album** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Sound, After an Album plays the artist's next album when one ends, and then the next artist's. Until you choose it, the music stops there as before.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/settings_after_an_album.png" width="200" alt="Stop, or the next album"><br><sub>Stop, or the next album</sub>
- **Limit the volume, and choose where it starts** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Sound has both.

  - Volume Limit is the loudest the volume keys and the bar can go.
  - Starting Volume is how loud the player is when you turn it on: where you left it, but never above 40, or a level of your choice.
  - The headphone sockets and Bluetooth each remember their own volume.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/settings_volume_limit.png" width="200" alt="The loudest it can go"><br><sub>The loudest it can go</sub>
- **See when a song is bit-perfect** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Now Playing says Bit-Perfect when the song reaches the DAC exactly as it is in the file.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/now_playing_bit_perfect.png" width="200" alt="The words under the bar"><br><sub>The words under the bar</sub>

#### Starting and updating

- **Choose when the player turns itself off** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Settings, Auto Power Off goes from 5 minutes to 6 hours, or Never. It counts while no music plays and nobody touches the player, and not on the cable. It is 30 minutes until you choose, as before.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/power_off_after.png" width="200" alt="How long it waits"><br><sub>How long it waits</sub>

### Fixed

#### Mixes

- **A clock that lost the time no longer replaces your mixes** ([18492df](https://github.com/ItayKarp/DuckOS/commit/18492df4636cef3d4a20874f6539faf80af8a5a9))<br>If the player's clock had lost the time, for example after the battery ran empty, DACOS made mixes for a day in 2020 and saved them over yours. Now your last mixes stay, and the new ones are made as soon as the clock is right, from Wi-Fi or set by hand.

  - A player that was off at 04:00, for a night or for a week, has its new mixes when DACOS starts. It did before, and is tested now.
- **A mix keeps to its kind of music** ([fb6d1ec](https://github.com/ItayKarp/DuckOS/commit/fb6d1ec637f1c774e052387366344ad285012411))<br>Singers and soft rock came up in Metal, because a tag as broad as "Rock" was enough to let them in, and with them everything that sounds like them. Now a song has to be of the mix's kind and like most of what is in it.

  - A mix may be shorter than 50 songs. It is no longer filled up with something else.
  - Its name is true of at least 80% of its songs.
  - There can be more mixes: a kind you have enough of, and do not skip more than the rest, gets a free place.
  - "New · like" names the song that is really the closest.
  - The mixes change once, on the day you get this.

  It works best with the file that lets DACOS hear how songs sound, and a second one beside it. Neither is part of DACOS yet, because of the licence. Without them the mixes go by the tags.

#### Library

- **A card that went read-only is made writable again** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>After a single wrong reading the player could stop writing to the card, and from then on it kept no plays or likes. DACOS now notices within seconds and puts it right, and says so if it cannot. What you played and liked meanwhile is kept.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/8416d88ec425bc6acf6767e9ae26522dd027b52e/crates/dacos-ui/tests/golden/card_message.png" width="200" alt="If it cannot be put right"><br><sub>If it cannot be put right</sub>

#### Screens and touch

- **The Always-On Song no longer stays when the screen is turned on** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>It was seen once. Two faults that could cause it are put right.
- **Two rows in Settings that did nothing are gone** ([8416d88](https://github.com/ItayKarp/DuckOS/commit/8416d88ec425bc6acf6767e9ae26522dd027b52e))<br>Output had nothing to choose on this player, and Buttons did nothing.

### Faster

#### Everything else

- **More memory left free for music and downloads** ([18492df](https://github.com/ItayKarp/DuckOS/commit/18492df4636cef3d4a20874f6539faf80af8a5a9))<br>DACOS now leaves about 31 MB of the player's memory free, where it was about 25 MB before, measured on the player.

  - Bluetooth shuts down fully once it has been off for a minute. Switched on after that, it takes about 5 seconds to be ready, where it took one.
  - Memory that downloads and new mixes have used is given back while the screen is off.
  - Two programs of the original player that DACOS has no use for are ended.
  - If DACOS crashes while Bluetooth is shut down, Bluetooth is started again by itself.

## [0.5.0](https://github.com/ItayKarp/DuckOS/compare/v0.4.1...v0.5.0) (2026-12-23)

### Highlights

#### Add Music downloads songs from Telegram straight to the card

Home has a new page, Add Music. Sign in to your own Telegram with a QR code or a phone number, open any of your chats, and download songs from it over Wi-Fi, one or many. No computer is needed.

- "Get New Songs" is a switch for each chat: what comes in after it is put on is downloaded by itself, also with the screen off.
- Downloads go on after a cut or a restart, and stop when the battery is low. Each file is checked, and gets a place on the card, a cover and the names it lacks.
- New songs are in the library without a restart, also while music plays.
- The sign-in is kept in the player's own memory, never on the card.
- Telegram's ads are a small mark in the top bar.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/209aef03c5706a2834be517e54e6d5855569b1fd/crates/dacos-ui/tests/golden/add_music_chats_auto.png" width="200" alt="Your chats"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/209aef03c5706a2834be517e54e6d5855569b1fd/crates/dacos-ui/tests/golden/add_music_two_marked.png" width="200" alt="Choose one song or many"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/209aef03c5706a2834be517e54e6d5855569b1fd/crates/dacos-ui/tests/golden/add_music_downloads.png" width="200" alt="What is on its way"> |
| :---: | :---: | :---: |
| Your chats | Choose one song or many | What is on its way |

<sub>([209aef0](https://github.com/ItayKarp/DuckOS/commit/209aef03c5706a2834be517e54e6d5855569b1fd))</sub>

#### Search for artists, albums and songs

Tap the magnifying glass on Home, or choose Search under Songs. The best two finds show over the keys while you type and open or play with a tap; the Search key lists everything that was found.

- Accents, capitals and signs make no difference: "bjork" finds Björk and "acdc" finds AC/DC. The artist's name helps to find a song.
- There are Hebrew letters too.
- Letters that are likely to come next in the names of your library are easier to hit. The keys look the same, and the middle of a key always types it. Passwords, codes and numbers keep fixed keys.
- A name you nearly typed is offered as "Did you mean".

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/2b899edd0451202aee05f265bdf8362b134f8997/crates/dacos-ui/tests/golden/search_best.png" width="200" alt="Finds while you type"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/2b899edd0451202aee05f265bdf8362b134f8997/crates/dacos-ui/tests/golden/search_did_you_mean.png" width="200" alt="A name nearly typed"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/2b899edd0451202aee05f265bdf8362b134f8997/crates/dacos-ui/tests/golden/search_hebrew.png" width="200" alt="Hebrew letters"> |
| :---: | :---: | :---: |
| Finds while you type | A name nearly typed | Hebrew letters |

<sub>([2b899ed](https://github.com/ItayKarp/DuckOS/commit/2b899edd0451202aee05f265bdf8362b134f8997))</sub>

#### A queue with Up Next, and swipes that fill it and skip

The icon at the top right of Now Playing opens the queue. Up Next has the songs you put in by hand; they play first, once each, and then the rest of what you started goes on. Shuffle and loop leave Up Next alone, and starting something else keeps it.

- Swipe right on a song in a list to put it into Up Next. In the queue, swipe left to take a song out, or drag its handle to move it.
- Hold a song or an album to play it next or add it.
- Because a swipe right on a song now adds it, going back from there begins at the left edge of the screen. Where there is no song, a swipe right goes back as before.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/acfc80b66815602bfa50033c32fbc62475cbb202/crates/dacos-ui/tests/golden/queue_up_next.png" width="200" alt="Up Next, in the queue"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/acfc80b66815602bfa50033c32fbc62475cbb202/crates/dacos-ui/tests/golden/sideways_up_next.png" width="200" alt="Swipe right to add a song"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/acfc80b66815602bfa50033c32fbc62475cbb202/crates/dacos-ui/tests/golden/queue_carried.png" width="200" alt="Drag a song to move it"> |
| :---: | :---: | :---: |
| Up Next, in the queue | Swipe right to add a song | Drag a song to move it |

<sub>([acfc80b](https://github.com/ItayKarp/DuckOS/commit/acfc80b66815602bfa50033c32fbc62475cbb202))</sub>

#### Always-On Song also stays when Power turns the screen off

With the switch on and a song playing, Power leaves the song on the screen, as when the screen goes off by itself. Paused, the song goes after 3 seconds instead of a minute. The switch is in Settings, Display, and is off at first.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/209aef03c5706a2834be517e54e6d5855569b1fd/crates/dacos-ui/tests/golden/song_stays_1.png" width="200" alt="The song that plays"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/f4bfd5d22e2675da134df5ef9ee1ed0db6af6f95/crates/dacos-ui/tests/golden/song_stays_setting.png" width="200" alt="The switch in Settings"> |
| :---: | :---: |
| The song that plays | The switch in Settings |

<sub>([447c7f2](https://github.com/ItayKarp/DuckOS/commit/447c7f26575ddbb54f07830bc89ace7fb8113711))</sub>

#### Like or hide a song or an artist, and Liked Songs on Home

Tap the heart on Now Playing to like a song. Hold the heart, or hold a song or an artist in a list, for the rest: hide it, or say that it is not for this mix. Everything you like is in Liked Songs on Home.

- A hidden song stays in the library, greyed, and plays only when you choose it. One hidden while it plays is left at once.
- The next day's mixes follow what you said.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/acfc80b66815602bfa50033c32fbc62475cbb202/crates/dacos-ui/tests/golden/taste_now_liked.png" width="200" alt="The heart on Now Playing"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/209aef03c5706a2834be517e54e6d5855569b1fd/crates/dacos-ui/tests/golden/taste_liked_songs.png" width="200" alt="Liked Songs"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/209aef03c5706a2834be517e54e6d5855569b1fd/crates/dacos-ui/tests/golden/taste_menu.png" width="200" alt="Hold a song for the rest"> |
| :---: | :---: | :---: |
| The heart on Now Playing | Liked Songs | Hold a song for the rest |

<sub>([209aef0](https://github.com/ItayKarp/DuckOS/commit/209aef03c5706a2834be517e54e6d5855569b1fd))</sub>

#### Move to another place in a song with a finger or a held key

Slide along the progress bar on Now Playing. The bar grows, and the time gone and the time left stand large over its ends. The music plays on meanwhile, and the song goes to the new place when you lift the finger.

- The bar can be taken anywhere between the song's names and the buttons.
- Next or Previous held does the same, ten seconds at a time.
- The end of the bar is two seconds before the song's, so it never skips by accident. A paused song stays paused.

| <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/acfc80b66815602bfa50033c32fbc62475cbb202/crates/dacos-ui/tests/golden/seek_held.png" width="200" alt="The bar while a finger is on it"> | <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/acfc80b66815602bfa50033c32fbc62475cbb202/crates/dacos-ui/tests/golden/seek_by_key.png" width="200" alt="The same with a key held"> |
| :---: | :---: |
| The bar while a finger is on it | The same with a key held |

<sub>([47c780f](https://github.com/ItayKarp/DuckOS/commit/47c780f4fd0f4ac9f95f767d44fd4fcd7d088309))</sub>

### Also new

#### Mixes

- **A mix of new music** ([4524102](https://github.com/ItayKarp/DuckOS/commit/4524102ee3261bf538e8baba046aae3721662d43))<br>"New Music" is the last mix on Home: at most 25 songs added in the last 30 days and hardly played, whatever kind they are. The artists take turns, and Now Playing says when a song was added.

  - A song is as new as its file's date, so a file whose tags were edited counts as new again.
  - When more than half the library is new, there is no such mix.
- **New mixes at four in the morning** ([c0a2673](https://github.com/ItayKarp/DuckOS/commit/c0a2673e0d611f4bab6be9ff640c76305862acbd))<br>The day's new mixes are made at 04:00 while DACOS runs. Until now that happened only when it was started. Home shows them by itself, and what is playing goes on. If the player was off at four, they are made at the next start.

#### Screens and touch

- **A bigger top bar with Wi-Fi and the exact volume** ([f4bfd5d](https://github.com/ItayKarp/DuckOS/commit/f4bfd5d22e2675da134df5ef9ee1ed0db6af6f95))<br>The clock is bold and larger, and so are the Bluetooth and battery marks.

  - The volume stands right after the clock: a speaker, and the exact number.
  - The Wi-Fi mark is white when joined to a network, dim while Wi-Fi is on without one, and gone when it is off.
  - The play mark is gone from the bar.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/f4bfd5d22e2675da134df5ef9ee1ed0db6af6f95/crates/dacos-ui/tests/golden/volume_marks.png" width="200" alt="The new top bar at five volumes"><br><sub>The new top bar at five volumes</sub>
- **Always-On Song wakes smoothly into the screen it covered** ([ea93d33](https://github.com/ItayKarp/DuckOS/commit/ea93d33e77a1e15c403767ecd066505b8b83fb5e))<br>Power used to change the picture and the light in one step. Now the light comes up while the song dissolves into the screen that was left, in about half a second. On Now Playing the cover moves up to its place. Power again half way brings the song back at once.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/acfc80b66815602bfa50033c32fbc62475cbb202/crates/dacos-ui/tests/golden/song_stays_waking.png" width="200" alt="Half way into Now Playing"><br><sub>Half way into Now Playing</sub>
- **Skip songs with a swipe on the mini player** ([acfc80b](https://github.com/ItayKarp/DuckOS/commit/acfc80b66815602bfa50033c32fbc62475cbb202))<br>Left is the next song and right the one before. Where there is none, it gives a little and comes back, and the music goes on.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/acfc80b66815602bfa50033c32fbc62475cbb202/crates/dacos-ui/tests/golden/bar_to_the_next_song.png" width="200" alt="On its way to the next song"><br><sub>On its way to the next song</sub>
- **The brightness of Always-On Song goes with a finger on its edge** ([209aef0](https://github.com/ItayKarp/DuckOS/commit/209aef03c5706a2834be517e54e6d5855569b1fd))<br>Slide up or down on the right edge of the dark screen, where there is a faint line. It has a level of its own, which is kept.

  <img src="https://raw.githubusercontent.com/ItayKarp/DuckOS/209aef03c5706a2834be517e54e6d5855569b1fd/crates/dacos-ui/tests/golden/song_stays_2.png" width="200" alt="The faint line on the right edge"><br><sub>The faint line on the right edge</sub>

#### Sound

- **Tracks of the same kind follow each other without a gap** ([209aef0](https://github.com/ItayKarp/DuckOS/commit/209aef03c5706a2834be517e54e6d5855569b1fd))<br>The next song is made ready ten seconds before the one that plays ends, and the silence that MP3 files have at both ends is cut. Between songs of different sample rates there is still a short break.

#### Bluetooth

- **The buttons of Bluetooth headphones work, and they are told what plays** ([209aef0](https://github.com/ItayKarp/DuckOS/commit/209aef03c5706a2834be517e54e6d5855569b1fd))<br>Play, pause, next and previous on the headphones do the same as the keys of the player. On AirPods one, two and three taps work.

### Fixed

#### Mixes

- **A song heard once is not called new** ([4524102](https://github.com/ItayKarp/DuckOS/commit/4524102ee3261bf538e8baba046aae3721662d43))<br>Nor is it called "on repeat".
- **Flicking through songs does not empty the next day's mixes** ([4524102](https://github.com/ItayKarp/DuckOS/commit/4524102ee3261bf538e8baba046aae3721662d43))<br>Every song you flicked past was counted as heard and rested the next day, so an evening of looking around left the mixes with a handful of songs. Songs flicked past no longer count.

#### Screens and touch

- **No black picture just before the screen goes off** ([acfc80b](https://github.com/ItayKarp/DuckOS/commit/acfc80b66815602bfa50033c32fbc62475cbb202))<br>A black picture was drawn for a moment before the light went out.
- **Settings &gt; Display opens with the Always-On Song switch in sight** ([447c7f2](https://github.com/ItayKarp/DuckOS/commit/447c7f26575ddbb54f07830bc89ace7fb8113711))<br>The page used to open with the switch out of sight, below the edge of the screen.
- **The charging mark changes at once with the cable** ([209aef0](https://github.com/ItayKarp/DuckOS/commit/209aef03c5706a2834be517e54e6d5855569b1fd))<br>It could take 20 seconds after the cable went in or out.
- **The first skip changes the song on the dark screen too** ([c5bad57](https://github.com/ItayKarp/DuckOS/commit/c5bad576b4af8220f8b05f77d4f27ba9cbc6da7b))<br>With Always-On Song, the song before stayed on the screen after the first skip. A skip also waited up to 3 seconds for the new cover. Now the new song shows within 0.4 seconds, and its cover follows if it was not ready.
- **The lowest brightness can still be read** ([acfc80b](https://github.com/ItayKarp/DuckOS/commit/acfc80b66815602bfa50033c32fbc62475cbb202))<br>At the bottom of the bar the screen was so dark that it looked like it was off. The bar now begins at a light that can be read. Always-On Song keeps its own low light.

#### Bluetooth

- **A song goes on when another Bluetooth device is chosen** ([209aef0](https://github.com/ItayKarp/DuckOS/commit/209aef03c5706a2834be517e54e6d5855569b1fd))<br>It used to stop, with nothing left to play. Now it waits at its place and goes on at the new device. If that one does not connect, the song stays paused where it was.
- **Headphones that are connected but silent are put right** ([209aef0](https://github.com/ItayKarp/DuckOS/commit/209aef03c5706a2834be517e54e6d5855569b1fd))<br>Sometimes headphones connected and took no sound. DACOS now notices, asks for the sound again and then connects them afresh, while the song waits at its place. If neither helps, the song stays paused.

#### Starting and updating

- **DACOS starts itself again when it was read wrong from the card** ([acfc80b](https://github.com/ItayKarp/DuckOS/commit/acfc80b66815602bfa50033c32fbc62475cbb202))<br>The program was once read wrong from the card and ran on damaged, which kept the processor busy for a day. DACOS now compares itself with the card every 15 minutes and starts itself again when nobody would notice.

## [0.4.1](https://github.com/ItayKarp/DuckOS/compare/v0.4.0...v0.4.1) (2026-12-20)


### Fixed

* **bt:** The volume keys work on every Bluetooth speaker, with no sudden loud moment ([816e914](https://github.com/ItayKarp/DuckOS/commit/816e914c2dab82a26d8807ad2526c2f31855ff93))

## [0.4.0](https://github.com/ItayKarp/DuckOS/compare/v0.3.0...v0.4.0) (2026-12-20)


### New

* **audio:** The song, the place in it, the queue and the volume come back after a restart ([3e79af5](https://github.com/ItayKarp/DuckOS/commit/3e79af529ed4415a0a56338e32bd4c735d68c6aa))
* DACOS is ready to run without the stock player ([3e79af5](https://github.com/ItayKarp/DuckOS/commit/3e79af529ed4415a0a56338e32bd4c735d68c6aa))
* Software Update in Settings, with a way back to the version before ([c042445](https://github.com/ItayKarp/DuckOS/commit/c04244546b9a752cd25e0e50e583ea0c096a2ac7))
* **ui:** A power menu on the held power button, with Power Off and Restart ([3e79af5](https://github.com/ItayKarp/DuckOS/commit/3e79af529ed4415a0a56338e32bd4c735d68c6aa))
* **ui:** The battery shows a bolt while it charges, in the colours of iOS ([03761e0](https://github.com/ItayKarp/DuckOS/commit/03761e0049b30dd8f22420a7c8fdf2bebc87e0be))
* **ui:** The screen dims and goes off by itself, after a time set in Settings ([3e79af5](https://github.com/ItayKarp/DuckOS/commit/3e79af529ed4415a0a56338e32bd4c735d68c6aa))
* **ui:** The song can stay on a screen that went off by itself ([c042445](https://github.com/ItayKarp/DuckOS/commit/c04244546b9a752cd25e0e50e583ea0c096a2ac7))


### Fixed

* A battery that is not charging is no longer shown as charging ([03761e0](https://github.com/ItayKarp/DuckOS/commit/03761e0049b30dd8f22420a7c8fdf2bebc87e0be))
* **ui:** A short swipe to the right goes back, and no longer presses the song under it ([03761e0](https://github.com/ItayKarp/DuckOS/commit/03761e0049b30dd8f22420a7c8fdf2bebc87e0be))
* **ui:** The battery's green while it charges is softer ([ca2bd7a](https://github.com/ItayKarp/DuckOS/commit/ca2bd7a70391d6391866632a2ae6b93bf1060a09))
* **ui:** The pull-down panel no longer opens by itself after the screen was off ([03761e0](https://github.com/ItayKarp/DuckOS/commit/03761e0049b30dd8f22420a7c8fdf2bebc87e0be))

## [0.3.0](https://github.com/ItayKarp/DuckOS/compare/v0.2.0...v0.3.0) (2026-12-19)


### New

* **ui:** A clock, with date, time and time zone in Settings ([7b0709b](https://github.com/ItayKarp/DuckOS/commit/7b0709b75cc16c435e8b508ba47f9fdeb2bf08d6))
* **ui:** Long song names scroll in their own space ([5d1072c](https://github.com/ItayKarp/DuckOS/commit/5d1072ca1e2f91359f3b67cfb9bd11c2d3f260df))
* **ui:** One button for shuffle, loop and loop one ([5d1072c](https://github.com/ItayKarp/DuckOS/commit/5d1072ca1e2f91359f3b67cfb9bd11c2d3f260df))
* **ui:** Round buttons, brightness and volume on the pull-down panel ([c4e05ab](https://github.com/ItayKarp/DuckOS/commit/c4e05ab895deebd0547a35ddcacf8008fc9442f8))
* **ui:** The build number in Settings ([41619e6](https://github.com/ItayKarp/DuckOS/commit/41619e6ef35a09ad2faf4c34e532e91c0c199b90))
* **ui:** The panel's buttons are squares with round corners ([ff6f11c](https://github.com/ItayKarp/DuckOS/commit/ff6f11c9cb6babb4084968e8e13f0fb87cdc0f3c))
* Wi-Fi, a first-time setup, and Wi-Fi on the pull-down panel ([ea49b00](https://github.com/ItayKarp/DuckOS/commit/ea49b00b071417c3240b36646327d18b031a73e3))


### Fixed

* **audio:** Music plays on through a long volume hold ([78e8cca](https://github.com/ItayKarp/DuckOS/commit/78e8cca25f6b6bbc95df4c234ada2a45b341fd3a))
* **audio:** The last song of a list can be played again ([78e8cca](https://github.com/ItayKarp/DuckOS/commit/78e8cca25f6b6bbc95df4c234ada2a45b341fd3a))
* **ui:** The Bluetooth and Wi-Fi switches answer at once ([132878a](https://github.com/ItayKarp/DuckOS/commit/132878a59de12a782ade9f7fdd6e68b2af04d326))
* **ui:** The power button turns the screen off, light and all ([eef535c](https://github.com/ItayKarp/DuckOS/commit/eef535ccc2993534e249b23ee0182f2508df3065))
* Wi-Fi reaches the internet again after it was off ([04970ad](https://github.com/ItayKarp/DuckOS/commit/04970adeba71b3a91406e5395e1079ae410a55c9))
* Wi-Fi that was just switched off comes back on without a wait ([305010d](https://github.com/ItayKarp/DuckOS/commit/305010df447d6003dbb5e7c736103d4d6504243c))


### Faster

* **ui:** Lists and slides move at 60 pictures a second ([f367878](https://github.com/ItayKarp/DuckOS/commit/f367878f31f819a4bfcafe3742369d7a6fce2109))
* **ui:** Screens open without a catch ([2e65993](https://github.com/ItayKarp/DuckOS/commit/2e6599315a166df4386e03bd6bc06cdce2803e30))

## [0.2.0](https://github.com/ItayKarp/DuckOS/compare/v0.1.0...v0.2.0) (2026-12-19)


### New

* **bt:** One Bluetooth page for Settings and the panel, with known devices and forget ([698c810](https://github.com/ItayKarp/DuckOS/commit/698c8103344cfddad41631632666ca3981533939))
* **os:** Every build says which one it is, and a release comes with DACOS for the player ([37816a4](https://github.com/ItayKarp/DuckOS/commit/37816a4cdee9e63a91076a5b2b47efb880089a36))
* **ui:** A glass look, a panel that follows the finger, and Now Playing's controls as blocks ([4e39146](https://github.com/ItayKarp/DuckOS/commit/4e39146805c6d615c89b72c06b378895465dc3a0))
* **ui:** Album covers in the lists, the mini player and Now Playing ([a48c611](https://github.com/ItayKarp/DuckOS/commit/a48c611058f7ce08083c69b29ac3022c622e3c94))
* versions and a release workflow ([99de701](https://github.com/ItayKarp/DuckOS/commit/99de7010453be4cf7b92a8e870d7e3fba506f3fa))


### Fixed

* **audio:** Bluetooth sound that does not answer no longer holds up quitting and skipping ([20b08dc](https://github.com/ItayKarp/DuckOS/commit/20b08dcf402b4a876a4e212e279f9c8163ba3afe))
* **rec:** One artist no longer fills a mix, and mixes of one or two songs are gone ([31ac44c](https://github.com/ItayKarp/DuckOS/commit/31ac44c2daa09b3ead8522cebe99170c786b53b7))


### Faster

* **ui:** A held volume key speeds up much sooner, and a tap is still one step ([698c810](https://github.com/ItayKarp/DuckOS/commit/698c8103344cfddad41631632666ca3981533939))
