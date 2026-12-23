# Changelog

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
