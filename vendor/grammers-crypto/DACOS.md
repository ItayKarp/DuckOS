# A changed copy

This is `grammers-crypto` 0.12.0 as published on crates.io, by the developers of
[grammers](https://codeberg.org/Lonami/grammers), under MIT or Apache-2.0. Two
things are different, both for DACOS (2026-12-21):

- `src/tables.rs` is new, and `ige_decrypt` in `src/aes.rs` uses it. On the
  player it takes 79 ms of processor time for a megabyte and not 284, which was
  half of all the work of a download.
- The benchmarks and the test of its list of dependencies are left out.

Encryption is as it was. The `aes` crate takes care that its time does not
depend on the key; tables cannot promise that. It is of no use to an attacker
here: Telegram's protocol has another key for every message, and nothing else
runs on the player that could watch.

It is used through `[patch.crates-io]` in the workspace's `Cargo.toml`. A new
version of `grammers-crypto` needs this done again. It is tested in
`crates/dacos-fetch/src/telegram/tests.rs`, against the encryption of the `aes`
crate.
