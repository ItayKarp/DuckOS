# DACOS: instructions for Claude

## Keep the status tracker true

`docs/PRD-status.md` is the living record of what is built, what is not, and what is planned. The owner asked (2026-12-18) that it always matches the state of development.

Whenever a change builds, finishes, breaks or re-plans something, update `docs/PRD-status.md` **in the same change**, before committing:

- the matching rows (crate sections, requirement tables, roadmap stages, spikes, interface plan);
- the header: date, commit described, test totals from `cargo test`;
- the tally in §3.10, recounted from the rows;
- a line in the change log (§14).

Its own rules are in its §0. The short version: never mark something Done without evidence (a named test, a measurement, or a run the owner did), and "Done" means done on the Mac unless the row says "on the device".

If the design itself changes, change the design doc too (`docs/PRD.md`, `docs/software-architecture.md`, `docs/recommendation-engine.md`, `docs/hardware.md`).

## Commits

The same rules are in `README.md` and `AGENTS.md`, with the reasons in `docs/versioning.md`; a change to them is made in all four.

No `Co-authored-by` or other assistant attribution lines in commit messages. Commit only when asked.

The first line of a commit says what kind of change it is, because the version number and the release notes are made from it (`docs/versioning.md`):

- `feat: ...` for something the owner can newly see, hear or do;
- `fix: ...` for a fault put right, `perf: ...` for the same thing made faster or lighter;
- `docs`, `test`, `refactor`, `build`, `ci`, `chore` for changes the owner would not notice;
- a scope in brackets, which sorts it into an area of the release notes (`fix(bt): ...`; the areas are in `.github/notes.json`), and `!` (`feat(events)!: ...`) with a `BREAKING CHANGE: ` line in the body when the owner has to do something or loses something after the change.

Every commit, of every type, also has a full description after an empty line (the owner, 2026-12-23: "all commits should have a title and full description, so the release notes are detailed properly"). For `feat`, `fix` and `perf` it is printed in the release notes, so it is written for the owner: what they can do now and how, or what was wrong and how it is now, with `- ` points for the details. Every `feat` must also have a picture (the owner, 2026-12-23: "on any release, we must add images to show the new features"): a line `Picture: search_best.png | Finds while you type` after its description, or two or three for a big one, which make it a highlight at the top of the notes. If there is no screen of it yet, make one in a test; if nothing can be seen, write why instead, `No picture: it can only be heard` (a bare name is a test screen in `crates/dacos-ui/tests/golden/`; the repository is public, so never a picture with the owner's own music, chats or name). What only a developer needs (how it was built, tests, what is not known yet) comes last, after a line starting `Internal:`, which stays out of the notes. A commit that does several things has each of the others under the first, with a title of its own in the same form and a description of its own.

Do not change the version by hand in `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md` or the tracker's header: the release pull request does that.

The release pull request stays open and collects work until the owner merges it themselves: never merge it, and do not offer or suggest a release, however well a test went. The first number is a milestone with a checklist (`docs/versioning.md` §2): never raise it, and write `Release-As:` only when the owner names the number. To tell which build is on the player, read `dacos version`: `0.2.0+23 (31ac44c)`.

## Personal data

Listening-history exports and anything derived from them go in `data/`, which git ignores. Never commit them.
