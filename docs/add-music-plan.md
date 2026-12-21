# Adding music over Wi-Fi, Telegram first

**Planned 2026-12-21. Of §9, step 1 ran on the player the same day and nothing in it ends the plan; step 2 is built, tested on the Mac and seen on the player.** The owner's wish: a page of integrations from which songs are downloaded straight to the memory card over Wi-Fi, instead of being copied by hand, with Telegram as the first. "it should just allow you to log in, and download songs from one of the chats", "its important tho to download the cover art too", "each person has its own sources which we shouldnt limit", and signing in with a QR code too.

## 1. What it is

A page called **Add Music** with two parts: what is being downloaded, and the sources. A source is a place the listener already gets songs from. DACOS signs in to it as the listener, shows the songs that are there, and puts the chosen ones on the card as if they had been copied from a computer.

DACOS suggests no source, bot or channel, and refuses none. What is in the listener's own account is what is shown.

Not part of this:

- **Services that do not give songs as files** (Spotify, Apple Music, YouTube). Streaming apps stay a non-goal of the [PRD](PRD.md#non-goals).
- **Being a Telegram app.** No messages are shown or sent. A song is asked of a bot on the phone; the player fetches what the bot answered.

## 2. What the listener sees

**Where it is.** A row on Home, "Add Music", between Songs and Settings. Signing out is on the source's own page.

```text
 Add Music                     Telegram                      My Music Bot
 ─────────────────────         ─────────────────────         ─────────────────────
 Downloading                   Pinned                        Download new songs  ○
  Ruins           62%            My Music Bot                Select
  2 waiting                    Chats with music               ▣ Ruins
 Sources                         Saved Messages                 Portico Quartet 31 MB
  Telegram    Signed in          Dana                         ▣ Clipper
                                 Jazz FLAC                      On the player
                               Sign Out                       ▣ Voice of the Past
                                                                Can't be played (OGG)
```

1. **Sign in** (§3), once.
2. **Choose a chat.** Only chats that hold music, the last used first. A chat can be pinned.
3. **Choose songs.** Newest first, each with its small cover, artist and size. A tap downloads one; "Select" marks several. Songs already on the player say so.
4. **They arrive** while the music plays. Leaving the page does not stop it. A finished song is in Artists, Albums and Songs at once, with its cover, and a message says so ("3 songs added"), under the rules the update message has: never over a song's controls, and the screen does not turn on for it.
5. **"Download new songs"**, a switch for each chat, off at first. With it on, what comes into that chat is fetched by itself whenever the player is on Wi-Fi: a song asked of a bot on the phone turns up on the player.

Everything works from the six buttons, as every list does.

## 3. Signing in

| | |
|---|---|
| **QR code** (first) | The player shows it, and the listener scans it in Telegram on the phone: Settings, Devices, Link Desktop Device. It is good for [about 30 seconds](https://core.telegram.org/api/qr-login), so a new one is drawn before the old one ends. |
| **Phone number** (second) | The number, then the code Telegram sends to the listener's other Telegram apps. An app that is not Telegram's own [does not get codes by SMS](https://core.telegram.org/api/auth). |
| **Two-step password** | For accounts that have one, typed on the player's keyboard. Telegram's page on QR codes does not say whether it is asked for after one; the plan is that it is. |

- **The sign-in is kept in the player's own memory** (`/data`, readable by the system only), as the Wi-Fi password is, and never on the card. Whoever has it has the whole account, so it must not travel with a card.
- **Signing out** on the player ends it at Telegram too. A lost player is signed out on the phone, under Devices, where it is called "DACOS". The songs stay.
- **Signed out from elsewhere,** the page says so and offers to sign in again. What was waiting is kept.
- Nothing typed here is in the log of a run, by the rule there is already for the keyboard. Neither are the names of chats, people and songs.

**Why not a bot of the listener's own,** the first idea: Telegram's simple route for bots stops at [20 MB a file](https://core.telegram.org/bots/faq), and 72 of the 105 FLACs on the owner's card are larger. Each listener would also have to make a bot and bring its key to the player. The price of signing in with the account is that the player then holds the key to all of it.

## 4. Finding the songs

- **In one chat:** Telegram [searches a chat for music only](https://core.telegram.org/api/search) (`messages.search` with `inputMessagesFilterMusic`), a page at a time as the list is scrolled. Each answer brings title, artist, length, size, kind and file name.
- **Which chats hold music:** the same search over all chats (`messages.searchGlobal`). Telegram's page names private chats, groups and channels but not chats with bots, so whether those are included is tried first (§9). If not, the list is the listener's chats as they are, and the ones without music are found out when opened.
- **Songs sent as plain files** may not count as music for Telegram. If that is seen in the owner's chats, the search for files is asked as well and sorted by the ending of the name.
- **Protected chats.** Where a chat or a message is marked as protected, Telegram [asks apps to prevent saving](https://core.telegram.org/constructor/message). Those songs are listed as "Protected" and cannot be chosen.
- **What cannot be played is not downloaded.** Today that leaves FLAC, MP3 and WAV. The list comes from `dacos-audio`, so it grows when FR-PB-2 does.

## 5. Downloading

One song at a time, for every source together, by one thread at low priority. Music that plays always goes first.

| File in `.dacos/` | |
|---|---|
| `downloads` | What is waiting, being fetched or failed: the source, the song there, and why it failed |
| `incoming/` | Songs that are not complete yet, and nothing else. The scanner leaves hidden folders out, so half a song is never in the library |
| `added.tsv` | For each song that was added: its path, where it came from, and what the source said of it that its own tags do not (§6) |

1. **Fetch** in pieces of 512 KB at most, never more than one in memory, written past the system's cache as the music is read ([software-architecture.md §6](software-architecture.md#6-processes-and-memory)). Each piece can be [compared with a SHA-256](https://core.telegram.org/api/files) that Telegram gives.
2. **Cut off,** it goes on from the last whole piece, also after a restart. A reference to a file that has run out is asked for again through its message.
3. **Check:** the size is the one that was announced, the tags can be read, and it is the kind of file it says it is.
4. **Give it its place:** `Artists/<album artist>/<album>/<number> - <title>.<ending>`, the layout of [§13.1](software-architecture.md#131-how-the-card-is-laid-out). Names come from strangers, so each part is made safe first: no `/`, no `..`, nothing exFAT refuses, not too long. A name that is taken gets a number; no file is ever written over.
5. **Rename it into place,** after it has been brought onto the card. The power can go at any moment, and there is either a whole song or none.
6. **Add it to the library** without a scan of the card and without a restart.

**Step 6 is built** (2026-12-21, on the Mac and seen on the player). A thread behind the music reads the song's tags, gives it its id, keeps the index and makes the lists anew; the interface swaps them in when nothing moves and no finger is down, and what is on screen stays where it is. Artists and albums keep their numbers while DACOS runs, so open pages, covers and the song that plays are not disturbed. A song whose id cannot be kept on the card is not added. Today's mixes stay as they are for as long as DACOS runs; started again the same day, it builds them anew, as it does whenever the library has changed. Until there are downloads, `dacos add <file>...` tells DACOS of a song that was copied to the card in another way.

**The same song twice.** A song already fetched from the same message, or one with the same title and artist and a length within two seconds, is marked "On the player" before anything is downloaded. It can still be chosen. One that turns out to be the same to the byte is not kept twice. Replacing an MP3 by a better FLAC is not in the first version.

## 6. Covers and missing names

Every added song gets a cover if there is one to be had. The first of these is used:

| | Where from | What is done with it |
|---|---|---|
| 1 | Inside the song's file | Nothing: DACOS reads it there already |
| 2 | The picture already in the album's folder | Nothing |
| 3 | [Telegram's own cover](https://core.telegram.org/api/files), 600 × 600, offered for songs with none inside | Saved as `cover.jpg` in the album's folder |
| 4 | The small picture that came with the song in the chat | The same |

- `cover.jpg` is written only if neither the song nor the folder has a picture. A picture in the folder is used before the ones inside the songs, so a poorer one would push out a better one.
- **A cover inside that DACOS cannot show counts as none.** Progressive JPEGs above about 1180 pixels square are refused for the memory they take; Telegram's 600 × 600 stands in.
- Telegram's page does not say where its covers come from, or what is answered if there is none. It may be the wrong picture now and then. Deleting `cover.jpg` takes it away.
- **A song with no album** is treated as a single: an album by the song's name, in a folder of its own. In one common folder no picture could be told to belong to any of them.
- **A file without a title or artist** takes them from Telegram. The file itself is not changed: what it lacks is written in `added.tsv`, which the scanner reads beside the tags. Tags that are there always win. (Writing into a file of 30 MB is also a risk to the memory there is.)

## 7. Telegram's rules

Read on 2026-12-21; to be read again before a release that has this.

| Rule | What it means here |
|---|---|
| [An app needs its own ID](https://core.telegram.org/api/terms) (`api_id`, `api_hash`), and [one that was published is refused](https://core.telegram.org/method/auth.importBotAuthorization) | **The owner registers DACOS** at my.telegram.org. The ID is put in when the release is built, from GitHub's secrets, and is never in the repository. Without it a build has no Telegram row. It can still be dug out of the program, which nothing prevents; a new one would come with an update. |
| [Sponsored messages](https://core.telegram.org/api/sponsored-messages) have to be shown by apps that give access to channels, and are asked for whenever a channel **or a chat with a bot** is opened. Apps that do not show them are cut off | **A small "Ad" in the status bar of the chat, and nothing else until it is touched;** then the whole text, and its link as a code. The owner decided so on 2026-12-21. This is less than Telegram describes: below the posts of a channel, and in a bar above a chat with a bot, with title and text to be seen at once. Telegram is told of a view only when the text was on the screen. The [terms](https://core.telegram.org/api/terms) (3.3) name channels; the page on ads describes them for chats with bots too, without saying that an app with bots alone must have them. On a breach Telegram writes to the account the ID belongs to, and cuts the ID off if nothing changes in 10 days (4.1, 4.2). That would end Telegram for everybody whose DACOS has this ID. How it finds out is not said. Leaving channels out would do away with what the terms name. |
| [Accounts that sign in with other apps are watched](https://core.telegram.org/api/obtaining_api_id) for abuse such as spam | DACOS sends no messages and joins nothing. It fetches one song at a time and waits as long as Telegram tells it to. |
| Nothing is done in the listener's name without their knowing, and what is read is not hidden | The switch of §2 is off until it is turned on. DACOS shows no messages, so it marks none as read. |
| The name and logo are Telegram's | The row says "Telegram"; no logo is drawn. The sign-in page says that DACOS uses Telegram's interface and is not made by Telegram. |

## 8. How it is built

- **A crate of its own, `dacos-fetch`:** the queue, the checks, the naming and the covers for every source, and one module a source. The interface sees one trait in `dacos-ui-model`, with a made-up source for the simulator and the tests, as Bluetooth, Wi-Fi and updates have.
- **What a source must do:** sign in and out, list places (chats, folders, albums), list songs in one, give the bytes of a song from any point, and give a cover. Sources are part of DACOS and are checked with it. There are no plug-ins.
- **Telegram's protocol** (MTProto) comes from [grammers](https://codeberg.org/Lonami/grammers), written in Rust, looked after, MIT or Apache 2.0. Its lower crates (`grammers-mtproto`, `-crypto`, `-tl-types`) need no async runtime; the ones above them need `tokio`, which DACOS does without. So the lower ones are used, with a small client of our own on one thread: connecting, signing in, moving between Telegram's data centres, searching, fetching. The finished client has no QR sign-in in any case. **Its author says it has not been audited.**
- **It does not hang on the open question of TLS.** MTProto brings its own encryption, so it does not need `ring`, which has not run on the player ([update-plan.md §8](update-plan.md#8-what-was-tried-for-this-plan)). Later sources over HTTPS do.
- **No listening port.** The player only calls out.

**When it does not begin**

| | |
|---|---|
| Wi-Fi is off | The page offers to turn it on. Nothing turns it on by itself. |
| Less free on the card than the song and 64 MB | Says how much is missing |
| Battery below 15% and no cable | Waits, and says so |
| Telegram asks to wait | Waits that long, and says so |
| No answer | Tries again by itself after 1, 5 and 30 minutes; the row says "Waiting for the network" |

## 9. Steps

| | What | Where | Goes on when |
|---|---|---|---|
| 1 | **Done 2026-12-21.** A throwaway program: sign in by QR code, list the songs of the owner's bot chat, fetch one of 30 MB and one cover | Mac, then player beside a run | It works on the player, the music does not stutter, and memory and speed are written down here |
| 2 | A song comes into the library while DACOS runs. **Built 2026-12-21** | Mac | Lists, covers and an open page are right afterwards |
| 3 | The queue, the checks, the naming, `added.tsv` and the covers, with a made-up source. **Built 2026-12-21** | Mac | The tests of §10 pass |
| 4 | The pages: Add Music, signing in, chats, songs. **Built 2026-12-21; the owner likes the look** | Mac; pictures for the owner | The owner likes the look |
| 5 | Telegram behind them. **Built 2026-12-21; 80 songs fetched on the player with the owner's account, without stutters in the music beside them** | Mac, then player | The owner fetches songs from their own bot |
| 6 | "Download new songs", called "Get New Songs". **Done on the player, 2026-12-21** | Mac, then player | A song asked for on the phone turns up by itself |

Step 1 came first because it alone could end the plan. Step 2 is of use even without the rest. On the player it takes 45 to 160 ms a song with the owner's 201 songs and about 1 MB for a moment (2026-12-21), and a song that was added came up in Songs while the owner watched.

**What was settled while building step 6** (2026-12-21, on the Mac against a scripted Telegram)

- Chats are asked every three minutes. A connection that is always there would hear of a song at once, but it would have to be kept alive all day.
- What is new goes by the number of the message. What the listener saw in the open chat when the switch was put on counts as known; without that, Telegram is asked what is there.
- The number is kept only once the queue has the songs. The other way round a power cut would lose them.
- Ended from the phone, the numbers are forgotten and the switches stay: the next to sign in may be somebody else, whose messages have other numbers. Signed out on the player, the switches go too.
- A song that a bot puts into an older message later on is not noticed.

**What was settled while building step 5** (2026-12-21, on the Mac against a scripted Telegram)

- The chats come from three searches (people and bots, groups, channels) and not one: in one search over all chats the owner's bot alone, with 753 songs, would fill every page. Up to 40 of the newest chats that were not in them are looked at one by one, Saved Messages first.
- A song goes by its chat, its message and its file. By chat and message alone, another account's song could pass for one that is on the player.
- What Telegram says of a file is good for some hours, so it is asked for again when the song's turn comes.
- The picture in the lists is the one of 40 pixels inside the message. Nothing is fetched for it.
- The sign-in is in `/usr/data/dacos`. The data folder of DACOS is on the card and was never an option.
- Signed out with no network, the keys are kept apart until Telegram has been told, and then deleted.
- One word of Telegram's that the key is unknown does not sign out; the same on a second connection does.
- Of Telegram's [rules for ads](https://core.telegram.org/api/sponsored-messages), three are not kept: the text is not there before the mark is touched, one cannot be reported, and who is behind it is not shown (§7).
- The songs' files are not compared with Telegram's SHA-256: every message is checked by the protocol already.
- Decrypting took half of the processor time of a download. The library is made for any computer; a copy of its encryption part in `vendor/grammers-crypto` decrypts by tables, in 79 ms for a megabyte and not 284. Its `DACOS.md` says why that is safe here.
- One connection and two pieces on their way. A second connection was tried: Telegram closes one of the two, and the whole is slower.

**What was settled while building step 4** (2026-12-21, on the Mac with a made-up source)

- The sketch of §2 had headings. A row is 54 pixels high and the screen shows less than five, so they are left out.
- In a chat the first two rows are "Select Songs" and "Options". Pinning and "Get New Songs" ("Download new songs" until now, too long for a row with a switch) are in Options, which holding a finger on a chat opens too.
- While songs are marked, a button at the bottom downloads them, in the mini player's place, however far down the list is. The row at the top does the same for the six buttons.
- A song that is on the player is not fetched at a tap; marked, it is.
- The size comes before the artist, or it would be what is cut off.
- After a code was scanned the chats come by themselves. If the account has a password, the keyboard for it comes instead. It can type only what is on a Wi-Fi keyboard: no Hebrew, and no other letters with marks.
- The link in a code opens the account, so it is hidden from anything that is logged.
- The message goes "3 Songs Added" once nothing is left to come, and leads to Songs.
- These pages and the queue of step 3 met in step 5.

**What was settled while building step 3** (2026-12-21)

- After a restart it goes on one piece before the last whole one: the end of a file may have a length and not yet its bytes.
- What is known of a song is written to `added.tsv` before the song gets its place, not after. A power cut between the two leaves a line for no song, which does no harm; the other way round it would leave a song with no name.
- If the source does not answer for a cover twice running, the song comes without one.
- After no room, a fault of the card, a song that is gone or protected, or a file that is not what was said, the song waits for the listener. After no answer, a request to wait or a sign-out it goes on by itself, and nothing else from that source is tried meanwhile.
- With the card pulled out, nothing is written where it was: that is the player's own memory. The queue takes `.dacos` as the sign that the card is there, and never makes it.
- `.dacos/incoming` is cleared of whatever belongs to no song in the queue.
- Kinds of file: FLAC, MP3 and WAV, what DACOS plays. Others are refused before anything is fetched.
- What the pages need of a source (signing in, chats, lists of songs) is left to step 4, with the pages that use it.
- The tests of §10 pass, but for those that need the pages or Telegram: signing in, a wrong password, a code that runs out. That no name is in the log was checked by reading what is logged, not by a test.

**What step 1 answered** (2026-12-21, on the player, beside DACOS, signed in as the owner by one scan)

- **The lower part of grammers (0.12) runs on this processor.** Only its upper crates use 64-bit atomics. Connecting with a new key takes 2.5 s, 0.9 s of it the processor's.
- **Memory:** 2.6 MB signed in, 4.5 MB at most while fetching; 24.9 MB were still free with music going to the AirPods.
- **Speed:** a FLAC of 21 MB came in 23.4 s, or 17.8 s with two pieces on the way; one of 32 MB at priority 15 beside music in 44.6 and 36.6 s. Writing and `fsync` after every piece is 1.5 to 2.5 s of that. **It costs the processor:** 10 s for 21 MB, about half of it for as long as it lasts, most likely Telegram's encryption (AES in software, a block at a time) and its SHA-256. Worth making lighter in step 5.
- **Music beside it:** 81 s of fetching while a song played to the AirPods. No fault in DACOS's log, whose own share of the processor stayed where it was (13 to 16%). The owner, asked whether it played without stutters: "Yes, no stutters".
- **Chats with bots are in the search over all chats:** the owner's bot was found by it, with all of its 753 songs, and none of the 6 bots among the newest 100 chats was missed. The first 500 songs were looked at in 0.7 s, and the newest 30 of a chat listed in 0.1 s. So the list of chats can be made from that search.
- **All of those 30 were sent as music, with title, artist and a small picture**, and were FLAC. No plain files in that chat.
- **The song was whole:** its first 4 MB were compared with Telegram's SHA-256, and all of it was decoded. It was filed by its tags and taken into the library while music played, in 166 ms.
- **The cover** of 1200 × 1200 was inside the file. For such a song Telegram's own cover is answered with `WEBFILE_NOT_AVAILABLE`; the small picture was 300 × 300. A song with no cover inside has not been tried.
- **The account is at one data centre, the files at another, the covers at a third perhaps.** Each needs a key of its own once, 2.5 s, and is kept.
- **Wi-Fi went away** two minutes after the last fetch: the router's network was lost, back for half a minute, lost again and not heard for some minutes, while the owner's Mac stayed on it. Most likely it was too far away: back on it, the player heard the router at only -91 dBm. The program noticed only after 60 s without an answer, so the real one has to look at the connection itself and try again (§8). Signed out from the player afterwards, and the key deleted.
- Not tried: a two-step password, as the owner's account asked for none; a protected chat; a download that is cut off.

For the building: the player's glibc (2.22) has no `getrandom`, which the library's random numbers want, so the call to the kernel is made by us. The library asks for new salts first on every connection, and takes no request until that is answered. The test program is kept in `data/telegram-spike`, outside the repository.

## 10. Tests

On the Mac, against a made-up source and a scripted Telegram:

- Cut off after every piece and every step up to the rename: a whole song or none, and it goes on.
- A card that is full, or pulled out. Wi-Fi switched off in the middle.
- Names with `/`, `..`, 300 letters, Hebrew, or nothing in them. Two songs that want the same name.
- A file that is shorter than announced, of another kind than its name says, or with broken tags.
- Each of the four covers, none, one that is too large to show, and a better one that must not be pushed out.
- The same song from two chats; one that was on the card already.
- A song added while its album, its artist or Songs is open, and while it plays.
- Signed out from the phone in the middle of a download. A QR code that runs out. A wrong password.
- Nothing typed, and no name of a chat or song, in the log.

## 11. Other sources, later

In this order, each through the same queue. None is planned in detail, and none was looked into yet.

| | Source | Why |
|---|---|---|
| 2 | A phone or computer on the same Wi-Fi, through its browser | Needs no account. It would open a port, which DACOS does not do ([§18](software-architecture.md#18-security-and-privacy)); only while its page is open, if the owner wants it |
| 3 | The listener's own music server (Navidrome, Jellyfin) | For large collections |
| 4 | Podcasts and free music archives | Plain downloads |
| 5 | Google Drive, Dropbox | Signing in is more work |

## 12. For the owner to decide

- [x] Register DACOS at my.telegram.org. Each phone number can have [one ID](https://core.telegram.org/api/obtaining_api_id). Done 2026-12-21: the owner had one from before, and it is used. It is kept on the owner's Mac, outside the repository, and `os/with-telegram.sh` builds with it; in GitHub's secrets since the same day, for releases.
- [x] Sponsored messages: a small mark in the status bar (the owner, 2026-12-21: "a small logo in the top bar and thats it"). What may come of it is in §7.
- [ ] Whether channels are left out before a release, so that DACOS keeps to Telegram's terms. Bots, people and groups would stay.
- [x] Whether "Download new songs" may also run with the screen off and no cable: yes, down to 15% (put to the owner as a suggestion, who said "Yes, build it", 2026-12-21). A look at one chat takes less than 10 ms of the processor (measured on the player, 2026-12-21); its cost in battery, on 27 minutes without a cable, is too small to tell from the noise: at most about 1.5% of what the player uses at rest.

## Sources

Telegram: [searching](https://core.telegram.org/api/search) · [files and covers](https://core.telegram.org/api/files) · [QR sign-in](https://core.telegram.org/api/qr-login) · [signing in](https://core.telegram.org/api/auth) · [terms for apps](https://core.telegram.org/api/terms) · [getting an ID](https://core.telegram.org/api/obtaining_api_id) · [sponsored messages](https://core.telegram.org/api/sponsored-messages) · [protected messages](https://core.telegram.org/constructor/message) · [limits for bots](https://core.telegram.org/bots/faq). Library: [grammers](https://codeberg.org/Lonami/grammers).
