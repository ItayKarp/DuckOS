# Updates over Wi-Fi

**A plan, written 2026-12-20. Nothing of it is built.** The owner's wish: when Wi-Fi is on and connected, DACOS looks for a newer version, says so, and installs it, with nothing plugged in, reliably.

## 1. What is updated

DACOS is one program of about 12 MB on the memory card, started by a script beside it ([start-from-card-plan.md](start-from-card-plan.md)). **An update replaces that program and starts it again.** It writes nothing to the player's own memory, so it cannot damage the stock system, and a card that has gone wrong can be mended on a computer.

Not part of this: the system underneath (the kernel, the stock files, the lines that start DACOS). Changing those is a flash, and stays a step the owner says yes to by name.

It is worth having only once DACOS starts by itself, so it goes on the player after steps B and D of the other plan. It can be built before.

## 2. What the owner sees

1. Wi-Fi connects. If it has not looked for a day, DACOS looks.
2. There is a newer version: a short message, **once for each version**, and a dot on Settings until it is installed. Never over a song's controls, and the screen does not turn on for it.
3. Settings > Software Update: the version, what is new, and **Download and Install**.
4. It downloads while the music plays, with a bar. Leaving the page does not stop it.
5. **Restart DACOS** or **Later**. The player itself does not restart; the song and the place in it come back, paused.
6. The first time in the new version: "DACOS is now 0.4.0". If it did not work: "0.4.0 did not start. You are back on 0.3.0."

Also on that page: "Look for updates by itself" (on), "Look now", and "Go back to 0.3.0" while the version before is there.

Nothing is ever installed unasked. A new version exists only after the owner merges the release pull request, as today ([versioning.md](versioning.md) §4).

## 3. Where the files come from

Each release gets three files under names that do not change:

| File | What it is |
|---|---|
| `dacos-update.txt` | Version, size, SHA-256 of the program, the oldest start script it works with, what is new |
| `dacos-update.sig` | The signature of that text |
| `dacos-tempotec-v1` | The program |

GitHub gives the newest release's files a fixed address, `https://github.com/ItayKarp/DuckOS/releases/latest/download/<name>`, and leaves drafts and pre-releases out of "latest". A public repository needs no key for it.

DuckOS is private today and **will be public** (the owner, 2026-12-20: "itll just be public, i won't hide it"). Until then that address answers "not found", so updates over Wi-Fi begin to work on the day it becomes public; everything before that is tested against a server on the Mac. An endpoint of the owner's was considered for the private time, and is not needed.

## 4. Why a wrong file is not installed

- **Signed.** The release workflow signs `dacos-update.txt` with a secret key (Ed25519). The matching public key is inside DACOS. The text holds the program's SHA-256, so one signature covers both. A file with no signature, or a wrong one, is deleted and the page says the update could not be checked.
- **The owner makes the key** and puts it into GitHub's secrets. It is never in the repository, in a log, or shown to an assistant.
- **Two public keys are built in:** the one in use, and a spare whose secret half stays offline with the owner. If the first is lost or leaks, the spare signs the version that replaces it. With both gone, a new DACOS has to be copied to the card by hand.
- **Only newer.** The same or an older version is never offered, even correctly signed.
- **A secure connection** as well (TLS, certificates checked), so nobody on the network sees or changes what is fetched. Certificates need the right date, so DACOS looks only after the clock was set.

What this does not cover: someone who takes over the owner's GitHub account can release a version. Signing on the Mac by hand would cover that, at the price of a step for every release.

## 5. Why a broken one does not stay

All in `.dacos/` on the card:

| File | |
|---|---|
| `dacos` | The version in use |
| `dacos-before` | The one before, kept until the next update |
| `dacos-new.part`, `dacos-new` | Being downloaded; complete and checked |
| `trial` | The version in `dacos` has not yet shown that it works |

1. **Download** to `dacos-new.part`. Cut off, it goes on from where it was. Complete, it is written out, **read back from the card**, compared with the signed SHA-256, and only then renamed to `dacos-new`. Until here the version in use has not been touched.
2. **Restart DACOS.** The place in the song is kept, the listening log and the settings are copied to `.dacos/before/`, and DACOS ends with a code of its own (11).
3. **`start.sh` changes over.** It runs `dacos-new version`, which must answer with the expected number. Then `trial` is written, `dacos` becomes `dacos-before`, and `dacos-new` becomes `dacos`. If the power goes between two of these, there is always a whole program under one of the names, and `start.sh` finishes or undoes the change at the next start.
4. **The trial.** The new version removes `trial` when it has drawn Home, read the library, found the sound device and run for 60 s.
5. **Going back.** If it ends by itself before that, `start.sh` puts `dacos-before` back at once. If it hangs, the owner holds Power until the player is off; at the next start `trial` is still there, and it goes back. Turned off from the menu during the trial, it is simply tried again.
6. A version that was taken back is not offered again. The next one is.

If both versions fail, the rule there is already applies: the stock player starts.

`start.sh` is the safety net, so an update changes it only after the trial has passed, and keeps the old one. A spoilt one ends in the stock player (tested for the hook, 2026-12-20).

**What going back cannot notice:** a version that runs but sounds wrong, or has a button that does nothing. That is what "Go back" is for, and why a version is tried on the owner's player before it is released.

**What is kept on the card has to fit both ways.** A version must be able to read what the next one wrote, or going back would lose something. The listening log is made for that already (readers skip fields they do not know). A release that cannot hold to it is marked `!` ([versioning.md](versioning.md) §2), and its page says there is no way back before it is installed.

## 6. When it does not begin

| | |
|---|---|
| Battery below 30% and no cable | Asks for the cable |
| Less than 50 MB free on the card | Says so |
| The clock was never set | Waits for the time server |
| Last looked less than a day ago | Waits, unless "Look now" |
| No answer | Nothing is shown; once more after an hour. Only "Look now" shows the error. |

## 7. Privacy

No number of the player, no listening history and no version is sent; the request says "DACOS" and asks for a file. GitHub sees the internet address it came from, as any website does. This is the first thing DACOS fetches by itself besides the time, so it has a switch.

## 8. What was tried for this plan

A throwaway program on the Mac (2026-12-20), with the libraries `ureq`, `rustls` and `ring`:

| Question | Answer |
|---|---|
| Is there something in the stock system to use? | Yes, as a second choice: `libcurl` 7.68.0 and OpenSSL 1.1.1f (March 2020) are there, with an empty folder of certificates. Old, no longer looked after, and tied to the stock system; DACOS would bring the certificates itself. BusyBox's `wget` is there too. |
| Does it build for the player? | **Yes**, with `ring`'s C parts compiled by `zig`. The linker script needs one more line: it must drop `--target=`. |
| What does it add to the program? | 1.4 MB (437,804 bytes without, 1,895,196 with) |
| Memory while fetching | 12.4 MB at most on the Mac, against 1.9 MB doing nothing. **Not measured on the player**, where about 28 MB were free with DACOS alone |
| Does it run on the player? | **Not tried.** `ring` knows this kind of processor, but its makers do not test on it. |

The last line is the one real risk, so it is tried first (step 1). If it fails, the stock `libcurl` can make the connection, and the signature is checked with another library. The signature is what makes a file trusted, so an old library for the connection would be a lesser loss.

## 9. Steps

| | What | Where | Goes on when |
|---|---|---|---|
| 1 | The throwaway program on the player: one secure download, its memory and speed, and the signature check, with music playing | Player, beside a run; nothing installed | It works, and the music does not stutter |
| 2 | The change-over, the trial and going back, in `start.sh` | Mac | The tests of §10 pass |
| 3 | Looking, downloading and checking (`dacos-net`), against a server on the Mac | Mac | The same |
| 4 | The page, the message and the dot | Mac; pictures for the owner | The owner likes the look |
| 5 | The three files and the signature in the release workflow | GitHub | The owner has made the two keys |
| 6 | A real update on the player, then one broken on purpose | Player, once it starts by itself and DuckOS is public | The first installs, the second goes back |

Step 1 comes first because it alone could change the plan. Steps 2 to 4 need nothing of the owner's but a look at the page.

## 10. Tests

- Cut off at every stage of the download and of the change-over: there is always a version that starts.
- Wrong signature, right signature with a changed program, spare key, unknown key, an older version, the same version.
- A card that is full, is pulled out, or gives back other bytes than were written.
- A new version that ends at once, crashes after 10 s, hangs, or says the wrong number.
- Turned off from the menu during the trial; the power cut during the trial.
- The listening log and the settings after an update and after going back.
- The address not there; an answer that never ends.
- Wi-Fi switched off in the middle.

## 11. Before DuckOS becomes public

Found while planning, and the owner's to decide:

- [ ] **A licence.** There is none in the repository. Slint is free in three ways, and its royalty-free licence leaves out embedded devices, so DACOS would use it under **GPLv3**, which means giving DuckOS a licence that fits it. This is a reading of Slint's licence page and not legal advice.
- [ ] **The mail address in the commits.** Nearly all carry the owner's own, and it becomes public with the history. Hiding it means rewriting the history, which is easier before than after.
- [ ] **The old workflow logs** become readable too.
- [x] No vendor firmware and no listening history by name in any commit, and no private keys, GitHub keys or Wi-Fi passwords found by a simple search (2026-12-20). To be done again, and more thoroughly, on the day.

## Sources

[Links to the latest release](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases) · [GitHub's releases API](https://docs.github.com/en/rest/releases/releases) · [ring's build script](https://raw.githubusercontent.com/briansmith/ring/main/mk/cargo.sh) and [its CI](https://raw.githubusercontent.com/briansmith/ring/main/.github/workflows/ci.yml) · [Slint's licences](https://github.com/slint-ui/slint/blob/master/LICENSE.md)
