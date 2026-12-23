# DACOS: versions and releases

What the numbers mean, how a commit is written so that the right number moves, and how a release is made. The machinery is [release-please](https://github.com/googleapis/release-please); its settings are `release-please-config.json` and `.release-please-manifest.json` at the top of the repository, and the workflow is `.github/workflows/release.yml`. The text of the release notes is made by `.github/notes.py` (§3).

## 1. Why not plain semantic versioning

Semantic versioning counts changes to a contract with other programs: a major number for a change that breaks them. DACOS has no such contract. Nothing depends on its crates, none are published, and its only user is the person holding the player.

The shape is kept, three numbers, because Cargo wants it and release-please works in it. The meaning is DACOS's own: each number answers a question the owner would ask before putting a new build on the player.

## 2. What the numbers mean

`MILESTONE.FEATURE.FIX+BUILD`, for example `0.2.0+23`: milestone 0, its second feature release, no fixes since, 23 commits later.

| Part | It goes up when | Who decides |
|---|---|---|
| **Milestone** | A checklist is finished, and the owner says so | The owner, by hand (§5) |
| **Feature** | A release has something the owner can newly see, hear or do | Any `feat` commit since the last release |
| **Fix** | A release only makes what was there work better: a fault gone, something faster | `fix` and `perf` commits, with no `feat` |
| **Build** | Any commit; it starts again at each release | Counted when DACOS is built |

The first three move **once for each release**, not once for each commit: ten features released together raise the feature number by one. After 0.9.0 comes 0.10.0; nothing turns into 1.0 by counting.

### Milestones

Each is a list of questions with a yes or a no. No commit raises it.

**0: trying it out.** DACOS is started by hand from a computer, beside the stock player.

**1.0: the everyday player.** All of these are true (set with the owner on 2026-12-19):

- [ ] it starts by itself when the player is turned on;
- [x] you can move around inside a song (2026-12-21, tried by the owner on the player);
- [ ] the screen turns off and wakes properly;
- [ ] music and Bluetooth survive a full day without a restart;
- [ ] the owner has used it for a week without going back to the stock player.

**2.0: the player's own system.** DACOS has replaced the stock software completely (Stage 5 of the roadmap). Its list is written when 1.0 is out.

### Builds

| It says | It is |
|---|---|
| `0.2.0` | The release itself |
| `0.2.0+23` | 23 commits after it |
| `0.2.0+23.edited` | That, with changes to the code not committed |
| `0.2.0+unknown` | Built without the repository's history |

`dacos version` prints it with the commit it was made from, and so does the first line of every `dacos run` log: `dacos 0.2.0+23 (31ac44c)`. On the player it stands in Settings, beside "About", without the commit. The count is made by `crates/dacos/build.rs`, from the commit that last changed `.release-please-manifest.json`, which is the last release. It is in no file and on GitHub only in the name of a build made by hand.

### A change that asks something of the owner

The nearest thing DACOS has to a "breaking change" is one after which **the owner has to do something, or loses something**:

- what DACOS keeps on the card in `.dacos/` (the listening log, the library index, the day's mixes) is no longer read by the new build, or is rebuilt from nothing;
- a setting or a pairing is lost;
- the way DACOS is put on the player or started has changed;
- the stock system is touched in a new way.

Such a commit is marked with `!` (§3). While the milestone is 0 it raises the **feature** number, and the release notes list it first, under "BREAKING CHANGES", with what the owner has to do. From 1.0 on, release-please would raise the milestone for it, which is not wanted: the workflow then turns red (`.github/milestone.sh`), and a commit with `Release-As:` and the right number (§5) puts it straight. It cannot stop the pull request from being merged, so look before merging.

A moved button, a new gesture or a changed look is not this. It is a `feat` or a `fix`.

## 3. How a commit is written

A first line of the form

```
type(scope): What changed, as a sentence
```

then an empty line and a full description. There are no attribution lines.

| Type | For | Moves | In the release notes |
|---|---|---|---|
| `feat` | Something the owner can newly see, hear or do | Feature | New |
| `fix` | A fault put right | Fix | Fixed |
| `perf` | The same thing, faster or lighter | Fix | Faster |
| `docs` | The documents only | nothing | not shown |
| `test` | Tests only | nothing | not shown |
| `refactor` | Code moved about, nothing changed for the owner | nothing | not shown |
| `build`, `ci`, `chore` | The build, the workflows, housekeeping | nothing | not shown |

- **Scope** says where, and sorts the change into an area of the release notes: `add-music`, `search`, `mixes`, `rec`, `daily`, `library`, `events`, `ui`, `audio`, `bt`, `wifi`, `os`, `sim`, `sync`. Without one it comes under "Everything else". The areas, their names and their order are in `.github/notes.json`.
- **The description** is there in every commit, whatever its type (the owner, 2026-12-23). For `feat`, `fix` and `perf` it is printed in the release notes, so it is written for the owner: what they can do now and how, or what was wrong and how it is now, with points (`- `) for the details.
- **Pictures** are there for every `feat` (the owner, 2026-12-23: "on any release, we must add images to show the new features"), each on a line `Picture: search_best.png | Finds while you type`, the file and what is on it. A bare name is one of the screens the interface's tests keep in `crates/dacos-ui/tests/golden/`, with an invented library; a path from the top of the repository works too. One picture stands with its point in the list; two or three make the change a highlight at the top, so they are for the big ones. If there is no screen of it yet, make one in a test. A `feat` with nothing to be seen says why instead: `No picture: it can only be heard`. **The repository is public:** never a photo or a screen with the owner's own music, chats or name.
- **`Internal:`** at the start of a line ends what is printed. After it comes what only a developer needs: how it was built, tests, what is not known yet.
- **`!` after the type or scope** (`feat(events)!: ...`) marks a change that asks something of the owner. The body then has a line starting `BREAKING CHANGE: ` that says what they have to do.
- **A commit that does several things** has the others under the first, each after an empty line, with a title written the same way (`fix(ui): ...`) and a description of its own. Each has its own place in the release notes.
- A commit whose first line is not in this form is left out of the release notes and moves no number. That is how every commit before versioning began is treated.

An example:

```
feat(bt): One Bluetooth page for Settings and the panel

Settings and the pull-down panel open the same page. It lists the devices
you have used, and a held one can be forgotten.

- What is worth knowing about it, one point a line.

Picture: 25_known_devices.png | The devices you have used

Internal: how it was built, tests, what is not known yet.

perf(ui): A held volume key speeds up sooner

It takes half a second now. A tap is still one step.
```

### What the notes look like

First "Highlights", the changes with two or three pictures, each with its whole description. Then the rest as short points, with their picture if they have one: "Also new", "Fixed" and "Faster" (the `changelog-sections` of `release-please-config.json`), sorted by area. What asks something of the owner comes before all of it.

release-please itself lists only the titles, and has no setting for more. After each of its runs the workflow puts the rest in with `.github/notes.py`: into `CHANGELOG.md` on the branch of the release pull request, and into the text of the pull request, which release-please publishes as the release's when it is merged. A pull request holds 65,536 characters; if the notes are longer, each description there is cut to its first paragraph, and the changelog keeps all of it.

A commit without a description turns the workflow red, and so does a `feat` since the last release that has neither a picture nor a reason; the second stays red until it is put right. A pushed message cannot be changed, so what it should have said goes into `.github/release-notes/<commit>.md`, which is read in its place.

The status tracker is updated in the same commit as the change it describes, as before; that does not make the commit a `docs` one.

## 4. How a release is made

1. Commits land on `main`.
2. The workflow keeps one pull request open, "chore(main): release X.Y.Z", holding the next number, the notes in `CHANGELOG.md`, and the number written into `Cargo.toml`, `Cargo.lock` and the tracker's header. It is brought up to date after every push.
3. **Merging that pull request is the release.** The workflow then tags the commit `vX.Y.Z` and publishes the notes as a GitHub release.

Nothing is released until the pull request is merged, so a release is always the owner's decision. Leaving it open collects more changes into the same release.

`dacos version` prints the number a build was made from, and `dacos run` writes it as the first line of its log.

### When

**When the owner merges the pull request themselves, and not before.** It stays open for as long as they like and collects every change pushed meanwhile. Whoever works on DACOS does not merge it and does not suggest it, however well a test on the player went. (The owner, 2026-12-19: "releases just wait until i manually merge them". Until then the rule was to offer a release after every approved build, which made too many.)

The number does not count the changes. It is worked out from the last release by the largest change since: only fixes after 0.2.0 make 0.2.1, one or twenty of them; a feature among them makes 0.3.0, and ten features make 0.3.0 too. What goes up with every commit is the build's own number (`0.2.0+23`).

### The download

Once a release is made, GitHub builds DACOS for the player (`.github/workflows/player.yml`, the same `os/build-mips.sh` as on the Mac) and adds two files to it: `dacos-0.2.0-tempotec-v1`, the program, and its checksum. The build is started on an imitation of the player's processor and must say the version of the release; that it draws and plays is only known from the player.

- It is the program and not an installer: it is copied to the card and started from a computer, until DACOS starts by itself (1.0).
- If the build fails, the release stays, without a download. Run "Player build" by hand under Actions with the release's tag to add it.
- Run without a tag it builds any branch and keeps the program for two weeks.

## 5. Choosing a number by hand

To make the next release a given number, whatever the commits say, put this line at the end of a commit's body:

```
Release-As: 1.0.0
```

That is how a milestone begins: the owner says "this is 1.0", the line is committed, and the release pull request changes to that number.

## 6. What the workflow needs on GitHub

The workflow works in one of two ways, and picks by whether the variable `RELEASE_APP_CLIENT_ID` is set.

**As a GitHub App (the way meant).** The release pull request and the release are made by an app of the owner's. What an app does starts other workflows, so a workflow that tests pull requests would run on the release pull request, and one that builds on a release would run on the release.

| On GitHub | Value |
|---|---|
| The app's repository permissions | Contents: read and write. Pull requests: read and write. Issues: read and write (for the labels release-please puts on its pull request). Metadata: read (always on) |
| The app's webhook | Off. No events |
| Where the app is installed | This repository only |
| Repository variable `RELEASE_APP_CLIENT_ID` | The app's client ID (it starts `Iv`) |
| Repository secret `RELEASE_APP_PRIVATE_KEY` | The whole of a private key file generated for the app |

**With the workflow's own token**, while the app is not set up. It needs one setting of the repository: Settings, Actions, General, "Allow GitHub Actions to create and approve pull requests". Nothing it makes starts another workflow.

## 7. How the settings fit the workspace

The version is written once, in the top `Cargo.toml` under `[workspace.package]`, and every crate takes it from there. release-please's own Rust mode cannot write that (it wants a `[package]` at the top, and fails on `version.workspace = true`), so the settings use its plain mode and name the places to write:

- `Cargo.toml`: `workspace.package.version`;
- `Cargo.lock`: the entry of each crate of the workspace, one line of settings a crate. **A new crate needs a line added**; the test `every_crate_of_the_workspace_is_in_the_release_settings` fails until it has one;
- `docs/PRD-status.md`: the line of the header marked `x-release-please-version`.

release-please says nothing when a place it was told to write is not found. The first release pull request is the check: it must change all eleven entries of `Cargo.lock`.
