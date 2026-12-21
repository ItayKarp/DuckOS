# Adding music over Wi-Fi, Telegram first

**Planned 2026-12-21. Nothing is built.** The owner's wish: a page of integrations from which songs are downloaded straight to the memory card over Wi-Fi, instead of being copied by hand, with Telegram as the first. "it should just allow you to log in, and download songs from one of the chats", "its important tho to download the cover art too", "each person has its own sources which we shouldnt limit", and signing in with a QR code too.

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

**Step 6 is new work.** The library is read once, when DACOS starts, and everything is built from that. A new song has to come into the index, the lists and the covers while the listener is in them. Track ids stay as they are, but the numbers of albums change when the library does, so a page that is open has to find its album again. Today's mixes stay as they are until tomorrow. A song copied to the card in any other way will profit from this too.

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
| [Sponsored messages](https://core.telegram.org/api/sponsored-messages) have to be shown by apps that give access to channels, and are asked for whenever a channel **or a chat with a bot** is opened. Apps that do not show them are cut off | They are shown: marked "Ad", above the songs of a bot and below those of a channel. A link cannot be opened on the player, so touching one shows it as a QR code. Whether a list of songs counts as opening the chat is not said there; taking it as yes is the safe reading. |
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
| 1 | A throwaway program: sign in by QR code, list the songs of the owner's bot chat, fetch one of 30 MB and one cover | Mac, then player beside a run | It works on the player, the music does not stutter, and memory and speed are written down here |
| 2 | A song comes into the library while DACOS runs | Mac | Lists, covers and an open page are right afterwards |
| 3 | The queue, the checks, the naming, `added.tsv` and the covers, with a made-up source | Mac | The tests of §10 pass |
| 4 | The pages: Add Music, signing in, chats, songs | Mac; pictures for the owner | The owner likes the look |
| 5 | Telegram behind them, with sponsored messages | Mac, then player | The owner fetches songs from their own bot |
| 6 | "Download new songs" | Mac, then player | A song asked for on the phone turns up by itself |

Step 1 comes first because it alone could end the plan. It needs two things of the owner: the ID from my.telegram.org, and the scan of the QR code. Step 2 is of use even without the rest.

**What step 1 has to answer**

- Does the lower part of grammers run on this processor? It has no 64-bit atomics, and nobody is known to have tried.
- How much memory does it take? With DACOS alone 27.6 MB or more were free over 38 minutes with Wi-Fi joined and music going to AirPods (2026-12-20).
- How fast is it, and does fetching disturb Bluetooth? Both use the one radio.
- Are chats with bots in the search over all chats? Does the two-step password come after a QR code? What is answered when there is no cover?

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

- [ ] Register DACOS at my.telegram.org. Each phone number can have [one ID](https://core.telegram.org/api/obtaining_api_id). Needed for step 1.
- [ ] Sponsored messages are shown for bots and channels alike (§7). The other way is to leave channels out; chats with bots have the same rule.
- [ ] Whether "Download new songs" may also run with the screen off and no cable. Planned as yes; what it costs in battery is to be measured.

## Sources

Telegram: [searching](https://core.telegram.org/api/search) · [files and covers](https://core.telegram.org/api/files) · [QR sign-in](https://core.telegram.org/api/qr-login) · [signing in](https://core.telegram.org/api/auth) · [terms for apps](https://core.telegram.org/api/terms) · [getting an ID](https://core.telegram.org/api/obtaining_api_id) · [sponsored messages](https://core.telegram.org/api/sponsored-messages) · [protected messages](https://core.telegram.org/constructor/message) · [limits for bots](https://core.telegram.org/bots/faq). Library: [grammers](https://codeberg.org/Lonami/grammers).
