# Checks, lints and tests

## Checks

CI runs these on every push to `main` and on pull requests, the Rust tests with `--profile ci`
added. They all pass before a change is pushed. When a task states which checks to run, that wins;
otherwise run them all once at the end of the work, not after each step:

```sh
(cd web && npm ci --ignore-scripts && npm run check && npm run build && npm test)
(cd web && npm run licences && npm audit --omit=dev)
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo nextest run --locked --workspace
cargo test --doc --locked
cargo deny check advisories bans licenses sources
cargo build --locked -p board-cli
(cd web && npm run test:browser)
```

`npm run licences` reads the installed packages, so `npm ci` comes first, and it also checks that
`THIRD-PARTY.md` is current. After a change to a runtime npm package, `vendor/vt100` or the README of
a vendored font, run `npm run licences -- --write` in `web/`.

`npm test` also checks that every link of the documents into the tree resolves. After a build,
`node scripts/check-docs.mjs --binary target/debug/agent-board` checks too that every `agent-board`
command the documents name exists.

Clippy and every cargo test need the page build first, in each workspace: `web/dist` is not
committed, and `board-server` does not compile without it. A debug build reads `web/dist` from disk,
so build the page again after changing it. The browser suite needs its browser once:
`npx playwright install --only-shell chromium` in `web/`.

While working, run the Rust tests of the crate you changed and of all that depends on it
(`rdeps`), or of that crate alone (`package`):

```sh
cargo nextest run --locked --workspace -E 'rdeps(<crate>)'
cargo nextest run --locked --workspace -E 'package(<crate>)'
```

The full gate is the whole list of checks, once before a push. Test threads, the slow-test limit,
retries and the `ci` profile are set in `.config/nextest.toml`. On a 16-core machine, compile a cold
build with `--build-jobs 12`.

`npm run check` type-checks the TypeScript of `web/`, the tests and the samples of what the server
sends included (see "Tests").

A registered view without a chapter in `docs/custom-views.md` fails a test of `board-core`, a member
of a view module missing there fails `web/tests/unit/view-document.test.js`.

`cargo test --doc` is separate because nextest does not run doc tests. `cargo-nextest` and
`cargo-deny` are not part of the toolchain and may need installing. The page's commands need Node
22.12 or later with npm, and the npm registry; CI runs them in the `page`, `deny` and `browser` jobs,
and builds the page in `rust` too.

`node scripts/page-pictures.mjs --out <directory>`, not part of CI, takes pictures of the page on a
throwaway board of made-up sessions. It runs a built board (`target/debug/agent-board` unless
`--binary` names another) and takes Playwright and its browser from `web/` (`npm ci --ignore-scripts`
and `npx playwright install --only-shell chromium` there). `--help` lists the options; `--serve` only
keeps such a board running and needs no Playwright. Its scenes are taken in the arrangements
`phone` and `desk`, the rails, a starting session, a session without a terminal and the usage of
made-up accounts among them. The key row is in a picture only with `--phone`, which gives the browser
a touch screen. The scenes `kept-board`, `kept-board-away`, `kept-board-away-sessions` and
`kept-board-read` show the page before, without and after a read of the board, and `before-scripts`
its first paint. No picture shows the figures of the computer that takes it: `GET /api/machine` is
answered from `scripts/lib/usage-answers.mjs`.

`node scripts/press-speed.mjs`, not part of CI either and with the same needs, measures how soon the
page shows a press: on a phone's size with a slowed processor and a delayed network, from the
browser's time stamp of the tap, so including the wait until the page gets the click, to after the
next paint. It prints every time, the medians, their limits and the machine's load, and fails when a
median is over its limit. Run it after a change to how the page draws, on a computer that does little
else.

## Lints

- `unsafe_code` is forbidden, and clippy `pedantic` is on, which `-D warnings` turns into errors.
- `unwrap` and `expect` are denied. `clippy.toml` allows them only inside `#[test]` functions
  and `#[cfg(test)]` code, so an integration test file whose helpers use them starts with
  `#![allow(clippy::expect_used, reason = "...")]`, as most files under `crates/*/tests/` do.
- `rust-toolchain.toml` and `rust-version` in `Cargo.toml` pin the same version; change them together.

## Tests

- Unit tests sit in the modules they test. Integration tests run the real binary, mostly through
  `Board` in `crates/board-cli/tests/it/common/` (`crates/board-cli/tests/it/serve.rs` has its own
  `Server`), or the application in process through `Harness` in
  `crates/board-server/tests/it/common/mod.rs`. Start servers in new integration tests through these
  rather than by hand, so they stay isolated.
- A new integration test is a module of its crate's one test binary (`tests/it/main.rs`, in
  `board-session-host` still `tests/snapshot.rs`), never a binary of its own.
- Run the Rust tests with nextest, not `cargo test`: it gives each test a process of its own,
  which tests count on (the server's captured log is one buffer per process).
- No real sleep where a test can wait for an event or hand the code a duration.
- No retry except as `.config/nextest.toml` describes. A red CI run is a finding, not noise.
- `/bin/sh` is dash on CI, so scripts in tests keep to POSIX.
- Agents and tests never open a real window and never reach a real window manager or the real user
  manager, the cage's display broker included. Never run the real `systemctl`, `systemd-run`,
  `umbriel` or a terminal emulator, not even to look. The tests of starting a session from the page
  use the fake desktop in `crates/board-cli/tests/it/pty/desktop.rs` (stand-ins for those four, and a
  window manager in the test) on a `PATH` of stand-ins only, with no display variables
  (`WAYLAND_DISPLAY`, `DISPLAY`, `UMBRIEL_SOCKET`) in the environment.
  What umbriel 1.1.0 answered with every monitor powered off is recorded in
  `crates/board-desktop/fixtures/powered-off/` (exported through `test_support::powered_off`), and
  that fake desktop can play it: `Desktop::powered_off_as_recorded`. It can also keep a window
  focused in the dark (`Desktop::keep_focus_in_the_dark`), which a spawned window then takes over.
- The start tests are `crates/board-cli/tests/it/start.rs` (end to end), `start_command.rs` (the
  terminal command and the requests that place the window), `start_failures.rs` (every failure and
  the desktop returned after it), `start_endpoints.rs` (the start signal, the directories, the
  started session, recent directories and the event log, and the tests of the fake desktop itself,
  `mod stand_in`) and `start_screens_off.rs` (a start while the monitors are powered off: the
  waiting window and its warning, the keyboard given back to the window that had it, a refused
  spawn, a window that never appears, a window put on a workspace after all, the fallback for a
  powered-off session output). `start_starting.rs` covers a
  starting session end to end (listed, answered over its terminal by name and followed once it
  registers, ended by name or by its program before it registers, the size kept, invalid names), and
  `start_starting_edges.rs` its edges (live only once the lifeline is held, a desk launch under the
  same name, a failed start, a server restart, a session host that takes no connection, names never
  started, the `Host` and origin checks); both share `pty/asking.rs`, a started session whose program
  asks before it reports itself. The umbriel client and the placement are in `crates/board-desktop`,
  whose `test-support` feature exports the umbriel stub.
- The resumed start tests are `crates/board-cli/tests/it/resumed_start.rs` (end to end: a real board
  server and session host through the stand-in desktop, with stand-ins for Claude Code and the
  cage), `crates/board-server/tests/it/resumed_start.rs` (with stand-ins for the user manager,
  `systemd-run` and the session host) and its `resumed_start/registering.rs` (what becomes of the
  board when a resumed start registers, and what is typed then; the test is the stand-in session
  host's program). `crates/board-server/tests/it/kept_from_sessions.rs` holds that the routes that
  start, resume, pause and silence sessions refuse a session and serve a caller without a
  credential.
- Tests never reach the real `gh`: a board server reads the pull requests on its boards with it,
  and test boards hold pull request addresses. `Harness` gives the server a `gh` that does not exist
  (`Harness::with_pull_request_refresh` takes a stand-in), and every process of a test that is or
  may start a server has a stand-in first on its `PATH` (`write_failing_programs` of
  `crates/board-cli/tests/it/common/`) or a `PATH` without any `gh`.
- The stand-in `gh` of the server tests is `crates/board-server/tests/it/common/github.rs`. It is a
  program whose answers a test changes at any time, and its `gh api` reads go to a small server in
  the test, which keeps the arguments of each. `crates/board-server/tests/it/github.rs` covers how
  the board calls `gh` and reads what it says. `crates/board-server/tests/it/deploy_follow.rs` covers
  following the deploys, on the board of `common/followed_desk.rs`, whose clock a test advances.
  The page's fixture of a followed queue, `web/tests/fixtures/payloads/deploys-followed.ts`, is a
  sample of `samples/deploys.rs`.
- A public address a test listens on comes from a documentation range (`203.0.113.x`,
  `2001:db8::`).
- The name check runs whenever the machine has a local name, which the binary takes from the kernel
  host name, and sends to the real mDNS group (`224.0.0.251:5353`) from every listening private,
  non-loopback IPv4 listen address; nothing in the environment disables or redirects it. An
  in-process test that gives the config a local name (`with_local_name`) must use
  `unanswered_name_check()` or `StandInResponder` from the server harness; a test that runs the
  binary must not listen on a private IPv4 address that is up on the machine.
- The terminal WebSocket is tested black-box through `crates/board-cli/tests/it/pty/linked.rs` (linked
  sessions with a real board server) and `pty/control_view.rs` (a page client), and in process
  through `Harness::serve` in `crates/board-server/tests/it/common/mod.rs`. A test that opens a
  WebSocket sends an `Origin` the board accepts, because the handshake refuses any other.
- Typed delivery is tested in `crates/board-server/tests/it/typed_delivery.rs` (in process, with sockets
  that play session hosts) and `crates/board-cli/tests/it/typed_delivery.rs` (real session hosts);
  the user's messages in `typed_delivery/messages.rs` of the former.
- The session size and its owner are tested in `crates/board-cli/tests/it/viewers.rs` (session hosts
  and their viewers) and `crates/board-cli/tests/it/control_view.rs` (a page through a real board
  server). What becomes of the size once its owner page is gone is also tested inside the session
  host, in `crates/board-session-host/src/host/session/tests/gone_owner.rs`, with a paused clock.
- The relay's loop (keepalive pings, the silence limit, and not counting silence while the session
  host does not read) is tested in `crates/board-server/src/terminal/relay.rs` with a stand-in page,
  and short timings handed to the loop; there is no setting for the timings. So are the wait for the
  session host after a page went or fell behind, its limits, and the wait for an older connection. The
  whole way, with a real session host, is
  `takes_an_answer_only_after_all_a_page_sent_that_closed_at_once` in
  `crates/board-cli/tests/it/typed_delivery.rs`. The frozen-page tests in
  `crates/board-cli/tests/it/control_view.rs` use the real 6-second limit.
- Tests keep images in a temporary state directory, never under the real `~/.claude`, and never
  read or write the clipboard.
- `cleanup` and the server's start delete. Every test that starts the binary sets
  `AGENT_BOARD_STATE`, `AGENT_BOARD_PORT`, `AGENT_BOARD_RUNTIME_DIR`,
  `AGENT_BOARD_PROJECTS_DIR` and `AGENT_BOARD_PRIVATE_DIR` below a temporary root, and `HOME` to
  a temporary directory, and checks
  its directories with the assertions of `crates/board-cli/tests/it/common/temporary.rs`: a cleared
  environment alone would leave the binary free to delete the user's data.
- `tests/support.py` serves `deploy-watch`'s tests only; do not add board tests to it. It gives each
  server a temporary private directory and a runtime directory, and calls the board as each kind of
  caller: `sb` with the session key of a stand-in session (the real launcher with a stand-in
  `claude`), `request_deploy` with the device token of a device it pairs over the owner's channel.
  `make_hub(sid)` makes a session the accepted deploy hub: it restarts the server without a deploy
  queue, which is then made from the boards, so a test writes its rows before it calls anything that
  adds to the queue.
- `web/tests/unit/` holds the Vitest tests, `.test.ts` or `.test.js`, of the page's logic that needs
  no browser (`terminal-queue.ts` against xterm.js itself), with their data in
  `web/tests/fixtures/`. `page-build.test.js` reads `web/dist`, so build the page before `npm test`.
  New page logic that needs no browser gets its test there.
- `web/tests/fixtures/payloads/` holds samples of what the server sends, made in process by
  `crates/board-server/tests/it/samples.rs`. They hold the server and `payloads.ts` together: that
  test fails when an answer differs from its file, and each file has to fit its type. To write them
  again, after a change that is meant:

  ```sh
  WRITE_PAYLOAD_SAMPLES=1 cargo nextest run --locked --workspace -E 'package(board-server) and test(samples)'
  ```

  `npm run check` then tells which type has to follow. CI never sets the variable. The samples hold
  made-up data only.

- `web/tests/fixtures/waiting-summary.json` holds the page's sessions list and the host's [waiting
  summary](../internals.md#the-waiting-summary-and-the-bar-widget) to the same count, groups, order
  and words, through a Vitest test and a test of `board-core`.
- The tests of `board-noctalia` (`crates/board-noctalia/tests/it/`) hold the plugin's manifest and
  its files, with their recorded version and digest. Its Luau cases run the plugin's scripts in a
  Luau machine with a stand-in for what Noctalia gives them (`shell.rs`): what the service reads,
  what the bar widget shows and what the panel shows. They need no Noctalia and no display, and say
  nothing of how a real bar draws it.
- `noctalia plugins lint` checks the plugin's directory and exits with 1 on an error. It is a call
  made by hand, never in CI, in an emptied environment, so that it can reach no display or session
  and no configuration of yours. `<dir>` is a temporary directory with the six directories that the
  call names, all empty, and the call is made at the root of the repository:

  ```sh
  env -i PATH=/usr/local/bin:/usr/bin:/bin HOME=<dir>/home XDG_RUNTIME_DIR=<dir>/run \
    XDG_CONFIG_HOME=<dir>/config XDG_DATA_HOME=<dir>/data XDG_STATE_HOME=<dir>/state \
    XDG_CACHE_HOME=<dir>/cache noctalia plugins lint noctalia/agent-board
  ```

  Agents run no other `noctalia` command.

- `web/tests/fixtures/tag-edge.json` holds what a session host sends a desktop viewer that shows a
  made-up screen with the [tag edge](../internals.md#session-tag), once per tag and once with the
  screen full. `scripts/page-pictures.mjs` plays it to the page's terminal, at the fixed size the
  file names, to picture the line. A test of `board-session-host`
  (`host/session/tests/tag_edge/fixture.rs`) fails when what is sent differs from the file. To write
  it again, after a change that is meant:

  ```sh
  WRITE_PAYLOAD_SAMPLES=1 cargo nextest run --locked --workspace -E 'package(board-session-host) and test(tag_edge::fixture)'
  ```

- `web/tests/unit/terminal-size-session.ts` and `terminal-size-model.ts` are a model of a session with
  several pages, desktop terminals, relays and a session host, in which every message waits at every
  hop. `terminal-size-arbiter.ts` is the rule of `size_arbiter.rs` in TypeScript: change both
  together. The unit tests run the page's real rule in the model over few seeds; after a change to
  either rule or to the model, search more, in `web/`:

  ```sh
  node tests/simulate-terminal-size.ts                        # 200,000 seeds of every setup, minutes
  node tests/simulate-terminal-size.ts arbiter <setup> <seed> # one seed, with its shortest steps
  ```

- `web/tests/fixtures/terminal-size-sessions.json` holds sessions recorded from that model. The tests
  of `size_arbiter.rs`, of the relay and of the session host replay them, which holds the Rust rule
  and the model together. To write them again, after a change that is meant, in `web/`:

  ```sh
  WRITE_TERMINAL_SIZE_SESSIONS=1 npx vitest run tests/unit/terminal-size-recording.test.ts
  ```

- `web/tests/browser/` is the browser suite (`npm run test:browser`, Chromium only), which CI runs:
  the built page on a throwaway board of made-up sessions (`scripts/lib/throwaway-board.mjs`, which
  the scripts of `scripts/` use too), with a scripted stand-in for the terminal's WebSocket. For several
  pages on one session, `openPage` opens each and `support/shared-session.ts` stands in for the
  session, with the arbiter and the session host of the size model behind it. The throwaway board's
  `GET /api/machine` would tell of the computer that runs the suite, so every page is given a fixed
  answer (`support/resources.ts`), which a case about usage or the machine replaces with its own.
  The suite has no
  sleeps, retries or picture comparison, and is kept under 2 minutes and 15 seconds with four
  workers: a level above the sessions, a history and a menu in every arrangement are new behaviour,
  and the only cuts left would drop coverage. It runs
  `target/debug/agent-board`, or the binary that `BROWSER_SUITE_BINARY` names. A case runs on a desk
  and on a phone. One tagged `@any-size` runs at the desk alone, and the tag promises that neither its
  steps nor its assertions need layout, size, touch or the state of the keyboard, and that the code
  it covers has no branch on them. `web/tests/browser/panes.spec.ts` holds the side-by-side panes,
  their rails and the on-screen keyboard in them.
- A browser case about an update, an outage or the kept page takes `testOnStandInHost` of
  `support/test.ts`. Its `host` (`support/stand-in-host.ts`) is one loopback address in front of the
  real board that the case can hold up, stop, start, have answer 502, or have serve another page
  build, one with a file missing or broken off included. `expectBuild` tells the page builds apart by
  something seen on the page. A real service worker runs in every browser case, as `127.0.0.1` allows
  it; requests below `api/` still reach `page.route`.
- `BROWSER_SUITE_FONT` runs browser files in a font of your choice, `DejaVu Sans` or `Noto Sans`,
  which has to be installed. CI's results match DejaVu Sans, so a layout that fails only there is
  tried with, in `web/`:

  ```sh
  BROWSER_SUITE_FONT="DejaVu Sans" npm run test:browser -- panes.spec.ts
  ```

  The browsers get a temporary fontconfig file (`support/suite-font.ts`), and the run ends before its
  first test when the font is unknown or missing, or when the browser draws the page in another one.
  Without the variable the page has the machine's own font. `useWideFont` (`support/wide-font.ts`) is
  something else: single cases call it to enlarge a font until it is wider than any usual one, on
  every machine and in CI.

- `web/tests/browser/third-view.spec.ts` builds the page with one more, made-up view
  (`web/tests/fixtures/third-view/`, named by `BOARD_EXTRA_VIEWS`) and proves that a further view
  needs no layout code.
- Session-host tests run the real binary with stand-in programs on a real pseudo-terminal, through
  the support in `crates/board-cli/tests/it/pty/`. They give the control sockets a temporary runtime
  directory through `AGENT_BOARD_RUNTIME_DIR` (keep it short: a socket path is limited to 107
  bytes), never the real `$XDG_RUNTIME_DIR`. Never run real `claude`, `claude-cage` or `podman`
  through the session host: a test's `PATH` holds refusing stand-ins of those three names and of
  `gh` (they only record that they ran and exit 99), followed by the system directories, where a
  real `podman` and `gh` may be. A test that needs `podman` replaces the stand-in with
  `Sandbox::stand_in`.
- The `kill` tests are in `crates/board-cli/tests/it/kill.rs`, `kill_outcomes.rs` and `kill_cage.rs`.
  Tests of the ending itself shorten its waits by calling `end_session` with short `EndTimings`, or
  `end_session_by_force` with short `ForceTimings` too; there is no setting, option or environment
  variable for the timings, so the command runs with the real ones.
- `kill --force` signals a session host. Which process it may signal is decided in
  `crates/board-session-host/src/end/session_host.rs` alone, and its tests signal only processes
  they started, in a temporary runtime directory.
- The tests of the endpoint that ends a session (`POST /api/sessions/<sid>/ending`) are in
  `crates/board-server/tests/it/session_ending.rs` (in process) and
  `crates/board-cli/tests/it/end_session.rs` (real session hosts). The board server of a `LinkedWorld`
  gets the sandbox's `PATH`, so the `podman` it finds is the sandbox's stand-in. That server is the
  binary, with the default timings, so a test of the forced stage there takes the 10-second grace
  period. An in-process test hands the server shorter waits with
  `Harness::with_session_host_timings`.
- `crates/board-cli/tests/it/pty/peer.rs` has the peers of a session host's control socket: `Peer` (a
  viewer, listing or control client speaking the protocol through the library), `RawClient` (raw
  frames, for what the library's messages cannot say) and `FakeSessionHost` (a stand-in for a session
  host of another protocol version). A fake session host must take its name claim like the real one,
  or the commands would not see it. The stand-in programs and the sandbox are in
  `crates/board-cli/tests/it/pty/mod.rs`.
- A board server started by a test finds session hosts only in the runtime directory the test gives
  it (`AGENT_BOARD_RUNTIME_DIR`); the test support clears the environment, so it never sees the
  real `$XDG_RUNTIME_DIR`. The linking tests are in `crates/board-cli/tests/it/linking.rs`; they also
  cover releasing the session id that loses a link, each holding a real lifeline: the `lifeline`
  subcommand following a `sleep` the test started.
- No test may depend on a `claude` or `CLAUDE_PID` above the test run, because `event` looks at the
  processes above it. End-to-end tests that run the real `event` use `Board::sb_detached`, or
  `Board::sb_detached_under` below stand-in `claude` processes
  (`crates/board-cli/tests/it/common/mod.rs`), which start it through `setsid -f` so its ancestors are
  not the test run's. Before every push run the full suite detached and without `CLAUDE_PID`:
  `setsid -f env -u CLAUDE_PID sh -c 'cargo nextest run --locked --workspace > <log> 2>&1; echo "exit $?" >> <log>'`
- Tests never read the real `~/.claude`, including `~/.claude/projects`. The projects directory
  (`AGENT_BOARD_PROJECTS_DIR`) in a test is a temporary one: `Harness` and the `Config` literals set
  it, and `Board` runs with a temporary `HOME`. Transcripts are fabricated, never copied from a real
  session.
- A test that kills a session host to exercise the terminal guard kills it by its own pid only, never
  by name or pattern.
- Snapshot accuracy tests (`crates/board-session-host/tests/snapshot.rs`) replay the synthetic
  recordings in `crates/board-session-host/tests/recordings/`. Never commit the recording of a real
  session: it holds what the user and the agent typed and printed.
- The texts of `--help` are pinned by `insta` snapshots in `crates/board-cli/tests/it/help.rs`; change
  them in `crates/board-cli/src/commands/help.rs` and review the snapshot diff. The help of `item`,
  `show`, `done` and `finished` is the reference a session writes by: keep it in step with what the
  server accepts.
