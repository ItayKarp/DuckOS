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

No `Co-authored-by` or other assistant attribution lines in commit messages. Commit only when asked.

## Personal data

Listening-history exports and anything derived from them go in `data/`, which git ignores. Never commit them.
