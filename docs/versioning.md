# DACOS: versions and releases

What the numbers mean, how a commit is written so that the right number moves, and how a release is made. The machinery is [release-please](https://github.com/googleapis/release-please); its settings are `release-please-config.json` and `.release-please-manifest.json` at the top of the repository, and the workflow is `.github/workflows/release.yml`.

## 1. Why not plain semantic versioning

Semantic versioning counts changes to a contract with other programs: a major number for a change that breaks them. DACOS has no such contract. Nothing depends on its crates, none are published, and its only user is the person holding the player.

The shape is kept, three numbers, because Cargo wants it and release-please works in it. The meaning is DACOS's own: each number answers a question the owner would ask before putting a new build on the player.

## 2. What the three numbers mean

`GENERATION.ABILITY.FIX`, for example `0.4.2`.

| Number | It goes up when | Who decides |
|---|---|---|
| **Generation** | DACOS lives on the player in a new way | The owner, by hand (§5) |
| **Ability** | The owner can see, hear or do something they could not before | Any `feat` commit |
| **Fix** | What was there works better: a fault gone, something faster | Any `fix` or `perf` commit |

### Generations

| Generation | How DACOS lives on the player | Roadmap |
|---|---|---|
| **0** | A guest. One program, started by hand beside the stock system; nothing is installed | Stages 1 and 2 |
| **1** | The player starts into DACOS by itself, from the card; the stock system is still in the flash, untouched | Stage 3 |
| **2** | DACOS is the player's own system image | Stage 5 |

These are the plan as it stands, not a promise. The generation never moves by itself: no kind of commit raises it.

### A change that asks something of the owner

The nearest thing DACOS has to a "breaking change" is one after which **the owner has to do something, or loses something**:

- what DACOS keeps on the card in `.dacos/` (the listening log, the library index, the day's mixes) is no longer read by the new build, or is rebuilt from nothing;
- a setting or a pairing is lost;
- the way DACOS is put on the player or started has changed;
- the stock system is touched in a new way.

Such a commit is marked with `!` (§3). While the generation is 0 it raises the **ability** number, and the release notes list it first, under "BREAKING CHANGES", with what the owner has to do. From generation 1 on, release-please would raise the generation for it; whether that is wanted is to be decided when generation 1 is reached.

A moved button, a new gesture or a changed look is not this. It is a `feat` or a `fix`.

## 3. How a commit is written

A first line of the form

```
type(scope): What changed, as a sentence
```

and nothing else changes: the body is free, and there are no attribution lines.

| Type | For | Moves | In the release notes |
|---|---|---|---|
| `feat` | Something the owner can newly see, hear or do | Ability | New |
| `fix` | A fault put right | Fix | Fixed |
| `perf` | The same thing, faster or lighter | Fix | Faster |
| `docs` | The documents only | nothing | not shown |
| `test` | Tests only | nothing | not shown |
| `refactor` | Code moved about, nothing changed for the owner | nothing | not shown |
| `build`, `ci`, `chore` | The build, the workflows, housekeeping | nothing | not shown |

- **Scope** is optional and says where: `ui`, `audio`, `bt`, `rec`, `daily`, `library`, `events`, `sim`, `sync`, `os`.
- **`!` after the type or scope** (`feat(events)!: ...`) marks a change that asks something of the owner. The body then has a line starting `BREAKING CHANGE: ` that says what they have to do.
- **A commit that does several things** can say so at the end of its body, one line each, written the same way (`fix(ui): ...`). Each gets its own line in the release notes.
- A commit whose first line is not in this form is left out of the release notes and moves no number. That is how every commit before versioning began is treated.

The status tracker is updated in the same commit as the change it describes, as before; that does not make the commit a `docs` one.

## 4. How a release is made

1. Commits land on `main`.
2. The workflow keeps one pull request open, "chore(main): release X.Y.Z", holding the next number, the notes in `CHANGELOG.md`, and the number written into `Cargo.toml`, `Cargo.lock` and the tracker's header. It is brought up to date after every push.
3. **Merging that pull request is the release.** The workflow then tags the commit `vX.Y.Z` and publishes the notes as a GitHub release.

Nothing is released until the pull request is merged, so a release is always the owner's decision. Leaving it open collects more changes into the same release.

`dacos version` prints the number a build was made from, and `dacos run` writes it as the first line of its log.

A release is a tag and its notes. It does not yet carry a `dacos` built for the player: that build needs a pinned nightly and its own linker (`os/build-mips.sh`) and is made on the Mac.

## 5. Choosing a number by hand

To make the next release a given number, whatever the commits say, put this line at the end of a commit's body:

```
Release-As: 1.0.0
```

That is how a generation begins.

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
