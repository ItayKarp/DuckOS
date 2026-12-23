# DACOS: instructions for coding agents

For any assistant or tool that changes this repository. [CLAUDE.md](CLAUDE.md) holds the full project instructions and applies to every agent, not only Claude; read it too. This file repeats the part that must never be missed.

## Commit messages decide the version

release-please reads the commits on `main` and makes the next version number and the release notes from them. **A first line in the wrong form is skipped without any warning:** the number does not move and the change is missing from the notes. So before every commit, check the first line:

```
type(scope): What changed, as a sentence
```

1. **Choose the type by what the owner of the player would notice,** not by how much code changed:
   - something they can newly see, hear or do: `feat` (raises the middle number);
   - a fault put right: `fix` (raises the last number);
   - the same thing, faster or lighter: `perf` (raises the last number);
   - nothing they would notice: `docs`, `test`, `refactor`, `build`, `ci` or `chore` (no number moves).
2. **Scope:** `add-music`, `search`, `mixes`, `rec`, `daily`, `library`, `events`, `ui`, `audio`, `bt`, `wifi`, `os`, `sim`, `sync`. It sorts the change into an area of the release notes (`.github/notes.json`).
3. **Every commit has a full description** after an empty line, whatever its type. For `feat`, `fix` and `perf` it is printed in the release notes, so write it for the owner: what they can do now and how, or what was wrong and how it is now, with points (`- `) for the details. Put what only a developer needs (how it was built, tests, what is not known) last, after a line that starts `Internal:`; that stays out of the notes. **Every `feat` must have a picture:** a line `Picture: search_best.png | Finds while you type` after its description, or two or three for a big one, which make it a highlight at the top of the notes. If there is no screen of it yet, make one in a test. If nothing can be seen, write why instead: `No picture: it can only be heard`. A bare name is a test screen in `crates/dacos-ui/tests/golden/`. The repository is public, so never a picture with the owner's own music, chats or name. The workflow turns red for a commit without a description and for a `feat` without a picture or a reason.
4. **If the owner has to do something after the change, or loses something,** put `!` before the colon and a body line starting `BREAKING CHANGE: ` that says what they have to do. A moved button or a new look is not breaking.
5. **If the commit does several things,** put the others under the first, each with an empty line, a title in the same form (`perf(ui): ...`) and a description of its own.
6. **No attribution lines:** no `Co-authored-by`, no "Generated with".
7. **Never edit a version by hand:** not in `Cargo.toml`, `Cargo.lock`, `CHANGELOG.md`, `.release-please-manifest.json`, nor the header of `docs/PRD-status.md`. The release pull request does it.
8. **A pull request's title follows the same form,** because squashing makes it the first line of the commit.
9. **Do not merge the release pull request** ("chore(main): release X.Y.Z"). Merging it is the release, and the owner does it themselves, when they want to. Do not offer or suggest it either, however well a test went: the pull request stays open and collects work.
10. **Never raise the first number yourself.** It is a milestone with a checklist (`docs/versioning.md` §2). `Release-As:` goes into a commit only when the owner says which number.

Commit only when the owner asks. The rules for people are in [README.md](README.md#commit-rules) and the reasons in [docs/versioning.md](docs/versioning.md). If you change the rules, change them in all four places: there, here, and in `CLAUDE.md`.

## Also

- **Keep the status tracker true:** a change that builds, finishes, breaks or re-plans something updates `docs/PRD-status.md` in the same commit. Its own rules are in its §0.
- **Personal data** (listening history and anything made from it) stays in `data/`, which git ignores.
- **Other sessions may be working in the same folder.** Look at `git status` before committing, and commit only your own changes.
