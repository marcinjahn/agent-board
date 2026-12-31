# agent-board

agent-board is a live page that shows what each Claude Code session is doing and what it needs from
the user. One local server holds the boards of all sessions, and sessions read and write them through
the `agent-board` command. This page is for whoever changes the code. Detail goes into `docs/`, never
into this file.

- `crates/`: the Rust workspace: `board-core` (model, rules, storage), `board-server` (HTTP server),
  `board-session-host` (a session's terminal), `board-desktop` (windows), `board-cli` (the binary).
- `web/`: the page, in Preact and TypeScript. `scripts/`: the build and tools. `vendor/`: vendored code.
- `README.md`: the short introduction. `docs/`: the reference, by subject. `docs/custom-views.md`:
  the contract of a custom view. `docs/initiative-plan.md`: an initiative's plan and its answers.
- `docs/internals.md` (below: internals): how the parts work inside. `docs/internals/page.md` (page):
  the page. `docs/internals/tests.md` (tests): checks, lints and tests.

## Build and check

`scripts/build` builds the page and the binary into `.bin/agent-board` of its own checkout. Clippy and
the cargo tests need the page build first. All checks pass before a push (the list: tests, "Checks").

```sh
(cd web && npm ci --ignore-scripts && npm run check && npm run build && npm test)
cargo clippy --all-targets --locked -- -D warnings
cargo nextest run --locked --workspace
```

## Commits

A subject is `type(scope)!: text`, at most 72 characters, with no full stop; the scope and the `!` of
a breaking change may be left out (`scripts/check-commit-subjects <base> <head>`). Types: `feat fix
docs refactor perf test build ci chore revert`. Scopes: `page server cli core session-host install
views docs ci deps desktop bar`. Merge commits are not checked.

## Hard rules

- The default checkout is the user's live board. Never work there, never use its port 7433, state, unit
  or `$XDG_RUNTIME_DIR/agent-board`, never run `install`, `scripts/build --into` it or the "Updating"
  steps of `docs/updating.md`. Your own server gets its own directories and port (internals, "The live board").
- Only reduced events leave a session: no file content, no plan text. Paths and command text go into no
  log or notification; a shell's record holds nothing typed or shown (internals, "Session events").
- Task and phase changes are read with read-only `git`, never `jj`, and neither kept nor logged; the
  content of a file on the deny list is never shown (internals, "Session events"). No program that a
  repository names in its git configuration is run (`docs/initiatives.md`, "The changes of tasks and phases").
- Planning files are read only through `board_core::initiative`, their stored path is in no reply, and
  nothing deletes them (internals, "Initiatives").
- Only the server types an input into a session. A send is never retried unless the user asks,
  typed text is never logged, and a deploy request's message holds only the address and the row's id
  (internals, "Typed delivery"). The page sends nothing by itself to a starting session, and the
  routes for one reach only session hosts the board started (page, "Starting sessions").
- A report's body never becomes HTML, and nothing in it runs or loads (internals, "Reports"). Text of
  plans, dialogs and tool calls is inserted as text (page, "Items, lists and views" and "Sessions on
  the page").
- A new route needs its row in the table of callers, a new state file or directory its cleanup decision.
  Only `Caller` tells who asks; a header only ever refuses (internals, "Cleaning up").
- Only `images/directory.rs` writes images, and it follows no links (page, "Sessions on the page").
- Usage: only the timer starts a run, the board never ends one, and the unit stays `agent-board-usage`.
  Only the named fields leave `reading.rs`; rows are never logged (internals, "Usage").
- The machine's figures start no program and name no process, path or container, and a container's
  record counts only after its checks (internals, "CPU and memory of the machine").
- Agents and tests never run the real `systemctl`, `systemd-run`, `umbriel` or a terminal emulator and
  never open a real window. Tests also never reach the real `gh`, `claude`, `claude-cage`, `podman`,
  clipboard, home or `~/.claude`, and signal only what they started (tests, "Tests"), nor `cswap`
  (internals, "Usage") or a push service (internals, "Push notifications").
- `end/session_host.rs` alone decides which process `kill --force` may signal (tests, "Tests").
- Never commit the recording of a real session; transcripts in tests are made up, a public address a
  test listens on is a documentation one, and tests that run the binary never listen on a private
  address that is up (tests, "Tests"). Private text in a recorded screen is replaced (page,
  "Sessions on the page").
- No `unsafe`; no `unwrap` or `expect` outside tests (tests, "Lints").
- Never edit or reformat the vendored fonts (page, "xterm.js, the fonts and caching").
