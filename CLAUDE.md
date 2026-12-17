# Notes for changing the board's code

This file is for agents changing the board's code. To use the board, read `SKILL.md`.

## The live board

The repository's default checkout is the board running on the user's machine: the `board` skill
directory links to it, `session-board.service` serves it on port 7433, and its state is in
`~/.claude/session-board`. Never work in that checkout. Never run `install`, `scripts/build --into`
that checkout, or the README's "Updating" steps; only the user does. Never use port 7433, the real
state directory or the real unit.

To run a server yourself, give it its own `SESSION_BOARD_STATE` and `SESSION_BOARD_PORT`, and stop
only the processes you started.

## Checks

CI runs these on every push to `main` and on pull requests; run them all before you finish:

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo nextest run --locked --workspace
cargo test --doc --locked
cargo deny check advisories bans licenses sources
```

`cargo test --doc` is separate because nextest does not run doc tests. `cargo-nextest` and
`cargo-deny` are not part of the toolchain and may need installing.

## Lints

- `unsafe_code` is forbidden, and clippy `pedantic` is on, which `-D warnings` turns into errors.
- `unwrap` and `expect` are denied. `clippy.toml` allows them inside tests, but not in the helper
  modules of integration tests (`crates/*/tests/common/mod.rs`), which need
  `#![allow(clippy::expect_used, reason = "...")]`.
- `rust-toolchain.toml` and `rust-version` in `Cargo.toml` pin the same version; change them together.

## Page and assets

- `board.html` is one hand-formatted file and nothing reformats it, so keep its diff to the lines
  you meant to change.
- `crates/board-server/src/assets.rs` embeds each asset by name (`#[include = ...]`); a new asset
  needs its own line there. Debug builds read the files from disk, release builds embed them.

## Tests

- Tests are black-box: they run the real binary through `Board` in `crates/board-cli/tests/common/`,
  or the application in process through `Harness` in `crates/board-server/tests/common/mod.rs`. Use
  them rather than starting a server by hand.
- A test never uses the real `systemctl`, state directory, home or port 7433; `Board` already
  guarantees this.
- A public address a test listens on comes from a documentation range (`203.0.113.x`,
  `2001:db8::`).
- The name check sends to the real mDNS group (`224.0.0.251:5353`) when a `<host>.local` name is
  configured, and no setting turns it off. A test that configures such a name must point it at a
  loopback stand-in: `unanswered_name_check()` or `StandInResponder` in the server harness.
- `tests/support.py` serves `deploy-watch`'s tests only; do not add board tests to it.
