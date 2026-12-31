# Developing and tests

## Repository layout

- `CLAUDE.md`: one short page for whoever changes the code: what the project is for, how to build and
  check it, and the rules not to break, each with the place that has the detail.
- `web/`: the page and its npm package. Its build, `web/dist`, is what the server serves; the
  binary carries it. The terminal emulator of the Control view is xterm.js (MIT), the package
  `@xterm/xterm` at an exact version.
  - `web/index.html`: the page's head, with the one script that sets the chosen theme and corners
    before the page is painted, and the empty element the page is mounted in.
  - `web/src/appearance.ts`: the one writer of the theme and corners on `<html>` and of the colour of
    the browser's bars.
  - `web/src/page.tsx` and `web/src/components/`: the page's frame and its parts, Preact
    components.
  - `web/src/main.ts`: the page's entry. It and the other modules of `web/src/` are TypeScript.
  - `web/src/payloads.ts`: the types of what the server sends.
  - `web/src/server.ts`: the page's requests and the address of a terminal's WebSocket.
  - `web/src/stores/`: the page's state, one module of signals for each part of it.
  - `web/src/styles/`: the page's styles, in layers: `tokens.css` (the values), `base.css` (the
    elements), `layout.css` (the arrangement) and `components.css` (the parts), see [Changing the
    look](#changing-the-look).
  - `web/src/rules/`: the page's rules, one module for each subject, which the page's other
    modules and views import:
    - `terminal-queue.ts`: the ordered queue of the terminal WebSocket's frames.
    - `terminal-size.ts`: the page's side of the terminal size (the arithmetic from the room the
      terminal has to a size, and when the page takes the size and follows its room).
    - `page-layout.ts`: the layout rules (the window width from which the sessions, the reading view
      and the Control view stand side by side, what to show for a session, which panes are open and
      how wide they are, which parts of the page surround
      the terminal, how high the terminal's frame, the message box and the status line are, when the
      on-screen keyboard counts as open, and the recognition of the Alt+` chord).
    - `places.ts`: a session's places, Inbox, Initiative and Control (which it has, where one
      opens and the key of each).
    - `fragment.ts`: what the page's address names, and how it is written.
    - `page-history.ts`: what the page does with the browser's history, so that going back goes up a
      level or closes what lies over the page.
    - `top-bar.ts`: which parts of a phone's top bar are cut when its room is short.
    - `session-follow.ts`: following a session to its new id after `/clear` or a resume (when to
      go, where to, and when to wait).
    - `session-starting.ts`: a starting session on screen (when to stay on its terminal, follow it
      once its session registers, or report that it ended or was forgotten).
    - `item-rules.ts`: items (which command blocks an item shows, what its copy controls copy, what
      a search looks through, and which pull requests are finished).
    - `item-groups.ts`: the groups of a session's items, their order and what stands in each.
    - `row-lines.ts`: the second line of an item's row and the words for a pull request's state.
    - `row-marks.ts`: the mark at the start of a row in a grouped list.
    - `opened-item.ts`: what an item that is open by itself says it is, and which buttons it has.
    - `view-head.ts`: what stands where in the head of a custom view.
    - `report-text.ts`: the subset of Markdown a report is written in.
    - `read-reports.ts`: the bodies of reports that were read, which the page fetches when one is
      opened.
    - `search-field.ts`: when the search field over the items is there.
    - `tapped-notice.ts`: where a tap on a notification takes the reader.
    - `session-state.ts`: which state a session is in and what its header and a phone's top bar
      show of it.
    - `session-groups.ts`: how a session stands in the sessions list (its group, its mark and what
      its second line says).
    - `state-parts.ts`: which time belongs to a session's state, and how its row, header and bar say
      it.
    - `line-parts.ts`: how the parts of a line are worded.
    - `sessions-rail.ts`: what the rail of the closed sessions list shows.
    - `board-warnings.ts`: the one line the warnings are folded into beside that rail.
    - `appearance.ts`: the chosen theme and corners, and which colour scheme the page shows.
    - `mirrored-items.ts`: the items that stand for dialogs open in a session's terminal (which are
      open or just ended, and what is written and searched for each).
    - `notification-rules.ts`: browser notifications (which are due, once across tabs, and what each
      says). The server has the same notices in Rust, for push notifications.
    - `push-rules.ts`: the subscription to push notifications (what to say when the page cannot have
      one, what an opening of the page does with it, when a failure ends it, and what is sent to the
      server).
    - `list-update.ts`: bringing the lists up to date by key without building them again, and
      keeping what is on screen where it was.
    - `image-attach.ts`: giving a session an image (what a paste or a drop holds, where an image
      goes and in what form, which wait at the message box, what becomes of Ctrl+V, how a new image
      label is read from the terminal's screen, and the order in which images and a Send go into the
      prompt).
    - `initiative-section.ts`: the initiative section (its head, the grouping, order, counting and
      marks of phases and tasks, and the rows).
    - `step-sentences.ts`: which sentence of a phase or task asks the user, and which says that work
      is under way.
    - `initiative-step.ts`: what is said of one phase or task that is open by itself.
    - `task-activity.ts`: what the agents of a task do and did.
    - `task-timeline.ts`: the lines of a task's timeline and its head.
    - `edited-files.ts`: how many files the agents of a task edited.
    - `task-changes.ts`: the changed files of a task or phase, and why there are none or no diff.
    - `unified-diff.ts`: the lines of a diff.
    - `phase-work.ts`: what only the sheet of a phase says.
  - `web/src/views.ts`: the page's rules for custom views, the blocks of the reading view that only
    some sessions have (which are drawn, their rows and their folds).
  - `web/src/registered-views.ts`: registers every view module.
  - `web/src/views/`: one file for each custom view, which says what the view shows and draws its
    rows.
  - `web/public/`: the files served under their own names as they are: `service-worker.js` (keeps
    the page on the device, shows the notification a push describes and, on a tap, brings the board
    up where it points), `manifest.webmanifest` (with which a board added to the Home Screen from a
    secure address opens as an app of its own), `deploy-hub.user.js` (the userscript that adds a
    "Send to deploy-hub" button to GitHub pull requests), the favicon in plain and badged form as SVG
    with the rasters generated from it by `scripts/render-rasters` (the ICO that browsers request
    unasked, the phone home-screen icon and the icons that the manifest names), `symbols.ttf` and
    `symbols-v2.ttf`, links to the fonts in `vendor/nerd-fonts/` and `vendor/nerd-fonts-2/`, and
    `symbols-v2-licences.txt`, a link to the licences of the second.
  - `web/build/`: the two plugins of the page build (the development server, and further views for
    a test), the comment that puts a package's licence into the page, and the licence check of the
    page's packages.
  - `web/tests/`: the page's tests, see [Running the tests](#running-the-tests).
- `docs/`: what the board does, by subject, as the README's list of documents has it, with the
  pictures of the README in `docs/images/`.
- `docs/custom-views.md`: how a custom view is made and the only definition of the view contract.
- `docs/initiative-plan.md`: the plan of an initiative and what the server answers of it.
- `docs/internals.md`: how the parts of the board work inside, for whoever changes the code, with
  `docs/internals/page.md` on the page and `docs/internals/tests.md` on the checks, the lints and the
  tests.
- `bin/agent-board`: a shim that runs `.bin/agent-board`, the CLI that sessions and their hooks
  call.
- `crates/`: the Cargo workspace that builds the `agent-board` binary: `board-core` (the board's
  model and storage), `board-server` (the HTTP server), `board-session-host` (the session host:
  runs a program on a pseudo-terminal, passes the launching terminal, where there is one, through to
  it, keeps what a terminal that joins later needs to show the screen (a mode ledger and a snapshot)
  and serves the session's control socket to several viewers), `board-desktop` (the desktop the board
  opens session windows on: the umbriel client, running a program with a deadline, the user manager's
  environment, the terminal command, the placement of a window and the signal of the user's presence),
  `board-noctalia` (the files of the Noctalia plugin, which the binary carries) and `board-cli` (the
  executable: it builds the one `agent-board` binary, with the commands of sessions as well as
  `serve`, `install` and `cleanup`).
- `vendor/vt100/`: a patched copy of the `vt100` crate 0.18.1, used through `[patch.crates-io]` in
  `Cargo.toml` and kept out of the workspace. It fixes the cursor after a scroll region is set
  (DECSTBM homes it, and an invalid region is ignored;
  https://github.com/doy/vt100-rust/pull/60), and it adds read access to the main screen's
  scrollback, rows and cursor (`Screen::main_scrollback_rows_formatted`, `main_rows_formatted` and
  `main_cursor_position_formatted`), which a shell's snapshot is made from. It is removed once an
  upstream release has both.
- `vendor/nerd-fonts/`: the Nerd Fonts symbols-only font (v3.5.1, "Symbols Nerd Font Mono"), unmodified
  and served to the page as a fallback font of the terminal, so the icons of a status line or prompt
  show on a device that has no Nerd Font. Its README has the version, the checksums, the
  rule for updating it and the licence of every glyph set it bundles; `LICENSES.txt` beside it
  holds the licence texts.
- `vendor/nerd-fonts-2/`: a subset of the symbols-only font of Nerd Fonts 2.3.3, U+F534 to U+F8FF,
  from Material Design Icons. The page serves it after the font above, so the padlocks and other
  symbols of the older Nerd Fonts 2 show too. Its README has the version, the checksums and how it was
  made; its notices are served at `/symbols-v2-licences.txt`.
- `noctalia/agent-board/`: the plugin that shows the board [on the Noctalia bar](noctalia.md),
  in Luau.
- `scripts/build`: builds the page and the binary and places the binary at `.bin/agent-board`.
- `scripts/page-pictures.mjs`: takes pictures of the page on a throwaway board of made-up sessions;
  `scripts/lib/` starts that board, for this script, the next one and the browser tests.
- `scripts/press-speed.mjs`: measures how soon the page shows a press, on such a board with a large
  session, and fails when a kind of press is over its limit. Run it on an otherwise idle computer.
  With `--scroll` it also counts the frames of a scroll under the bar of places, blurred and solid,
  and those over 33 ms.
- `scripts/render-rasters`: generates the favicon's rasters and the app's icons.
- `scripts/check-docs.mjs`: checks the links of the documents and, given a binary, the commands they
  name.
- `tests/support.py`: the Python fixture that `deploy-watch`'s tests load to run a real board; it
  starts the board with `bin/agent-board serve`, and its `make_hub(sid)` makes a session the
  accepted deploy hub. Every board test is in Rust, except the page's, which are in `web/tests/`.
- `rust-toolchain.toml`, `Cargo.toml`, `Cargo.lock`, `clippy.toml`, `deny.toml`: the Rust toolchain
  and workspace configuration.

## Prerequisites

On the host:

- `rustup`, which installs the pinned toolchain from `rust-toolchain.toml` on the first build.
- systemd with user services (`systemctl --user`), which runs the board server; `install` checks it.
- `setsid`, which the board uses to start lifelines detached.
- `jj`, for the update procedure below.
- `git` 2.45 or later, on the server's `PATH`, which the board server runs for [the changes of tasks
  and phases](initiatives.md#the-changes-of-tasks-and-phases).
- Python 3, only for the tests of skills that use the Python fixture (`deploy-watch`).
- Node 22.12 or later with npm, and access to the npm registry (`registry.npmjs.org`), to build the
  page and so the board. The browser tests and the picture script also need Playwright's Chromium:
  `npx playwright install --only-shell chromium` in `web/`.
- `gh`, optional, for the state and checks of the pull requests on the board (see [State and
  checks](items.md#state-and-checks)) and of the pull requests and commits of an initiative's plan (see
  [What it asks GitHub](initiatives.md#what-it-asks-github)). The board server runs it, so it has to be on the
  server's `PATH` and logged in (`gh auth login`) as the user the server runs as. The service's
  `PATH` is the user manager's, which may differ from your shell's; a `PATH=` line with the whole
  value in the environment file (see [The board service](updating.md#the-board-service)) sets another.
- Noctalia 5.4 or newer and `xdg-open`, optional, for the widget [on the Noctalia
  bar](noctalia.md).

## Building

```sh
scripts/build
```

The script first checks that `rustup`, npm and a new enough Node are there. It then installs the
page's packages (`npm ci --ignore-scripts`) and builds the page (`npm run build`) in `web/`, builds a
static (musl) release binary with the pinned toolchain and places it atomically at `.bin/agent-board`
in the checkout the script lives in. `bin/agent-board` runs that file, and the built page, with the
userscript and the symbols fonts, is embedded in it, so rebuild after changing any of them.

The board says of each file whether a browser may keep it. The page's script and stylesheet, under
`/assets/`, have a hash of their content in their names and are kept for good, so a new build is
picked up by the new names. The page's document (`/`) and the symbols fonts (`/symbols.ttf` and
`/symbols-v2.ttf`) are each sent with an `ETag` of its content and `Cache-Control: no-cache`: the
browser asks every time and downloads the file again only when it has changed. Everything else,
every answer below `/api/` included, is sent with `Cache-Control: no-store`. Over https the page also
keeps itself on the device, see [What the device keeps](phone-and-network.md#what-the-device-keeps).

To build the sources of one checkout and place the binary into another, for example from a separate
workspace into the default checkout, pass `--into`:

```sh
scripts/build --into ~/code/agent-board
```

Replacing the binary never restarts anything. The running service keeps running the old binary until
it is restarted: `install` restarts it, or run `systemctl --user restart agent-board.service`.

## Changing the look

The page's colours, spaces, type sizes and fixed sizes are custom properties in
`web/src/styles/tokens.css`, the dark theme's colours among them; the other stylesheets take them
from there.
Nearly every corner comes from one of five properties: `--r` (12 px) rounds a surface, `--r-s` (10 px) a
control or a box inside one, `--r-x` (6 px) a small label or a bar, `--r-key` (6 px) a key of the key
row, and `--r-pill` (22 px) the message field, its two buttons and a switch. With "Corners" set to
Square, `data-corners="square"` on `<html>` makes all five zero. The floating bar of the places has two of its own, `--places-radius`
(28 px) and `--places-mark-radius` (24 px, the button of the current place), which "Square" makes 6
and 2 px; the message button and the box it opens are rounded as the bar is. `--radius-round` gives its round ends to what is round in both: a count
and a phase's number in its box. The state dots are drawn round.

The colours follow the system's scheme until "Theme" is set to Dark or Light, which `data-theme` on
`<html>` says. The larger sizes for a finger stand under `@media (pointer: coarse)` alone.

The order of the layers is declared at the top of `tokens.css`: `tokens`, `base`, `layout`,
`components`. A rule of a later layer wins over one of an earlier layer whatever their selectors.
The terminal emulator's `xterm.css` stays outside the layers, so its rules win over all four.

The server carries the built page in its binary: build it again to see a change on the installed
board. While working on the page, `npm run dev` serves it from its sources and passes its `/api`
requests to the board that `BOARD_ADDRESS` names:

```sh
cd web
npm ci --ignore-scripts
BOARD_ADDRESS=http://127.0.0.1:8000 npm run dev
```

It listens on `127.0.0.1` only and refuses an address with port 7433, the live board's. It knows the
live board by that port alone, so never name another address that leads to it, such as an https
address without a port that forwards to the live board. For a board to develop against,
`node scripts/page-pictures.mjs --serve` keeps a throwaway board of made-up sessions running and
prints its address.

## Running the tests

The commands, for one crate and for everything before a push, are in
[Checks, lints and tests](internals/tests.md#checks).

Every cargo command that compiles the server needs the page build (`web/dist`) first, in each
checkout. A debug build reads the page from `web/dist` on disk, so build the page again after
changing it.

Every Rust test runs its own server on a free port with a temporary state directory and home, so none
touches a running board. No test runs the real `systemctl`; they use a stand-in service named
`board-test.service`. No test runs the real `gh`. No test opens a window or reaches a window manager
or the user manager: the tests of starting a session run the board server on a stand-in desktop.

`npm test` runs the tests in `web/tests/unit/` with Vitest, with no server and no browser: the rules
of `web/src/rules/` and `web/src/views.ts`, the view modules, the requests of `web/src/server.ts`,
the remembered values and records of `web/src/stores/`, the service worker, the userscript, the
development server, the licence check, the version of xterm.js, the page build, and rules about the
page's sources, such as that the server is asked, the WebSocket opened and the browser's storage read
and written each in one place, that no stylesheet but `tokens.css` writes a colour or a type size of
its own, that every corner comes from the corner properties, the round one only for what is round,
and that `index.html` holds one script of its own, which sets the chosen look. `npm run check` type-checks the TypeScript, also against the samples of what
the server sends in `web/tests/fixtures/payloads/`, which a test of `board-server` keeps equal to its
answers.

`npm run test:browser` runs `web/tests/browser/` with Playwright in Chromium, at the sizes of a desk
and a phone, on a throwaway board of made-up sessions. It runs `target/debug/agent-board`, or the
binary that `BROWSER_SUITE_BINARY` names. One of its tests builds the page with a custom view the
board does not ship, written from `docs/custom-views.md`, and checks that it gets the frame of a view.
It needs the browser once: `npx playwright install --only-shell chromium` in `web/`.

`node scripts/page-pictures.mjs --out <directory>` takes pictures of the page on such a board, with
a built binary (`target/debug/agent-board` unless `--binary <path>` names another) and the Playwright
of `web/`. `--help` lists its options and `--serve` only keeps the board running, which needs no
Playwright. `--readme` takes the pictures that the README shows, into `docs/images/`; take them again
when the page looks different.
