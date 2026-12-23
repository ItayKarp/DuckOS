# DACOS

A Rust operating system and music player for the TempoTec Variations V1 (2025), with an Apple-style interface and Daily Mixes built from your own library.

- **What is built and what is not:** [docs/PRD-status.md](docs/PRD-status.md)
- **What it is meant to be:** [docs/PRD.md](docs/PRD.md), [docs/software-architecture.md](docs/software-architecture.md), [docs/recommendation-engine.md](docs/recommendation-engine.md), [docs/hardware.md](docs/hardware.md)
- **Versions and releases:** [docs/versioning.md](docs/versioning.md)

## Working on it

| To | Run |
|---|---|
| Run the tests | `cargo test --workspace` |
| Check style and lints | `cargo fmt --all --check` and `cargo clippy --workspace --all-targets` |
| See the interface on a computer | `cargo run --release -p dacos-sim` |
| Build for the player | `os/build-mips.sh` (what it needs is at its top) |

## Commit rules

**The version number and the release notes are made from the commit messages,** by [release-please](https://github.com/googleapis/release-please). A commit whose first line is not in the form below moves no number and is missing from the release notes, and nothing warns about it.

Every commit has a title and a full description. The first line is the title:

```
type(scope): What changed, as a sentence
```

| Type | For | Moves | In the release notes |
|---|---|---|---|
| `feat` | Something the owner can newly see, hear or do | 0.**X**.0 (feature) | New |
| `fix` | A fault put right | 0.0.**X** (fix) | Fixed |
| `perf` | The same thing, faster or lighter | 0.0.**X** (fix) | Faster |
| `docs`, `test`, `refactor`, `build`, `ci`, `chore` | What the owner would not notice | nothing | not shown |

1. **The type is in small letters, with a colon and a space after it.** `feat: ...`, not `Feat ...` or `feature: ...`.
2. **The scope says where,** and sorts the change into an area of the release notes: `add-music`, `search`, `mixes`, `rec`, `daily`, `library`, `events`, `ui`, `audio`, `bt`, `wifi`, `os`, `sim`, `sync`. The areas and their names are in `.github/notes.json`.
3. **Breaking means the owner has to do something, or loses something** (a setting, a pairing, the listening log). Then put `!` before the colon, and a line in the body that says what to do:

   ```
   feat(events)!: The listening log has a new form

   BREAKING CHANGE: The old log is not read. Run `...` once to bring it over.
   ```

4. **The description is always there, of every type of commit,** after an empty line. For `feat`, `fix` and `perf` it is printed in the release notes, so it is written for the owner: what they can do now and how, or what was wrong and how it is now. What only a developer needs comes last, after a line that starts `Internal:`, and stays out of the notes.
   Every `feat` also shows itself, with a line `Picture: search_best.png | Finds while you type` after its description. Two or three of them make it a highlight, at the top of the notes. The pictures are the interface's test screens in `crates/dacos-ui/tests/golden/`. If nothing can be seen, say why: `No picture: it can only be heard`.
5. **A commit that does several things** has the others under the first, each with a title in the same form after an empty line, and a description of its own:

   ```
   feat(bt): One Bluetooth page for Settings and the panel

   Settings and the pull-down panel open the same page. It lists the devices
   you have used, and a held one can be forgotten.

   - What is worth knowing about it, one point a line.

   Internal: how it was built, tests, what is not known yet.

   perf(ui): A held volume key speeds up sooner

   It takes half a second now. A tap is still one step.
   ```

6. **No attribution lines** (`Co-authored-by` and the like).
7. **Never change the version by hand** in `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, `.release-please-manifest.json` or the header of `docs/PRD-status.md`. The release pull request does that.
8. **If a pull request is squashed,** its title becomes the first line of the commit, so the title follows these rules too.
9. **A new crate** needs its line in `release-please-config.json`. A test fails until it has one.

### How a release happens

Every push to `main` brings one open pull request up to date, "chore(main): release X.Y.Z". **Merging it is the release:** the version is tagged and the notes are published. Until then changes collect in it, and a number goes up once for all of them. GitHub then builds DACOS for the player and adds it to the release as a download.

A release waits until the owner merges it themselves, whenever they think there is enough in it. Between releases every build still has a number of its own: `0.2.0+23` is 23 commits after 0.2.0 (`dacos version`).

The first number is a milestone, with a checklist. No commit raises it: the owner says so, and a commit's body ends with `Release-As: 1.0.0`.

Why the numbers mean what they do, and how the workflow is set up: [docs/versioning.md](docs/versioning.md).

## Licence

DACOS is free software: you may share it and change it under the terms of the **GNU General Public License, version 3 or (at your choice) any later version**, as published by the Free Software Foundation. It comes with **no warranty**. The full text is in [LICENSE](LICENSE).

The interface is drawn with [Slint](https://slint.dev), which DACOS uses under the GPLv3. The two fonts in `crates/dacos-ui/ui/fonts` keep their own licence, the SIL Open Font Licence, beside them.
