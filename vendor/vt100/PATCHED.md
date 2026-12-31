# This copy is patched

`vt100` 0.18.1 (https://github.com/doy/vt100-rust), MIT, changed here:

- The cursor after a scroll region is set: DECSTBM homes it, and an invalid region is ignored
  (https://github.com/doy/vt100-rust/pull/60).
- Read access to the main screen's scrollback, rows and cursor
  (`Screen::main_scrollback_rows_formatted`, `main_rows_formatted` and
  `main_cursor_position_formatted`).

It is used through `[patch.crates-io]` in the root `Cargo.toml`, and goes once an upstream release
has both.
