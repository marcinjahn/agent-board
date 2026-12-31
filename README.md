# agent-board

agent-board is a live page that shows what you owe each Claude Code session: pull requests to
merge, decisions to make, things only you can do. It also shows what a session wrote to you to read,
its [reports](#reports). One local server holds the boards of all sessions, and agents read and write
them through the `agent-board` command.
This repository holds the server and the tools that build and install it.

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
    - `storage-carry-over.ts`: copies once the values the browser remembers for the page from the
      keys of the board's earlier name to the present ones.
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
  rule for updating it and the licence of every glyph set it bundles (a mix of MIT, Apache 2.0,
  CC BY 4.0 and OFL 1.1, and one set that upstream lists as unlicensed).
- `vendor/nerd-fonts-2/`: a subset of the symbols-only font of Nerd Fonts 2.3.3, U+F534 to U+F8FF,
  from Material Design Icons. The page serves it after the font above, so the padlocks and other
  symbols of the older Nerd Fonts 2 show too. Its README has the version, the checksums and how it was
  made; its notices are served at `/symbols-v2-licences.txt`.
- `noctalia/agent-board/`: the plugin that shows the board [on the Noctalia bar](#on-the-noctalia-bar),
  in Luau.
- `scripts/build`: builds the page and the binary and places the binary at `.bin/agent-board`.
- `scripts/page-pictures.mjs`: takes pictures of the page on a throwaway board of made-up sessions;
  `scripts/lib/` starts that board, for this script, the next one and the browser tests.
- `scripts/press-speed.mjs`: measures how soon the page shows a press, on such a board with a large
  session, and fails when a kind of press is over its limit. Run it on an otherwise idle computer.
  With `--scroll` it also counts the frames of a scroll under the bar of places, blurred and solid,
  and those over 33 ms.
- `scripts/render-rasters`: generates the favicon's rasters and the app's icons.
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
  and phases](#the-changes-of-tasks-and-phases).
- Python 3, only for the tests of skills that use the Python fixture (`deploy-watch`).
- Node 22.12 or later with npm, and access to the npm registry (`registry.npmjs.org`), to build the
  page and so the board. The browser tests and the picture script also need Playwright's Chromium:
  `npx playwright install --only-shell chromium` in `web/`.
- `gh`, optional, for the state and checks of the pull requests on the board (see [State and
  checks](#state-and-checks)) and of the pull requests and commits of an initiative's plan (see
  [What it asks GitHub](#what-it-asks-github)). The board server runs it, so it has to be on the
  server's `PATH` and logged in (`gh auth login`) as the user the server runs as. The service's
  `PATH` is the user manager's, which may differ from your shell's; a `PATH=` line with the whole
  value in the environment file (see [The board service](#the-board-service)) sets another.
- Noctalia 5.4 or newer and `xdg-open`, optional, for the widget [on the Noctalia
  bar](#on-the-noctalia-bar).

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
keeps itself on the device, see [What the device keeps](#what-the-device-keeps).

To build the sources of one checkout and place the binary into another, for example from a separate
workspace into the default checkout, pass `--into`:

```sh
scripts/build --into ~/code-private/agent-board
```

Replacing the binary never restarts anything. The running service keeps running the old binary until
it is restarted: `install` restarts it, or run `systemctl --user restart agent-board.service`.

A binary from before (one whose `--help` still lists `toggle`) is not replaced while a controllable
session or a shell runs. The script builds, then names each of them with its state, leaves the old
binary in place and exits with a failure. End each with the commands it prints, which name the newly
built binary, and run it again. Any later binary is replaced whether sessions run or not.

## Installing

The board runs from `~/code-private/agent-board`. Run this once on the host, never inside an
agent cage, where it refuses to run:

```sh
~/code-private/agent-board/.bin/agent-board install
```

Before anything changes it checks that systemd user services (`systemctl --user show-environment`)
are available; if they are not, it stops there. It also stops there while any controllable session
runs, one that does not answer or cannot be read included: it names each with its state, and changes
nothing until you have ended them (`agent-board kill <name>`, or `agent-board kill --force <name>`
for one that does not answer). Then it does the following:

1. Points the `deploy-watch` skill's test support (`~/.claude/skills/deploy-watch/tests/support.py`)
   at the checkout's `tests/support.py`, the Python fixture, by its absolute path.
2. Removes from `~/.claude/settings.json` the four hooks that earlier versions of `install` added:
   `relink`, `ended`, `register` and `instruction`. Only a command exactly as an earlier `install`
   wrote it is removed; the rest of the file is left as it was. A hook that names another
   checkout's path is not recognised and stays.
3. Removes `~/.claude/skills/board` when it is a link to this checkout, and otherwise leaves it as it
   is and says so.
4. Writes the unit `~/.config/systemd/user/agent-board.service` (under `$XDG_CONFIG_HOME` when it
   is set) and creates the environment file `~/.config/agent-board/agent-board.env` when there
   is none, with every setting commented out (see "Opening the board on a phone"). An existing
   environment file is never overwritten.
5. Reloads systemd, enables the unit, and stops a board server that the unit does not run, waiting
   until it no longer answers and its state directory is free.
6. Restarts the unit and waits until the board answers.

It is safe to run again, and every later run restarts the unit, which is how a new build goes live.
The board then runs as `agent-board.service` on the same port (7433) and with the same state
directory (`~/.claude/agent-board`).

An install made under the name `session-board` is carried over by `install`: it renames the service,
the environment file with its settings and the state directory (one you put elsewhere stays where it
is), and keeps copies of the old environment file and unit in
`~/.claude/agent-board-before-<date and time>`. The old command, the old names of the settings and
the old state path go on working for now. As before every `install`, end the running sessions
and shells first.

### The board service

- Status: `systemctl --user status agent-board.service`.
- Logs: `journalctl --user -u agent-board.service`. A server started by hand with
  `agent-board serve` logs to its standard error.
- Settings go into the environment file `~/.config/agent-board/agent-board.env`; then run
  `systemctl --user restart agent-board.service`.
- The service restarts by itself after a crash and after `POST /api/shutdown`.
- On the host, an `agent-board` command that needs the board server starts the service when the
  server does not answer. Inside a cage it only talks to the server, and fails with a message naming
  the service.
- `AGENT_BOARD_SERVICE` names the service explicitly. A process with its own `AGENT_BOARD_STATE`
  or `AGENT_BOARD_PORT` and no `AGENT_BOARD_SERVICE` never starts, stops or restarts a service;
  run `agent-board serve` for such a board, which runs a server in the foreground. That is about
  service control only: any board server reads the user manager's environment
  (`systemctl --user show-environment`) when a session is started from the page (see
  [Starting a session from the page](#starting-a-session-from-the-page)).
- `AGENT_BOARD_PROJECTS_DIR`: Claude Code's projects directory, where the board looks for session
  titles (see [Session titles](#session-titles)). The default is `~/.claude/projects`; the service
  unit does not change.
- `AGENT_BOARD_TERMINAL`, `AGENT_BOARD_WINDOW_MANAGER`, `AGENT_BOARD_SESSION_OUTPUT`,
  `AGENT_BOARD_CAGE_WORK_ROOTS` and `AGENT_BOARD_START_WINDOW` are the settings of starting a session
  from the page (see [Settings of starting a session](#settings-of-starting-a-session)). `install`
  lists them, commented out, in a new environment file.
- `AGENT_BOARD_DEPLOY_OWNERS` and `AGENT_BOARD_DEPLOY_HUB_*` are the [settings of the
  deploys](#settings-of-the-deploys). `install` lists them, commented out, in a new environment file.
- `AGENT_BOARD_PUSH_NOTIFICATIONS`: `1`, `true` or `yes` turns [push
  notifications](#push-notifications) on; `0`, `false`, `no` or no value leaves them off; any other
  value stops the server with a configuration error.
- `AGENT_BOARD_AWAY_AFTER_SECONDS`: after how many seconds without input you count as away, for push
  notifications: a whole number from 1 to 86400, 120 by default.
- `AGENT_BOARD_PRIVATE_DIR`: the absolute path of the private directory, with the push key, the
  subscriptions, their switches for reports and the list of paired devices, `~/.local/state/agent-board` by default. A server
  with its own `AGENT_BOARD_STATE` needs its own `AGENT_BOARD_PRIVATE_DIR` for push notifications
  and pairing; without it push notifications stay off, and the routes of paired devices answer 409
  naming the variable. It also cannot read the working files of [a task's
  changes](#the-changes-of-tasks-and-phases); commits are still read.
- `AGENT_BOARD_USAGE`: `1`, `true` or `yes` turns reading the [usage of your Claude
  subscriptions](#usage-of-claude-subscriptions) on; `0`, `false`, `no` or no value leaves it off;
  any other value stops the server with a configuration error.
- `AGENT_BOARD_USAGE_COMMAND`: the program that reports the usage, `cswap` by default: an absolute
  path, or a name looked up on the server's `PATH`.
- `AGENT_BOARD_USAGE_REFRESH_MINUTES`: the minutes from one reading to the next, a whole number, 5
  by default and at least 4. A wrong value does not stop the server: a number under 4 is taken as 4,
  anything that is not a whole number as 5, and with usage on the log says so.
- `AGENT_BOARD_USAGE_WARN_PERCENT`: from which used share the page shows a subscription as [nearly
  used up](#nearly-used-up-and-used-up), a whole number from 1 to 100 without a `%` sign, 80 by
  default. Any other value stops the server with a configuration error, with usage on or off.
- `AGENT_BOARD_TASK_ACTIVITY`: `full`, the default, keeps the paths of edited files and the command
  text for the timeline of an initiative's task; `off` drops both as they arrive, keeps no timeline
  file and removes those there are. `off` also switches [the changes of tasks and
  phases](#the-changes-of-tasks-and-phases) off, and a phase's row no longer says that nothing has
  worked on it. Any other value stops the server with a configuration error.
- `AGENT_BOARD_CHANGES_DENY`: more files whose content those changes never show, as name patterns
  with `*`, separated by commas, such as `*.vault,private/`. It only adds to [the deny
  list](#the-changes-of-tasks-and-phases). A pattern that ends in `/` names a directory; a `/`
  anywhere else stops the server with a configuration error.
- `AGENT_BOARD_TAG_EDGE`: the [tag edge in a terminal](#the-tag-edge-in-a-terminal), on when unset.
  `0`, `false` or `no` switches it off: after a restart of the server no session is given its tag to
  draw, so the line leaves every terminal of a tagged session that the server reaches. The page keeps
  showing the tags. `1`, `true` and `yes` leave it on, and any other value stops the server with a
  configuration error.

The server reads its settings when it starts. A new environment file from `install` lists, commented
out, the four settings of usage, the first two of the three of push notifications,
`AGENT_BOARD_TASK_ACTIVITY` and `AGENT_BOARD_CHANGES_DENY`.

#### Pairing and callers

A caller of the board can show which kind of caller it is: a session by its session key, which
`agent-board launch` gives to the session it starts (`CLAUDE_AGENT_BOARD_SESSION_KEY`), a paired
device by its device token, and you by the owner's channel. That channel is a Unix socket which the
server opens in the runtime directory, `$XDG_RUNTIME_DIR/agent-board/owner-<port>.channel`. A server
that finds no runtime directory warns once and runs without it. `cleanup`, the `push` commands and
the commands below use it; the ones below never start the server:

```sh
agent-board pair [--name <name>]     # a pairing code for a new device
agent-board devices                  # the paired devices, and when each was last used
agent-board devices revoke <name>    # end a device's pairing
agent-board callers                  # who has called the board, and what would be refused
```

A pairing code pairs one device, within 10 minutes, and at most 5 can wait at once. The device
trades it for its device token at `POST /api/pairing-codes/redeem`; the board's page does not do
this yet. A paired device can also make pairing codes, list the devices and revoke them, over the
port. `callers` shows what the server has counted since it started, which it keeps in memory only.
When the server does not take one of these commands over the owner's channel, the command says to
update the board server or restart it.

### Opening the board on a phone

By default the board listens on `127.0.0.1` only. To open it from a phone on your LAN, add the
settings to the environment file `~/.config/agent-board/agent-board.env`, for example:

```sh
AGENT_BOARD_LISTEN_ADDRESSES=192.168.1.20
AGENT_BOARD_HOST_NAMES=laptop.lan
```

- `AGENT_BOARD_LISTEN_ADDRESSES`: extra IP addresses (IPv4 or IPv6) to listen on, separated by
  commas or spaces. Every listener uses the board's port (7433). An entry that is not an IP address
  stops the server with a configuration error naming the variable.
- `AGENT_BOARD_HOST_NAMES`: extra names the board may be opened under, for example one your router
  provides or a MagicDNS name. `<host name>.local` and the bare host name of the machine are
  accepted without being listed (see [Local name and QR code](#local-name-and-qr-code)). Letters,
  digits, `-` and `.` only.

Then run `systemctl --user restart agent-board.service` and open `http://192.168.1.20:7433/` on the
phone. If the host runs a firewall, it may need to allow the port.

To see the result, check the journal (`journalctl --user -u agent-board.service`), which shows
`listening on http://<address>:7433/` for each address that is up. The board page also lists the
addresses under "This board" in its settings (see [On a desk and on a
phone](#on-a-desk-and-on-a-phone)), a row each, and says which is not listening yet.
`GET /api/addresses` returns the same as JSON. Each entry has a `class` (`private`, `tailnet` or
`public`), and the top level has `publicAddressesAllowed` and `wildcardConfigured`. The entry for
the local name has a `nameCheck`, an entry that can go on a phone has a `qrCode`, and at most one
entry has `phoneLink: true`; [Local name and QR code](#local-name-and-qr-code) explains them. The
other fields are unchanged.

An address that is not on this machine yet, for example before the network is up after login or on
another network, is retried every 2 seconds, and the journal says `cannot listen on <address>:7433
yet: <reason>; trying again every 2 s`. It never stops the board from serving on loopback.

To listen on every interface, write `0.0.0.0` (all IPv4 interfaces, loopback included) or `::` (all
IPv6 interfaces) explicitly; the board never does it on its own. The `Host` header check accepts
`127.0.0.1`, `localhost`, each configured listen address, each host name, the local name and the
bare host name, with the port; a name of `AGENT_BOARD_HOST_NAMES` also without it, unless it is an
IP address or `localhost`. Names match in any letter case; addresses match exactly.
It does not accept `0.0.0.0` or `::` as a name, so with them you must list the address the phone
uses: under `0.0.0.0`, its IPv4 address in either `AGENT_BOARD_LISTEN_ADDRESSES` or
`AGENT_BOARD_HOST_NAMES`; under `::`, its IPv6 address in `AGENT_BOARD_LISTEN_ADDRESSES`, because
host names accept no `:`. An address listed next to `0.0.0.0` or `::` is served through that socket
and gets no socket of its own. An IP address given in `AGENT_BOARD_HOST_NAMES` is classified like
a listen address (see below); a public one gets no link on the page.

The Control view's terminal WebSocket checks its `Origin` header against the same names and
addresses; an `https` origin is accepted for the names of `AGENT_BOARD_HOST_NAMES` only (see
[Security](#security)).

`install` creates the environment file only when there is none, and never changes an existing one.
If your file is older, add the lines by hand. A fresh file has them commented out.

The board has no authentication, so read [Security](#security) before you do this.

#### Address classes and the public-address refusal

The board sorts every address into one of three classes:

- A **private address** is loopback, one of the private IPv4 ranges (`10.0.0.0/8`, `172.16.0.0/12`,
  `192.168.0.0/16`), an IPv4 or IPv6 link-local address (`169.254.0.0/16`, `fe80::/10`), an IPv6
  unique-local address (`fc00::/7`) or an address in the shared range `100.64.0.0/10`.
- A **tailnet address** is a private address in the shared range `100.64.0.0/10` or in Tailscale's
  IPv6 range `fd7a:115c:a1e0::/48`.
- Every other address is a **public address**.

An IPv4-mapped IPv6 address counts as the IPv4 address inside it.

The board refuses public addresses by default:

- A public address listed in `AGENT_BOARD_LISTEN_ADDRESSES` is not bound. The page and
  `GET /api/addresses` show it as "not served, public address".
- Under `0.0.0.0` or `::`, a connection that arrived on a public address is closed before any request
  is read, for every route including the page.
- The server logs a warning for each.

Many networks give the machine globally routable IPv6 addresses, and `::` would otherwise put the
board on them; the refusal covers that.

`AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES` lifts the refusal. `1`, `true` or `yes` lift it; `0`, `false`,
`no` or no value keep it; any other value stops the server with a configuration error. Nothing else
lifts it. Even then, a public address never gets a link on the page. While it is lifted, the page
shows a warning, and it shows another whenever `0.0.0.0` or `::` is configured ("listens on every
network this machine joins").

The refusal does not protect you on an untrusted network. A laptop on a cafe, hotel or office network
gets a private address there too, so a wildcard exposes the board, with no authentication, to
everyone on that network. List the specific addresses you need instead of `0.0.0.0` or `::`.

If you listened on a public address, or reached the board on one through a wildcard, the board no
longer serves it there until you set `AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES=1`. Boards on loopback and
private addresses are not affected.

### Local name and QR code

The board reads the machine's host name when it starts (the kernel host name; with a full name such
as `pc.example.com`, its first label) and accepts two names without any setting:

- the local name, `http://<host name>.local:7433/`;
- the bare host name, `http://<host name>:7433/`.

Nothing is written to the environment file. Names in the `Host` header match in any letter case, and
these two need the port unless you also list them in `AGENT_BOARD_HOST_NAMES`. A host name
that is not a valid DNS name, and `localhost`, give no
local name. After renaming the machine, run `systemctl --user restart agent-board.service`.

The board publishes nothing through mDNS. The name is answered by the PC's own mDNS responder, which
is Avahi on Fedora and most Linux desktops, and the board never needs root.

The board checks that the local name really leads to it. It sends its own one-shot mDNS query for
the name from each private IPv4 address it listens on, not from loopback, tailnet, IPv6 or wildcard
addresses, and compares the answers with those addresses. It checks at start, every 5 minutes, and
when the page asks for the addresses while the last result is more than a minute old or the
addresses changed. It never delays start-up or a request. The result is the `nameCheck` of the
local-name entry in `GET /api/addresses`:

- `pending`: no result yet.
- `passed`: the name answered with one of the board's addresses.
- `other addresses`: the name answered, but only with other addresses. This happens when the
  responder renamed the machine to `<host name>-2` after a name conflict.
- `not answered`: nothing answered.

That query stays on the local link. Beyond the local networks the board itself connects only to send
[push notifications](#push-notifications), to Apple's or Google's push service, and only when they
are on. The `gh` it runs reaches GitHub (see [Security](#security)).

The local-name entry exists only when the board listens on a private IPv4 address other than
loopback and tailnet addresses. In `GET /api/addresses`, every entry that can go on a phone has a
`qrCode`, a relative path to its QR code: the local name, each listening private or tailnet listen
address other than loopback, and each host name with a link. `GET /api/qr?address=<entry address>`
returns that code as an SVG drawn by the board, with nothing loaded from the internet, and 404 for
anything else, such as a wildcard, a public address or an address the board does not serve.

The phone link is the local name when the name check passed. Otherwise it is the first listening
private address that is neither loopback nor a tailnet address, otherwise the first listening
tailnet address, otherwise there is none. The local name is never used for a tailnet address. At
most one entry has `phoneLink: true`.

On a computer with a mouse or trackpad, the label "This board" in the settings ends with "Open on
phone" when there is a phone link; with loopback only there is none, and a touch screen never shows
it. It opens
a panel with the QR code and the link as text, with a Copy button. With more than one link, buttons
switch between the local name, each listening private address and each configured host name. Under
the local name the panel says "If this does not open on your phone, use the address instead." When
the name check did not pass, one line says so and points here, and the code shows the address. A
tailnet address is labelled as reachable wherever that network reaches. Some phones, older Android
versions among them, do not resolve `.local` names and the board cannot detect that; use the switch
and scan the address instead.

#### When the local name does not answer

The panel's line says when the name check did not pass. On the PC,
`avahi-resolve -n <host name>.local` shows whether the name resolves, and
`systemctl status avahi-daemon` whether the responder runs. If it does not, enable it once, which
needs root:

```sh
sudo systemctl enable --now avahi-daemon
```

On Debian or Ubuntu, install it first with `sudo apt install avahi-daemon`. The firewall must allow
mDNS (UDP 5353); on Fedora, if the zone does not already allow it:

```sh
sudo firewall-cmd --permanent --add-service=mdns && sudo firewall-cmd --reload
```

After that, the board notices within a couple of minutes while its page is open, or at the next
5-minute check.

#### Home-screen shortcut

Open the local name's URL on the phone and add it to the home screen from the browser's menu. The
shortcut shows the board's icon and keeps working when the PC's address changes, because it uses the
name. At this plain `http` address it is a bookmark: no app is installed. Added from the https
address of [tailscale serve](#over-tailscale-serve), the board opens from the Home Screen as an app of
its own, which an iPhone needs for [notifications](#notifications-on-a-phone), and also while the PC
is not reached.

#### What the device keeps

**The kept page.** At an https address, and at `localhost` or `127.0.0.1` on the PC, the browser keeps
the page's files: the document with its script and stylesheet, the fonts, the icons and the manifest.
An opened page is asked of the board first. When the board does not answer within a second, or a
proxy answers that it is down, the kept page opens instead.

**An update shows by itself.** You reload nothing by hand and clear nothing on the device. When the
page opens, when you come back to it, when the board answers again after being away and about every
minute while it is in sight, the page compares itself with the one the board serves, and reloads once
if they differ. So a page that opened from the device because the board was slow becomes the new one a
moment later, and one that stays in sight all day follows an update within about a minute. The device
replaces its kept page only when all files of the new one have arrived whole. The reload waits:

- while the page is hidden;
- while the field you are in, other than the terminal, has text in it;
- while you have a draft of an answer to an item that is open and has no answer yet, or whose form
  to change the answer is open;
- while a message for a session that can still take messages is a draft, or is shown as failed, not
  confirmed or not known to have arrived, and while a message is being sent;
- while images wait to be sent to a session whose terminal the Control view can still show, and
  while images are being made ready or sent;
- while the form of a new session, the settings, a menu or a sheet is open;
- while something you pressed is being carried out;
- for 10 seconds after a key in the terminal.

Other text that you have not sent, such as a message for a session that takes none any more, is lost
when the page takes up a new version.

**The kept board.** The browser also keeps the last board it read, with the time of the reading, in
its storage for the board's address, under `agent-board.kept-board.` and the page's path. It is the
text of the board's reply (`GET /api/board`) and holds no more than the page received: the sessions
with their titles and items, but no terminal, no report's text and no initiative's plan. Opening the
page shows it until the board answers, with its age ("Last read … ago"). Until then the session's
header says the state without how long it has lasted, and where the line is short of room the words
beside the age are shortened, never the age. The kept board is written at the first read, every 30
seconds and when you leave the page. Anyone who can open the browser on that device can read it, also
without the board. Nothing else that the board answers is kept.

**While the board is not reached,** from the first read that fails or that has no answer for 10
seconds, a phone says "Reconnecting…", and a desk shows a note with the command that starts the board
server. You can read what is there and go on writing, and drafts stay. Buttons that would change
something are off, with "The host is not reached." as the reason, and nothing you press is sent
later. The same holds for the message box: nothing is sent and nothing is kept to be sent later, what
you wrote stays in its field, and a message that failed stays as it is, with its "Send again" off.
What only opens something, such as "Open Control", can still be pressed. All of it works again after
the next read, without a reload.

**At a plain `http` address** other than `localhost`, such as the local name, browsers allow no
service worker. The page then does not open without the board, and there are no push notifications and
no app. An open page still takes up a new version by itself, and the kept board is there too.

### Reaching the board over Tailscale

Tailnet addresses are private, and the board never refuses them; that is fixed, not a setting. To
reach the board from a device in your tailnet:

1. Find the machine's Tailscale address: `tailscale ip -4`, a `100.x.y.z` address.
2. Add it to `AGENT_BOARD_LISTEN_ADDRESSES` in the environment file, for example
   `AGENT_BOARD_LISTEN_ADDRESSES=192.168.1.20,100.101.102.103`.
3. Run `systemctl --user restart agent-board.service`, and open `http://100.101.102.103:7433/`.

Nothing adds the address automatically, and the board does not detect or call Tailscale. If Tailscale
starts after the board, the address shows as "not listening yet" and is served once it can be bound;
the board retries every 2 seconds.

The machine's short name works without configuration: `http://<host name>:7433/` is accepted
because the bare host name is, and Tailscale's short name is the host name, unless the machine was
renamed in Tailscale. The full MagicDNS name (`<machine>.<tailnet>.ts.net`, shown by
`tailscale status` or the admin console) and the short name of a renamed machine go into
`AGENT_BOARD_HOST_NAMES`, for example `AGENT_BOARD_HOST_NAMES=mypc.tail1234.ts.net`.

The "Open on phone" panel offers the tailnet address with its own QR code, never the local name for
it. Its default code prefers the local network.

Listening on a tailnet address makes the board reachable from outside your local network, from
wherever a device of the tailnet is. There is still no authentication, so tailnet membership is the
only barrier: every device and user in the tailnet, and anyone the tailnet or this machine is shared
with, can read and drive every session.

The range `100.64.0.0/10` is not only Tailscale's. Other services use it too, for example Cloudflare
WARP, or a provider's carrier-grade NAT that hands out such an address directly. The board cannot
tell them apart from the number and does not try, so an address in that range is served whoever it
belongs to, when you list it or when a wildcard is configured. With explicit listen addresses only
the listed one is served, which is the setup to use.

#### Over tailscale serve

`tailscale serve` can put https in front of the board: it serves it at the machine's tailnet name,
with a certificate from Tailscale. The board itself still speaks plain HTTP. A phone needs this
address for [notifications](#notifications-on-a-phone).

Put the full name in `AGENT_BOARD_HOST_NAMES`, for example
`AGENT_BOARD_HOST_NAMES=mypc.tail1234.ts.net`, and run
`systemctl --user restart agent-board.service`. `AGENT_BOARD_LISTEN_ADDRESSES` is not needed for
this. Then serve the board on one of two https ports; any other is refused:

```sh
tailscale serve --bg --https=7433 http://127.0.0.1:7433   # https://mypc.tail1234.ts.net:7433/
tailscale serve --bg --https=443 http://127.0.0.1:7433    # https://mypc.tail1234.ts.net/
```

On Linux this may need `sudo`, or your user set as Tailscale's operator. On the board's port, serve
needs that port on the machine's tailnet address, so it clashes with a board that listens on that
address, on `0.0.0.0` or on `::`; then use 443.

- There is no sign-in: every device and user of the tailnet can read and steer every session.
- `agent-board cleanup` works on the machine itself only.
- Never use `tailscale funnel`: it puts the board on the public internet.
- Never use `--tcp` or `--tls-terminated-tcp`: they pass raw bytes on from loopback, so the board
  cannot tell a device of the tailnet from a program on this machine.
- Do not use the board where `tailscaled` runs in userspace networking mode
  (`--tun=userspace-networking`). There, whenever serve is not serving the board's own port (serve
  on 443 only, or turned off), a device of the tailnet that the access rules allow reaches the board
  on that port and can pass for a program on this machine.

If the page answers "open the board at http://127.0.0.1" at one of the two addresses, check the
setting and restart the board. The journal names each refused name and the setting, once for each
name.

### Browser notifications

The board page can raise a browser notification about a live session that is not archived, for six
things:

- an item starts needing you: an open action or decision that is not handed back. "Decision to
  make" or "Action to take", with the item's title. Of several, "3 decisions to make", "3 actions to
  take", or "3 items need you" when they are of both kinds;
- a session is blocked in the terminal: a dialog is open there (see [Dialogs on the
  board](#dialogs-on-the-board)). One notification for one dialog: "Question to answer" with the
  first question, "Plan to approve", or "Permission to give" with the tool and what it wants to run,
  or "Blocked in the terminal" when the board does not know what it asks. A click opens the session's
  Control view when it has one;
- a turn stops on an error of the API: "Stopped on an error", with [the kind of
  error](#the-states) where it is known;
- a turn ends: "Turn ended". Not for a turn you interrupted, one that stopped on an error or a
  session that has just started;
- a session writes a [report](#reports): "Report to read" with the report's title, or "3 reports to
  read", never a report's text;
- a [paused](#pausing-and-silencing-a-session) session works again for two unbroken minutes: "Paused,
  but working again", once in a pause.

The heading of a notification is what it is for, one of the quoted words above. Its text names the
session, followed where there is more to say by a colon and the item's title, the question, what
would run or the kind of error. A silenced session raises none of these, and neither an ended turn
nor a stop on an error is told of while a session has a pause.

[The deploys](#deploys) raise one too, apart from any session, for each thing that calls for you
there: "Deploy waits for your signal", "Deploy failed", "Deploy needs you", "Deploy needs a hub" or,
where something on GitHub asks for one, "Needs a hub: ready to merge" (or "a gate waits", "a run
failed"), "This hub does not read notes" when a deployment has a note that the hub does not read,
and "A session says it is the deploy hub". Its text names the repository and the number of the pull
request, or for a session that says it is the hub reads "Deploys".

Blocked sessions, ended turns and stops on an error need the [hook
set](#what-a-launched-session-reports). There are three switches under "Notifications on this device"
in the board's settings, which the Settings button opens (see [On a desk and on a
phone](#on-a-desk-and-on-a-phone)): "Something needs you" for items, blocked sessions, stops on an
error, paused sessions that work again and the deploys and "A turn ends" for ended turns, both off
until you turn them on, and "A report to read", which is on until you turn it off, also on a device
that already had notifications. It raises nothing until the browser has given its permission. The
browser asks for permission when a switch needs it. The choices are remembered in that browser.
Switching off stops them without changing the browser's permission. Where [push
notifications](#push-notifications) can reach the device, the same switches subscribe it to them.

Of stops on an error: a device with only "A turn ends" on does not hear of them. A session started
before the board was updated to tell the kinds of error apart reports no kind until it is started
again. A subagent that ends on an error of the API is not told of by itself: Claude Code's
documentation names no hook for it, so the board tells only of the session's own failed request,
which follows when the limit is the account's and the session goes on to ask again. Claude Code's
documentation says that it retries transient failures before it shows an error. A failed request of
one of Claude Code's own helper queries may count as a stop of the session. A stop in `claude -p`
mode may be missed.

- What was already so when the page loads does not notify. Each item and report notifies once, and
  again if it is done and later opened again. Several items, or several reports, of one session
  arriving together give one notification with their number.
- Nothing is notified while a board tab is visible, in any window. With several board tabs open,
  each thing notifies once. Clicking a notification brings up the board [where it
  points](#what-a-tap-on-a-notification-opens). There is no sound.
- They need a secure origin: they work at `http://127.0.0.1:7433/` or `http://localhost:7433/` on the
  computer that runs the board, and at an https address (see [Over tailscale
  serve](#over-tailscale-serve)), not over plain HTTP from elsewhere, where the control says why.
  Many phone browsers do not raise them even over https; a phone gets [push
  notifications](#notifications-on-a-phone) instead. Each address is a separate origin to the
  browser, so a board open under two can notify once from each.
- They come only from an open board tab; the board's service worker takes no part in them. [Push
  notifications](#push-notifications) are separate: the server sends them, with or without a tab.

### Push notifications

The board's server can send Web Push notifications to subscribed devices, a phone for example, while
nobody uses the PC. It is off until you set `AGENT_BOARD_PUSH_NOTIFICATIONS=1` (see [The board
service](#the-board-service)) and restart the board. A device subscribes with the switches in the
board's settings.

A device can subscribe only with the board open at an https address under a name of
`AGENT_BOARD_HOST_NAMES`, on port 443 or the board's port (see [Over tailscale
serve](#over-tailscale-serve)), and only with a subscription at Apple's (`web.push.apple.com`) or
Google's (`fcm.googleapis.com`) push service. No setting adds another. Sending needs a processor with
the AES, AVX2, ADX and BMI2 instructions and their like, which the TLS library `graviola` uses; on
one without them nothing is sent, and `agent-board push status` names a missing one.

#### Notifications on a phone

On the PC, switch push notifications on, and serve the board over https with [tailscale
serve](#over-tailscale-serve), with the name in `AGENT_BOARD_HOST_NAMES`, for example
`mypc.tail1234.ts.net`. The phone needs Tailscale on to reach the board. A notification arrives without
Tailscale; what opens from it without Tailscale is [what the device keeps](#what-the-device-keeps).

- **iPhone:** open the https address in Safari, choose Share, then "Add to Home Screen", and open the
  board from that icon. Go to the list of sessions (the back arrow, when a session is open), press
  the Settings button, switch on a switch under "Notifications on this device", and allow
  notifications. A Safari tab is not enough: there the settings say "Add to Home Screen, then open
  the board from there." An icon added before the board had notifications is removed and added
  again.
- **Android:** open the https address in Chrome, go to the list of sessions, press the Settings
  button, then switch on a switch. This has not been tried on a real Android phone yet.

Any of the three switches subscribes the device, and each chooses [what it is told
of](#when-one-is-sent). A switch that already reads on, as "A report to read" does from the start, has
not subscribed it: turn it off and on.

To try it, run `agent-board push test` on the PC. The test notification reads "Test notification",
"From the board". Its text ends with "(shown by the app)" when the board's service worker showed it,
and has no such words when the phone's system did. An old notification stays until you clear it.

Once notifications are allowed, the app's icon shows the number that the browser tab's title has,
where the device can: on an iPhone or iPad for a board on the Home Screen, from iOS or iPadOS 16.4,
unless the system's notification settings switch it off. The page sets the number at each read of the
board and clears it when nothing waits for you. While the board is closed or not reached, the icon
keeps the last number.

To switch it off, switch all three switches off, or run `agent-board push remove <id>` on the PC.
A device with a switch still on undoes `remove` when it next opens the board, by subscribing again.

Below the switches the page can show one of three lines:

- "Push notifications are off on the board's computer (AGENT_BOARD_PUSH_NOTIFICATIONS): …", with the
  reason: the setting is not on, or the server cannot use push notifications.
- "This device is notified only while the board is open here: …", with why subscribing failed as the
  board was opened.
- "Could not change the notifications: …", with why a press on a switch failed, or "Could not reach
  the board. Try again."

A press shows on a switch at once, and the switches take no other press until it has been carried
out. When it cannot be carried out, the switch goes back to what it was and the line below says why;
press it again to retry.

What fails as the board is opened leaves the switches as they are and is tried again at the next
opening. No line says why when the server then does not answer whether it can push, or when it is
unreachable or failing for a device that is already subscribed. Such a device stays subscribed, also
when its browser fails to subscribe again.

When subscribing failed as the board was opened, the page also says so with the settings closed (on
a phone, on the list of sessions), and the button "Open Settings" with that line opens them.

#### What a tap on a notification opens

- One about items opens the session's Inbox, scrolls once to the item, marks its row for a moment
  and opens its sheet. Of several items it goes to the one that has waited longest. An item that no
  longer waits for you leaves you at the top of the lists instead, with no sheet, as does one that
  your search hides. If you have scrolled, touched, clicked or typed since the tap, the page is not
  scrolled and opens nothing.
- One about reports goes to its report as one about items goes to its item.
- One about a deployment opens it in [the place Deploys](#deploys), and one about a hub to accept
  opens the place.
- One about a blocked session opens its Control view, where it has one.
- One about an ended turn opens the session in the Inbox or the Control view, whichever you used last
  there.

A click on a [browser notification](#browser-notifications) does the same.

When the page opens with [the kept board](#what-the-device-keeps), which may be older than the
notification, it goes to the item once the board answers. From a window that a notification opened,
the system's back leaves the app; the back arrow goes to the list of sessions.

#### When one is sent

- A device is told of what [browser notifications](#browser-notifications) tell of, in live sessions
  that are not archived: items that need you, blocked sessions and stops on an error, unless that
  switch of its subscription is off, ended turns, only when that switch is on, and reports, unless
  that switch is off. Blocked sessions, ended turns and stops on an error need the hook set. A
  report's notification reads "Report to read", with the session and the report's title, never its
  text. What calls for you among [the deploys](#deploys) is told under "Something needs you".
- A [silenced](#pausing-and-silencing-a-session) session gets none. While a session has a pause, no
  ended turn and no stop on an error of it is told of. A paused session that works again for two
  unbroken minutes is told of once in a pause, as "Paused, but working again", under "Something needs
  you".
- Only while you are away: nobody gave the PC keyboard or mouse input for 120 s
  (`AGENT_BOARD_AWAY_AFTER_SECONDS`), as the compositor's idle signal tells it. **A locked screen
  alone does not count as away.** With no signal from the compositor you count as away, and every
  notification is sent. With a compositor that has only the first version of the signal, whatever
  keeps it from going idle, a playing video for example, counts as use too.
- A notification waits 10 seconds, and as the server looks at the boards every 2 seconds it goes out
  10 to about 14 seconds after its cause. There is one for each session and kind, with what else of
  them began in those seconds. While you use the PC it is held, and sent once you are away if it
  still holds then.
- What waits while the board is open and visible on a subscribed device is not sent to that device,
  then or later. Other devices are still sent it. A board tab open anywhere else, the PC included,
  makes no difference.
- Each thing is sent once to a device; one that ends and comes back is new. What already waits when
  the server starts, or when a device subscribes or subscribes again, is not sent.
- The PC must reach the internet. When it cannot, only push notifications are affected. A send that
  fails is tried again after 5, 30 and 120 seconds, as long as its cause holds and you are away, and
  is then given up. What a push service has accepted but cannot deliver to the device it drops after
  24 hours, or 4 hours for an ended turn.
- A notification that is no longer true is not withdrawn. The device's settings decide its sound.
- A device whose subscription the push service reports as ended is removed. One that subscribed at an
  address that is no longer configured gets nothing.

#### What leaves the PC

With push notifications off, nothing is sent to a push service. With them on, each notification is a request to the device's
push service, Apple's or Google's. That service gets:

- the text, encrypted so that it cannot read it;
- the subscription's address, the time and size of the message, how long to keep it, its urgency, a
  hashed topic, the public push key with a signature, the program's name (`agent-board`) and the PC's
  public internet address.

Inside the encryption are the text shown (for a session its title and what waits, such as an item's
title or a report's title, a dialog's question, or the tool and description of a permission prompt;
for a deploy the repository and the number of the pull request), the board's https
address, for a session its id, the id of the item to open at, the view to open and a tag that
names it, and for a deploy the id of the deployment. No contact address is
sent, there is no relay and no account, and nothing goes to GitHub.

#### Who can subscribe and manage

The board has no sign-in yet, so:

- any device that can open the board at its https address can subscribe, at most 8 devices, and then
  gets the notifications, wherever it is, until its subscription ends;
- any program or session on the PC, cages included, can list the subscriptions;
- any program or session on the PC, cages included, can remove them;
- any program or session on the PC, cages included, can send the test notification.

The board tells a request of this machine from another's to keep the PC from subscribing and the
managing on the PC, but that rule is not a security barrier: a program can make its request look like
that of another device.

On the PC, open the board at its loopback address, `http://127.0.0.1:7433/`: a browser on the PC is
never subscribed.

#### The `push` command

```sh
agent-board push status         # whether devices can be notified, and why not
agent-board push list           # the devices, with the address each has the board at
agent-board push test [<id>]    # send the test notification to one device, or to every one
agent-board push remove <id>    # end a subscription
```

The commands ask the running server and never start it. The output of `status` can be shared as it
is; `list` shows the address, which holds the PC's name. `test` needs push notifications on, sends at
once wherever you are, and exits with 1 when no send was accepted. The others work with push
notifications off too.

A device with a switch still on subscribes again when it next opens the board, which undoes `remove`:
switch it off on that device, or turn the setting off.

### Session titles

For a session's title the board shows the name you gave it with Claude Code's `/rename`, else the
title Claude Code makes up for it. With neither, the page says "Untitled session". A rename shows
within a few seconds, and nothing is asked of the session.

The board server finds the session's transcript as `<project>/<sid>.jsonl` under the projects
directory (`~/.claude/projects`, or `AGENT_BOARD_PROJECTS_DIR`), for cage sessions too, because
their transcripts are on the host in the same place. It reads each transcript every 2 seconds, the
last 2 MiB of it the first time and then only what was appended since. A title written long before
the end of a large transcript is therefore not found until it is written again. Only the title is
taken from a transcript: nothing else of it reaches the page or the log, and nothing is stored, so the
titles are read again after a restart.

A transcript that is missing, cannot be read or has a form the board does not know gives no title,
and the board is as before. If an update of Claude Code changes that form, titles stop following
renames and nothing else changes.

### Items on the page

The place Inbox is a list of short rows in groups, in this order:

1. "Needs you": the dialogs open in the terminal, then the open decisions and actions;
2. "To read": the unread [reports](#reports);
3. what a start from the page had to tell about [the window](#where-the-window-opens), where it
   told something;
4. "Pull requests, in merge order";
5. a group for each block that only some sessions have. The [initiative](#the-initiative-section) is
   instead the place Initiative, and a deploy hub's deployments are in [the place
   Deploys](#deploys);
6. "Waiting on others": also an answer of yours that could not be delivered or was not confirmed;
7. Three folds with their numbers: "Read reports", those you have read or replied to; "Finished
   items", the other finished ones; and "Closed pull requests", those merged, closed, done or
   dropped. Each opens on its own and is closed at first. It shows its newest 5, and "Show N more"
   the rest, and stays open until you select another session. A search opens those with a match.

A group with nothing in it is left out. The order is the same whatever waits and at every window
size. Within "Needs you", the dialogs come first, then the items in the order the session gave them,
and among equals the one that has waited longest first. Amber marks what waits for you.

A row has a mark for the kind of the item, its title whole and one line with its kind and short
facts, such as `Decision · 3 answers, one recommended` or `Report · came 5 min ago`. A time there
stands with its word; a row has no age of its own. A press on it, or Enter, opens the item by itself in a sheet, which rises from the bottom in a window
up to 700 px wide, over the bar of places, and stands in the middle of the pane in a wider one, above
that bar where there is one. The
sheet has the whole text, the commands, the answers to choose from and the buttons. "Close", a press
beside the sheet, Escape or going back closes it. In a field with text in it, the first Escape only
leaves the field.

An item you have answered or ticked moves to "Finished items", or to "Waiting on others" while its
delivery is in trouble. One that the session opens again is back under "Needs you", marked "asked again"
until the page is loaded again.

The search field is there when the session has an item, or a block that can be searched, and `/`
moves the focus to it.

The reading view has four copy controls, which work over plain HTTP too:

- An item's id, shown with a copy glyph in the head of its sheet, copies the bare id, to name the
  item to its session.
- "Copy" on a command block (a command the session wants you to run, on an open item) copies that
  block's text exactly.
- "Copy for agent" on an action copies the task, with its commands, as a prompt for any agent, which
  then marks the action done on the board.
- In the head of the sheet of a task or a phase of an [initiative](#what-the-section-shows), a
  short form such as `P86 T21` or `P86` with a copy glyph copies one line that names the step to any
  session: `Phase 86, Task 21: Mends After The Look (initiative board-remote-control)`, or for a
  phase `Phase 86: Usage on the Page (initiative board-remote-control)`. It reads "Copied" for a
  moment, or "Not copied" after a copy that failed.

The items that stand for [dialogs open in a session's terminal](#dialogs-on-the-board) come first
under "Needs you", with a mark of the terminal. While open they count like the items that need
you: on the session's tab, on the "Inbox" button, in the count of the session, on the badge and
in the title. The session does not write them and they are not stored, so they are not in
`agent-board show`. They have none of the controls of the session's own items, and nothing is
delivered for them: the sheet of one shows what it asks, with "Open Control view".

#### Reports

A report is an item of kind `report`: something a session wrote for you to read, such as an answer to
what you typed, the result of work you asked for or what it decided without asking. It has a title of
one line, a body of at most 8,000 characters in Markdown and, if it is a warning, the tone
`warning`. A question is a decision, never a report. An unread report is in [the count of its
session](#the-count-of-a-session) and changes no session's state: with reports alone a session is not
"Waiting for you".

An unread report is a row under "To read" with its title and when it came. Its sheet has the whole
text and two buttons:

- "Got it" marks it read. Nothing is typed into the session.
- "Reply…" opens a field. "Send reply" types what you wrote into the session, see [Answers from the
  page](#answers-from-the-page), and the session takes it as your next message and acts on it.

A read report is found again in the fold "Read reports", and its sheet shows its text. Its
row tells when you read it or replied to it, such as "read 14:02", or "read 28 Dec" for another day,
and it stays there as long as the session's board, also after the session has ended. A session that
writes a report open again makes it unread: a reply that was already sent is dropped, and one that
was never sent is kept.

##### The count of a session

One amber number says what a session has for you: its open decisions and actions that are not handed
back, its open [dialogs](#dialogs-on-the-board), one while its turn is [stopped on an
error](#the-states) and its unread reports, except those with a reply already sent. The one for a
stop is never among what is "to read". Where it holds reports alone it is grey, as nothing waits for
you. It stands on the session's tab, and the number on the icon and in the browser tab's title adds
up the sessions on the board and what calls for you among [the deploys](#deploys). The "Inbox"
button, which a phone has in its bottom bar, has this number without the one for a stop, as the view
it leads to lists no such thing. A [silenced](#pausing-and-silencing-a-session) session's number is
grey and is not added there, and a paused session that does not run any more has no number. The
number of the "Needs you" group holds no report. A row of [the sessions list](#the-sessions-list)
says what the number holds in its second line, such as "2 need you, 1 to read". The number's tooltip
says it so:

| What it holds              | Words                                                      |
| -------------------------- | ---------------------------------------------------------- |
| Reports alone              | To read                                                    |
| No report                  | Needs you, or Waiting for you in a session that is waiting |
| Reports and something else | Needs you · 2 to read, or Waiting for you · 2 to read      |

The session's header has no count. The "Inbox" button shows its number without words, the whole
number but for the one for a stop; its tooltip and name say the parts.

The text is drawn from a subset of Markdown: headings, bold, italic, inline and fenced code, bulleted
and numbered lists, tables of at most 20 columns and `https` links, whose address stands beside their
words. Everything else, HTML and images among it, shows as the text it is, so nothing in a report
runs or loads.

The board's poll carries the text of the unread reports only. The page asks for a read one with
`GET /api/sessions/<sid>/items/<id>`, which is meant for a paired device or you and not for a session,
though like the poll it is not yet refused to anyone who can reach the board.

Known limits:

- A search looks through the text of unread reports, but finds read ones by their title and the
  other fields of their line, not by their text. Where it finds nothing in a session with read
  reports, the page says so: "No items match “x”. The texts of read reports are not searched."
- Markdown outside the subset above is not rendered.

### Answers from the page

In a session with the hook set (see [What a launched session
reports](#what-a-launched-session-reports)), the board types your answer into the session as a
message, as if you had sent it from the message box. An answer to a decision, your tick on an action
and an agent's "done" on an action arrive as `Board: ...` with a short `[[board:...]]` mark at the
end. When the prompt with the mark reaches Claude Code, the item closes by itself, however late that
is. A session that finds an action not done opens it again with a note: the tick is gone, and
ticking it again sends a new message.

Besides the mark, a write of the session confirms an answer only when it ends it: it closes the
item, or opens the action or decision again. A write that leaves the answer on the item, such as a
note, confirms nothing.

What you ask of [the deploys](#deploys) is typed into the deploy hub in the same way. A message that
the hub has confirmed leaves the deployment in the queue.

A reply to a [report](#reports) is typed the same way, and the report is read once the message
reaches Claude Code. A message that answers an item is data beyond that answer. A reply to a report,
and [a message from the reading view](#a-message-from-the-reading-view), are your next message to the
session, which acts on it.

The messages name their item by the id that `agent-board item <id>` takes. An item without a title
shows its id as the title too:

```text
Board: my answer to "<title>" (item <id>): <answer> [[board:...]]
Board: my reply to "<title>" (item <id>): <text> [[board:...]]
Board: I have done "<title>" (item <id>). [[board:...]]
Board: an agent marked "<title>" (item <id>) as done. [[board:...]]
Board: an agent marked "<title>" (item <id>) as done: <note> [[board:...]]
Board: deploy requested: <PR URL> (deployment <id>) [[board:...]]
Board: deploy requested, with a note: <PR URL> (deployment <id>) [[board:...]]
Board: note changed: <PR URL> (deployment <id>) [[board:...]]
Board: go on: <PR URL> (deployment <id>) [[board:...]]
Board: called off: <PR URL> (deployment <id>) [[board:...]]
Board: deployments left unfinished: <number> [[board:...]]
```

The item shows how far your answer got, with "Copy answer" to copy it, or "Copy reply" on a
report:

| Shown                | Meaning                                                                               |
| -------------------- | ------------------------------------------------------------------------------------- |
| Claude has seen it.  | The session got it, and the item is still open.                                       |
| Sending.             | The message is on its way.                                                            |
| Delivered.           | The session got it, and the item is closed.                                           |
| Could not deliver.   | The board could not write it to the session, for example because the program is gone. |
| Sent, not confirmed. | It was written, and after 30 seconds the session has not shown that it got it.        |

While the session has ended, an answer it did not get says so instead. One that could not be
delivered or was not confirmed has to be sent again once the session is resumed; one that was never
tried is typed then.

The board never sends a message again by itself. "Send again", on the last two, does; an ended session
has nothing to type into, so it is offered once the session is live again. A decision also offers
"Close" while it waits for your answer, on the last two states and while an ended session did not get
the answer: it closes the item with the note "closed by the user", records no answer and types
nothing. A decision you settle in the terminal
stays open on the board until you close it there or the session closes it.

After a restart of the board server, what is still due is typed then. A message that was already on
its way is not sent again.

**Nothing is checked before typing.** The board does not look at what the terminal shows, so what the
message does depends on what is open there. Most of this was seen only once, with one version of
Claude Code:

| In the terminal                          | What happens to the message                                                              |
| ---------------------------------------- | ---------------------------------------------------------------------------------------- |
| An empty prompt                          | It starts a turn.                                                                        |
| Claude is working                        | It is queued and taken in the same turn. A running `Bash` call may go to the background. |
| A permission prompt or a plan approval   | It is queued and the dialog stays.                                                       |
| A draft, or a prompt called back with Up | It is joined to that text, with the mark behind the other text.                          |
| A question dialog                        | It becomes the dialog's answer. No mark comes back.                                      |
| The transcript view (Ctrl+O)             | It is dropped.                                                                           |
| A typed `/`                              | It is an unknown command, and lost.                                                      |
| The `!` shell mode                       | It is run as a shell command.                                                            |
| The `/model` picker                      | Its Enter confirms the selected model, which is saved as your default.                   |
| An empty `/resume` picker                | Nothing happens.                                                                         |

The board's own writes do not cross: an answer given while the page is putting an image into the
prompt waits and is typed after that image's message. The page renews that wait at each step, and it
ends at the latest 120 seconds after the last one, so a page that went to sleep does not keep it back.
An image you pasted without sending it stays a draft, and a later answer goes out joined to it.

**What you typed outlives its page.** When a page is closed or its connection dies, the board still
types all the input it had received from it, and an answer that waits for the page is typed only
after that. It gives up after 60 seconds, or earlier once the session has taken nothing for 10
seconds; what is left then is dropped, and the server's log says how much, never what. Stopping the
board server, or revoking the page's device, cuts the wait to 1 second. A backlog too large for
these limits and a stop of the server can therefore still lose input of that page, and an answer is
then typed without it.

A page that comes back types after the old one, so what you type there can take as long to show. So
can what you type in any page opened on that session since, and any page that puts an image into the
prompt meanwhile waits too. A connection that dies without saying so is noticed after up to 6
seconds, and what a page that came back sends before that can be typed first.

A page that falls so far behind the session's output that the board shows it the session anew keeps
its input as well: it is typed once the old connection is done, within the same limits. Until then,
and until the session is joined again, the page's picture can stand still. Input typed while a page
connects for the first time, or while the board has lost the session and looks for it, is still
dropped.

### A message from the reading view

The message box of the reading view writes to a session without its terminal on the screen:

- **On a phone or tablet** (below 900 px) a round button beside
  [the bar of the places](#on-a-desk-and-on-a-phone) opens it in the Inbox and Initiative. The box grows
  out of the button and stands in the place of the bar and the button: "Close the message box", "Add
  images", the field and "Send", with the focus in the field. "Close the message box", Escape or a tap
  beside the box closes it and keeps its text. Such a tap does nothing else, and scrolling leaves the
  box open. Going to another session or place closes it too, as does opening a sheet, the menu or the
  settings. Where the system asks for reduced motion, it comes and goes at once. The list of sessions,
  the settings and the start form have no button.
- **At a desk** it stands under the reading view while the Control view is
  [closed](#both-views-side-by-side). While the Control view is open, its own message box is the one
  to use. It covers no content, a sheet lies over it, and while another field has the on-screen
  keyboard, it is not shown.
- It is one line and grows while you write in it. While the on-screen keyboard is open for it, it
  stands directly above the keyboard.
- Enter starts a new line, and "Send" or Ctrl+Enter (Cmd+Enter) sends. At a desk `m` moves the focus
  into the message box in sight, and Escape leaves the box of the reading view and keeps its text.
- While there is nothing to send, "Send" looks quiet and does nothing, here and in the Control view.

A live session that takes typed messages has the box, a paused one too. A live session that takes
none has a line that says so instead. A session that is not running has no box; on a phone a line may
say why it has no terminal. Messages that did not arrive stay listed there without a box too, with
"Copy" and "Discard", so their text is not lost when the session ends.

The text is yours until it is delivered: the page keeps what you write, and each message you sent,
until the session has it or you decide what to do with it. **Reloading or closing the page loses
it.** The board server keeps messages in memory only, so a restart loses those it has not typed yet.
Input that begins with `/` or `!` is not sent from here: it goes to the terminal, and the box offers
"Open Control". Pictures go to Control too, so "Add images" opens it.

On a phone or tablet the button also tells what waits there. A dot says that the box holds a draft,
and a mark with "!" that a message was not delivered or not confirmed; the button's name says which.
Where no message can be written, the button is dimmed: a press opens the line in the box's place and
the messages that did not arrive, and does nothing where there are neither or while the session is
ending. In Control the button puts the focus into Control's own message box and shows no draft.

The board types the message into the session at once, asking for a [report](#reports) as the answer:

```text
Message from the user, sent from the board (answer with a report): <text> [[board:...]]
```

Control characters other than new lines and tabs are removed, and a `[[board:` in your text gets a
space, so that it is no mark. **This wording has not been tried on a real session.** Answers and
messages are typed in the order you gave them, after a pause or resume message that is due. A
message ends a [pause](#pausing-and-silencing-a-session).

Each message not yet delivered has a line by the box:

| The line says                        | What it offers                        |
| ------------------------------------ | ------------------------------------- |
| "Sending."                           | Nothing to do.                        |
| "Delivered."                         | Nothing; it goes when you write on.   |
| "Could not deliver." with the reason | "Send again", "Copy", "Discard".      |
| "Sent, not confirmed."               | The same, and "Open Control" to look. |
| "Not known whether it arrived."      | "Send again", "Copy", "Discard".      |

"Not known" is for a message the board no longer knows about, as after a restart of the server. The
board never sends a message again by itself. "Send again" is offered only while the session takes
messages, and "Open Control" only while it has a terminal.

**Where a message lands.** Nothing is checked before typing, so what is open in the terminal decides,
as in the table under [Answers from the page](#answers-from-the-page). A message is typed also while
a dialog is open, and the page warns that it would answer it. While the view of a subagent is open in
the terminal, the message goes to that subagent and is never confirmed.

### Pull requests that list themselves

A session with the hook set (see [What a launched session
reports](#what-a-launched-session-reports)) need not put its pull requests on the board. When its
`gh pr create` opens one, or fails because the branch has one already, the board server adds it as a
`pr` item, unless the board has a `pr` item of that pull request already, open or closed. When the
session writes a `pr` item of its own for the same pull request, that one takes the place of the one
the server added; what the session writes to the server's item (a note, an order, a title) stays on
it.

Not seen, and so not listed:

- a call run in the background;
- a subagent's call in a session that has no board tab yet;
- `gh api`, other tools than `Bash`, and commands that neither are `gh pr create` nor are named by
  the setting below (a script that runs `gh pr create` itself is such a command);
- anything on another host than `github.com`;
- a call that ends while the board server is not running.

Such a pull request gets no `pr` item unless the session adds one (`agent-board item --help` says
how); the start note has the session record one that you must merge as an `action`. A pull request
that is reopened after its item was closed stays closed on the board until the item is opened again. The page has no control for that:
ask the session to set the item's `status` back to `open`.

#### Pull requests opened by another command

`AGENT_BOARD_PR_COMMANDS` in the board's environment file
(`~/.config/agent-board/agent-board.env`, under `$XDG_CONFIG_HOME` when it is set) names further
commands that open pull requests. It is empty by default, and `install` does not add it to the file.
For a script called `create-pr` that is run by its name:

```sh
AGENT_BOARD_PR_COMMANDS=Bash(create-pr *)
```

The value is a list of patterns separated by commas, spaces around them ignored. Each has the form
`Bash(<command> *)`: `<command>` is one or more words without `(`, `)`, `,`, `*` or control
characters, with no space around it inside the parentheses, and it may start with `*/`, which stands
for any path: `Bash(*/create-pr *)`. A list element may not be empty, so there is no trailing comma.

The launcher reads the file at each launch, so the setting applies to the sessions launched after it
is set, with no restart. Claude Code decides which calls a pattern matches, so a way of running the
script (by name, by a path, through `bash`) may need a pattern of its own. The script has to print
the pull request's address on its standard output. A failed call counts only when its error says
`a pull request for branch ... already exists` and gives the address after that.

To see that it works, launch a new session and have it open a pull request with the script: the pull
request appears on the board although the session did not add it.

A value of another form never stops a launch: the session gets its hook set without the further
commands, and one line on standard error says why before it starts: `launch: no further pull request
commands for this session: <reason>`.

#### State and checks

The board server keeps the state and the checks of the open `pr` items current, those a session
added itself included, on every running session that has the hook set. It asks GitHub through `gh`
(see [Prerequisites](#prerequisites)), at most 4 pull requests at a time, and again one minute after
it has asked about all of them; a pull request it has just added is asked about without that wait.
It does not ask about closed items, or about the pull requests of sessions that have ended or have
no hook set.

A merged pull request's item is closed as done, one closed without a merge as dropped, and an item
with no note gets one that says which.

The page says "Unknown" for a pull request whose state nobody has told the board: one that was not
read yet, or that cannot be read (no `gh`, no login, no access to the repository, no answer within
10 seconds). When a read fails, a state and checks that the server read earlier are removed, and
ones that the session wrote and the server never replaced stay. The server's log gets one line for a
pull request when reading it starts to fail.

### The initiative section

A session that carries out an initiative, work planned as phases with tasks in files, names the
initiative's directory once. The board server then reads the planning files itself, and the session's
tab shows the phases and tasks. It only reads them and never writes to them.

```sh
agent-board initiative <absolute directory>
agent-board initiative --none
```

The first form names the directory, which must hold a readable `PHASES.json`; the second takes it
back. The section is one of the board's custom views, the blocks of the reading view that only some
sessions have; [docs/custom-views.md](docs/custom-views.md) describes them and how to add one.

Both forms are silent on success. A refusal prints the server's reason and exits with status 1. A
board server older than the command has to be restarted first, which the command says. The server
checks the path on the host, so a session in a cage has to give a directory by the path it has there:
one that exists only in the cage is refused.

A launched session keeps the directory when `/clear` or a resume inside the running program moves it
to a new id, unless the session under the new id has named a directory or taken one back itself. One
that was taken back is not carried over, and the earlier session keeps its own. In any other case
where a session goes on under a new id (a plain `claude`, or a newly started program that resumes
under another id), it runs the command again.

#### What the section shows

It is the session's place Initiative, beside the Inbox. Its head has the initiative's name, a meter with
how many phases are done, such as `40 of 52 completed`, and the number of phases "Waiting for you",
"In work" and "To come". Under them stands at most one warning: what kept the files from being read
whole, with the times of day, or else which phase, or how many phases, have a warning.

Below the head, the phases stand in groups:

- "Waiting for you": the phases whose sentence asks you for something;
- "In work": those in progress or with work under way, and first the completed ones whose row warns;
- "To come": the others;
- "Completed" with their number, closed until you open it.

A row has the number and title of a phase or a task and a line under them. A phase's line says what
is told [below](#what-a-phase-and-a-task-are-doing), a task's what it is doing, its type unless it is
`implementation`, its model and its review result. The title and the line are read whole. Only two
texts are limited, and the sheet has them whole: what a phase in progress asks of you, to three
lines, and what the agents of a task in progress call their running work, to two. A button shows the
tasks of a phase under it; those of the first phase in progress are shown at first, and the
browser remembers what you showed and hid, for the 50 initiatives used last. A press on the row, or
Enter, opens the phase or the task by itself in a sheet, as an [item](#items-on-the-page) opens. Its
head has the control that [copies a reference](#items-on-the-page) to it. The sheet has the whole
sentence, the description as text, a task's directly under the sentence and a phase's at the end,
and the facts: of a phase what it waits for, its
tasks, its times, its pull request or else its branch and a link to its commit, how much of its files
could not be read, since when a file has been unreadable and of when the reading shown in its place
is, and when its files last changed; of a task its type, model, review result, decision and times.
The pull request shows the state and checks of the session's `pr` item with the same address. A phase
that is being split into tasks says so, and since when; once that is more than 24 hours ago, it says
that its split into tasks is not finished.

A task's sheet also shows its recorded result, "Activity" (what its agents do now and did so far)
and "Timeline" (their calls line by line); a phase's sheet says how many agents worked for it. While
the task or phase is in progress and the page is in sight, the page asks about them every 10 seconds.
Both sheets can have "Changes", the changed files with their diffs, a phase's also by task. It is
folded at first, and the server reads the repository for it only once you open it, and again when you
press "Read again". A file whose content the board does not show is listed by its name, with
`not shown`. A number of edited files counts the agents' edits, not what their commands changed, and
is left out where it would not be exact. With `AGENT_BOARD_TASK_ACTIVITY=off` the timeline has no commands, no number of edited
files is given and "Changes" says that it is switched off (see [The changes of tasks and
phases](#the-changes-of-tasks-and-phases)).

The rows are not items: they have no item numbers and no search applies to them. The keyboard cursor
walks them, and Space shows or hides a phase's tasks.

The order within a group: first those in progress, then the others, each behind the phases it waits
for. A phase that waits for one the plan does not have, or in a circle, comes last. Those in progress
go from the one with the largest share of its tasks done to the one with the smallest, so tasks added
to a phase can move it down. Phases that this leaves equal stay in the order of the file. The
completed ones are ordered by when they ended. Where
that is not recorded, the time the phase's `TASKS.json` last changed stands in for it, for the order
only.

The line of a phase says first how many of its tasks are done, then, while it is worked on, for how
long, and in short what it is doing. A phase in progress has a thin bar of the share done between its
title and its line. It ends a little short of the title's column, clear of the outline of a
selected row, at the same place on every row, so that the bars of the list stand under each
other. Its count leaves out the word "tasks" (`9 of 16 · working for 2 h`); without tasks the bar
is empty and there is no count. A completed phase with
nothing else to say says how long ago it finished. The line of a task that is running says for how
long (`running for 4 h`). That of another task says when it started or finished, such as
`started 42 min ago` for one in progress that waits, or `finished 2 h ago`, and that of a finished
task also how long it ran (`ran 1 h 20 min`), as a sheet does: the time from start to finish on the clock, waits
included, rounded down to the minute. Only recorded times are shown: a task without both a start and
a finish says nothing of how long it ran, and a completed phase whose row warns shows no finish.

A phase or a task with the status `reverted` or `dropped` is not shown at all, in no list and no
count. Only `completed` counts as done.

While a page asks, the server looks at the files at most once every 2 seconds and reads again only
those that changed. A file that can no longer be read or parsed (half written, gone, too large)
leaves what was last read on the page, with the reason and, for `PHASES.json`, since when. The
readings are kept in memory only, so after a restart the files are read anew.

#### What a phase and a task are doing

Each phase and task has one sentence with a mark, such as `waiting for Phase 39 to be merged`,
`waits for you: the decision on the review`, `CI failed`, `working: ` and a task's title, or `marked
done, but Task 13 is not`. The row of a phase says it in short, such as `after 39 is merged`, and
leaves out what the row shows already; its sheet has the sentence whole, and for a phase that waits
for you the whole of what is asked. The server derives the sentence from the files, from GitHub and
from the session. The one exception is the `now` line that a phase's `TASKS.json` can hold, the plan's own
sentence on what the phase waits for, which is said only while nothing in the phase's tasks
contradicts it. The task that the phase stands at says it too. [docs/initiative-plan.md](docs/initiative-plan.md) has the tables, in the order in
which they apply, and what writes each field of the files.

A phase in progress whose session is idle says so first, such as `its session is idle · ` and a
task's title, and a task in progress says `its session is idle`. Once nothing has worked on the phase for 10 minutes it warns, such as `nothing has
worked on this since 14:05`, where the board can know that. A phase with no task left says
`next step not planned yet`, then which one finished.

An item can name the phase it is about, with `"phase"` in its JSON or with
`agent-board item <ID> --phase <ID of the phase>`. While such a `decision` or `action` is open and
you have not answered it, the phase can say `waits for you: ` and the item's title.

It can also name a task of that phase, with `"task"` in its JSON or with
`agent-board item <ID> --phase <ID of the phase> --task <ID of the task>`. Once you have ticked or
answered such an item for a task of type `user` in a phase in progress, the phase and the task say
that you did or answered it and that this is not recorded yet, such as `you did Task 13, but the
session has not recorded it`. Recording it is up to the session: the board never writes the planning
files.

Three limits:

- A step of yours that has an older task type reads `next: Task 7` and its title, not `waits for
  you`. An open item that names the phase does say it.
- With the gate `deployed` the board cannot know whether the deployment happened. Once the phases it
  waits for are completed, the row says `not started`.
- A review whose findings are all required can briefly read `waits for you: the decision on the
  review`, until the approval is recorded.

A task that is running also says what its agents do, such as `Run the parser tests`, `read 4
files` or `nothing heard for 12 min`, and `waits for you: a permission in the terminal` while a
permission dialog is open for them, which its phase then says too. Below what a call does, the row
says how long that step has lasted and then how long the task has run, such as
`this step for 3 min · running for 4 h`; the first starts again with each step of the agent, and
is left out under one minute. The board tells which agents are a
task's by the jj workspaces they enter or edit in; [docs/initiative-plan.md](docs/initiative-plan.md)
says where those lie and what the server answers about a task's timeline and a phase's agents. A
session launched before an update shows less until it is launched again.

A task that waits says what for, in a phase in progress: `waits for you: ` and the title of an open
item that names it, or the phase's `now` line and `· since 16:04`. A task that is ready and not
started says since when, and `ready since 16:04 · its session is idle` (or `has ended`) when that
holds it up. Where its session is at work, nothing in the phase has been in progress for 10 minutes
and the board knows no reason, it says `ready since 15:01, not started; the plan does not say why`.

#### What it asks GitHub

The server asks through `gh`, as for [the `pr` items](#state-and-checks), for the plans of sessions
that are running and have the hook set:

- the state of each phase's pull request (`prUrl`), until it is merged or closed. Where a phase that
  is not completed has no `commitUrl`, its checks are asked too, and a merged pull request is asked
  again until they passed or none are reported;
- the checks of the commit (`commitUrl`) of each phase that is not completed, until they passed.
  Checks that failed are asked again, so that a re-run shows.

Nothing is asked for a phase that is `dropped` or `reverted`, and an address that the session's `pr`
items already have is not asked for twice. A round asks at most 30 of the addresses that only plans
name, the longest unasked first, at most 4 at a time, and the next round starts one minute later.

What the board cannot tell reads "not known": without `gh` or a login, after a failed reading, and
for a pull request address that is not one of GitHub. The answers are kept in memory only. After a
restart a plan's addresses are asked again once the plan has been read, because a page asked for the
board or a session named the directory, so for a moment they are not known.

The server also reads GitHub for the deploy queue, with a budget of its own:
[What it reads of a deployment](#what-it-reads-of-a-deployment).

#### The files it reads

Only these fields are read, and anything else in the files is ignored:

- `<directory>/PHASES.json`: `initiative` (the name shown; without it the directory's name) and
  `phases`, each with `id`, `title`, `dir`, `status`, `blockedBy`, `upstreamGate`, `branch`,
  `prUrl`, `commitUrl`, `startedAt`, `completedAt`, `description`, `repository` and `baseCommit`.
- `<directory>/<dir>/TASKS.json`: `tasks`, each with `id`, `title`, `type`, `model`, `status`,
  `blockedBy`, `startedAt`, `completedAt`, `description`, `workspace`, `commitId`,
  `commitMessage`, `result` (what came of the task, which the server answers with the task) and
  `review` with `outcome` and `decision`; beside `tasks`, `splitStartedAt`, when the splitting of the
  phase into tasks started, and `now` with `text` and `since`.
  A phase without the file, or with an empty `tasks`, is not split into tasks yet, or is being
  split.

`startedAt` and `completedAt` are times such as `2026-01-01T10:00:00Z`. A `description` is free text
of at most 300 characters. Whoever reaches the page can read it, so it must hold no secret.

A phase or task without an `id`, and a value that cannot be used, is left out, and the page says
how many entries and fields could not be read.

The limits:

- `dir` is the name of one directory in the initiative directory. No symlink below the initiative
  directory is followed, and only regular files are read.
- `PHASES.json` holds at most 4 MiB and 500 phases, each `TASKS.json` at most 1 MiB and 200 tasks,
  and all `TASKS.json` of one initiative at most 16 MiB together.
- Texts are cut at 300 characters, ids, statuses and other single words at 80. `prUrl` is kept only
  as an `http` or `https` address of at most 2,048 characters, `commitUrl` only in the form
  `https://github.com/<owner>/<repo>/commit/<40 hexadecimal digits, lower case>`.
- At most 4 directories are looked at at once, and 2 more are checked while being named. A reply
  waits 500 ms for a look and then shows the last reading; naming gives up after 5 seconds.

A file or directory outside these rules is reported with a fixed sentence, such as `PHASES.json is
missing`, `PHASES.json is too large` or `TASKS.json is not valid JSON`, which holds no path and
nothing from the file. A problem with `PHASES.json` refuses the naming, or later shows in the
place's head; one with a phase's directory or `TASKS.json` shows in that phase's row and sheet, and
the rest of the plan is shown.

#### The changes of tasks and phases

The server tells which files a task or a phase of the plan has changed, with their diffs; [the plan
document](docs/initiative-plan.md#what-is-told-of-the-changes) has the addresses and the answers. It
reads them only when a request asks for them, and keeps nothing for the next one:

- a task's from the working files of its workspace, or from its commit;
- a phase's from the commits of the plan's `repository`, between the phase's base and its head.

The host needs `git` 2.45 or later. With an older one, or one whose version the server cannot
understand, the changes are answered as ones that cannot be read, with the reason `gitTooOld`. The
server never runs `jj` for this, changes nothing in the repository or the workspace, and runs no
program that a repository names in its configuration, attributes or hooks. With
`AGENT_BOARD_TASK_ACTIVITY=off` it reads none.

To tell which files are new, the server also reads your own list of ignored files as ignore rules:
the one that `core.excludesFile` of your `git` configuration names, or else `git/ignore` in your
configuration directory, unless the repository names a list among its own files. Nothing of it
reaches an answer.

**The deny list.** The content of these files is never shown:

`.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `*.kdbx`, `id_rsa*`,
`id_dsa*`, `id_ecdsa*`, `id_ed25519*`, `credentials*`, `secrets*`, `*.secret`, `.npmrc`, `.netrc`,
`.pypirc`, `*.tfvars`, `*.tfstate*`, and everything below a directory `.ssh/`, `.aws/` or `.gnupg/`.

`*` stands for any characters, and case does not matter. A pattern without `/` is matched against the
file's own name only, so `secrets*` does not cover `secrets/token.txt`. A renamed file is denied when
either of its names is. `AGENT_BOARD_CHANGES_DENY` only adds to the list; nothing takes an entry off
it. A denied file is still listed, with its name and, where `git` counts them, its added and removed
lines. The list goes by names: **a secret inside a file of another name is shown.**

When a denied file that `git` tracks is gone from the workspace, or from the commits that are shown,
files that share its content are not shown either. Where the server cannot be sure, it shows no diff
at all.

A denied file's content is **not** recognised under another name in these cases:

- a file that `git` never tracked;
- a copy whose original still stands, also when the original was overwritten in place;
- only a small part of it, less than about a quarter, carried into a larger change;
- one deleted in an earlier commit than those shown, such as one deleted in one task's commit and
  brought back under another name in a later task's (the phase's answer recognises that);
- a plain file moved to a denied name that `git` has not seen: the deletion of the plain file still
  shows its old content;
- content that is encoded or mostly rewritten;
- a `filter` attribute removed together with the file;
- a change in the short moment of the read.

Whoever can reach the board can read the changes of a session's initiative, as they can read its plan
today.

### Deploys

Pull requests that wait to be deployed stand in one queue of the board, whichever session opened
them. A deploy hub, a session that drives deployments for others, works on it. The board keeps the
queue, tells the hub what you ask and starts one when there is none; it merges and deploys nothing
itself.

#### The place Deploys

The first row of the list of sessions, "Deploys", opens it, once there is a queue or an offer. The
row says such as "1 waits for you" and "2 under way", with an amber number of what waits for you. Its
address is `#deploys`, and `#deploys/<id>` for one deployment. The page of the hub's session has a
row "Deploys" that leads there too, and says when a deployment waits for you.

The place starts with a line on the hub, followed by:

- "Waiting for you": a session to accept as the hub, then the deployments that need you. The amber
  number counts these, except a deployment whose question already counts on its session. A deployment
  that no hub can be told about says what happened: "Needs a hub: ready to merge", "Needs a hub: a
  gate waits" or "Needs a hub: a run failed". "Start a hub" is on the hub's line above.
- "Offered": pull requests that sessions offer. They are not in the number.
- "Under way", numbered in the order of the queue.
- "Not queued: followed for a waiting session": merged pull requests that are not in the queue and
  that the board reads because a session waits until they are deployed. It shows their steps and who
  waits, and has no buttons for them.
- "Deployed": the finished ones, the cancelled among them. It is folded, shows the newest five and
  has "Show more".

A row of a deployment whose runs were read from GitHub shows their jobs as steps, with what is still
expected and, where the board can estimate it, the time left. Where the run of these steps was
matched by guess, the row says so. Where the steps have no room in one line, the earliest are left
out first, then the last, and the line says how many on each side, for example "+1 earlier". The
current step stays: where it would be cut, a number gives way. A phone shows the current step in
full, with what it waits for on a line of its own, and the others as marks. A deployment opens in a sheet with your note, what the
hub says, where it stands on GitHub, the workflow runs, your signals and what was typed to the hub.
Under each run stand its jobs, each with its state and, below, its times and the step at which it
failed. What was typed to the hub stands with its time and whether the hub received it; a line about
a gate or a failed run links the run. Under "Who waits" stand the sessions that wait for the pull
request, such as "checkout-redesign waits until it is deployed", and the name opens that session.

What calls for you there (a deployment that waits for you, or a hub to accept) also counts in the number on the icon
and in the browser tab's title, and notifies under "Something needs you", even while the hub's
session is silenced. A deployment that needs a hub is notified once for each thing that happens to
it, in the words of the place: "Needs a hub: ready to merge", "Needs a hub: a gate waits" or "Needs a
hub: a run failed". Where nothing on GitHub asks for the hub, the notification says "Deploy needs a
hub".

#### Queueing a pull request

A session may offer its own open pull request, an item of kind `pr`, with `agent-board item <id>
--deploy-ready` (`--no-deploy-ready` takes the offer back). That queues nothing. You queue it with
"Deploy", on the offer in the place or on the sheet of the item, or with the "Send to deploy-hub"
userscript on GitHub. A request is taken for pull requests of `AGENT_BOARD_DEPLOY_OWNERS` only.

The page's "Deploy" opens a form with a note for the hub, at most 500 characters, such as "stop
before the production deploy and wait for my signal". You can change the note of a deployment that
is not finished. A hub has to declare that it reads notes. With one that does not, a note on a
deployment it has taken is refused, and one already there makes the deployment wait for you with
"This hub does not read notes", until you deploy without it or a hub that reads notes takes over.

#### While it runs

- **Held, "Go on".** When the note says to stop before something, the hub says that it holds the
  deployment and before what. "Go on" sends it your signal. A hold is the hub following your note:
  the board cannot stop a pipeline, and cannot check that the hub stopped.
- **Calling off.** "Call off" serves a deployment that is requested, held or failed, or one not
  finished while no accepted hub lives. A living hub that took it is told, and ends it. Otherwise it
  ends at once as cancelled, and a request that no hub took is removed. A pipeline that runs is not
  stopped. Calling off never starts a hub. For a deployment under way, the button is in its sheet.
- **Giving up and deploying again.** A failed deployment waits for you: "Give up" ends it as
  cancelled, and "Deploy again" queues it anew, at the end. A second request for a failed or
  cancelled one, such as the userscript's, does the same. A succeeded one is not queued again.
- **Send again.** A message that the hub did not confirm, whether of your press or of the lines
  below, is typed again only when you press "Send again", or when you accept another hub.

A request, a note, a signal or a call-off reaches the hub as a short message `Board: ...` that names
the pull request and the deployment, typed while its session runs; the hub reads the note itself from
the queue. A paused hub gets nothing typed: the messages wait, and no second hub is started.

#### What the hub is told of a deployment

An accepted hub that declared `--lines` also gets four lines, so that it need not watch GitHub
itself. Each is typed once, when it becomes true:

| Line                                               | When                                                                                                      |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `Board: ready to merge: <url> (deployment <id>)`   | The pull request is open, no draft, approved or in need of no review, and its checks pass or it has none. |
| `Board: gate waiting: <run url> (deployment <id>)` | A job of one of its runs waits for an approval.                                                           |
| `Board: run failed: <run url> (deployment <id>)`   | One of its runs failed.                                                                                   |
| `Board: finished: <url> (deployment <id>)`         | The deployment is done and no later reading can take that back, and neither the hub nor you ended it.     |

For a deployment with a note, `, it has a note` stands before the colon. "Ready to merge" comes again
when a pull request stops being ready and becomes ready again. A waiting gate is told once for each
approval that an attempt of a run waits for, a failed run once for each attempt. While a deployment is held or called off, no "ready to merge" and no "gate
waiting" is typed; "Go on" lets them be typed again. A line that no longer holds by the time it could
be typed is dropped. A hub that did not declare `--notes` gets no line about a deployment with a
note. A hub that takes over is told everything that still holds. The last three lines come from the
reading of GitHub, so there are none while `AGENT_BOARD_DEPLOY_FOLLOW=0`.

The line "finished" can come up to about five minutes after the page shows the deployment as done,
and so can the answer to a session that waits until it is deployed. A later workflow may start after
the last run ended: the board looks for it once more before it says that the deployment is done, and
those looks are up to five minutes apart. Where it cannot tell, because it could not read all of the later
runs or the run it follows was matched ambiguously, it says neither, and the hub finishes the
deployment.

With no hub, a deployment that is ready to merge, has a waiting gate or has a failed run waits for
you as "Needs a hub". The board starts no hub by itself for it.

#### Waiting for a merge or a deployment

A session that cannot go on before a pull request is merged or live asks to be told:

```sh
agent-board deployment wait <url> merged    # or: deployed
agent-board deployment wait <url> --none    # take back both
```

It takes the addresses of pull requests only, queues nothing and gives the session no right. A wait
prints nothing. Where the board cannot type into the session, the command says so, and the session
has to watch the pull request itself. The answer is one of these lines, typed into the session:

- `Board: merged: <url>`
- `Board: deployed: <url>`
- `Board: will not be merged: <url> (closed)`
- `Board: will not be deployed: <url> (cancelled)`, or `(failed)` or `(closed)`
- `Board: no longer waiting after 14 days: <url>`

"Deployed" follows the pull request's deployment in the queue. A failed deployment of the queue gives
no answer until it is deployed again or given up. A merged pull request that is not in the queue is
followed on GitHub for the waiting session, without being queued; it is answered "failed" when the
failure has stood for five minutes. With `AGENT_BOARD_DEPLOY_FOLLOW=0`, a pull request outside the
queue is not followed, so a wait for "deployed" ends only when it is closed or after 14 days.

A session can wait for 20 answers at a time. Asking the same again changes nothing while the wait is
open. An answer that the session did not confirm is not typed again by itself: the session asks
again. A wait goes with the session's board, after `/clear` too.

#### With the skills of before

"Needs a hub", its notification and `deployment wait` need no change of a skill, but only a skill that
runs `deployment wait` makes use of it. The lines to the hub need a hub whose skill declares
`--lines` and acts on them: with one that does not, the hub gets no lines and its deployments look as
before.

#### What it reads of a deployment

The server follows each deployment of the queue on GitHub, whether or not a hub works on it. It asks
through `gh`, with `gh`'s own login and nothing else, and only reads:

- the pull request of the deployment, once a minute until it is merged;
- the workflow runs of its merge commit;
- each run it knows, its jobs, and, while a job waits for approval, what it waits for; afterwards,
  who of the environments was approved;
- the later runs of a workflow that was part of the last deployment of the repository, and whether
  their commit contains the merge commit.

A run belongs to a deployment when a push of the merge commit started it, or the hub attached it. A
run started by another run, by hand, by a dispatch, a release or a deployment counts only as a guess,
through the workflows of the last deployment, and the sheet says so. So at a repository's first
deployment such runs are missing until the hub attaches them, and the board words the end "all runs
found succeeded". Where what GitHub says contradicts the hub for more than two minutes, the row shows
both.

The same thing is read at most every 20 seconds, and the jobs of a running run at most every 2 seconds
times the number of runs under way, if that is longer. A repeated read tells GitHub what it last
answered, so that an unchanged answer is not sent again and does not count against the hourly limit.
At most 60 reads start in a minute, at most 40 of them other than such unchanged ones, and at most 4
run at once, together with those of the plans. With 20 deployments that each have a run under way,
about a minute passes between two looks at the same thing, and with 50 about three minutes. The hourly
limit is shared with every other `gh` of your login: with fewer than 2000 calls left the server reads
the same thing at most once a minute and only 20 reads a minute may count, and with fewer than 500 it
reads nothing until the reset. The reading of a deployment ends once all its runs succeeded and no new
run came for two minutes after. After the hub or you finished it, the runs already known are read for
at most five more minutes.

While GitHub is not read, the place says why. What stops the reading of every deployment is said once,
above the lists:

- "GitHub is not read until 11:05: the hourly limit is nearly used."
- "GitHub is not read until 11:05: it turned the last read away." GitHub asked for a pause, or
  refused a read although calls were left, as it does for a right the login lacks.
- "GitHub is not read: the board has no login for it."

What befell one deployment is said in its row, while it is not finished:

- "GitHub is not read for now: it turned the last read away." The pause is over, and this deployment
  was not read again yet.
- "GitHub refused the last read."
- "GitHub did not answer the last read in time."
- "The last read of GitHub failed."
- "GitHub could not be read."

The sheet of a deployment says either.

What was read is kept in [`deploy-readings.json`](#what-the-board-writes) and shown after a restart,
where the time of the last reading can be older than it was. `AGENT_BOARD_DEPLOY_FOLLOW=0` switches
all of this off: nothing is read and no reading is shown, and the file stays. Deployments by
pipelines outside GitHub Actions and through a merge queue are not followed.

#### The hub

A session says that it is the hub with `agent-board deployment hub --notes` (without `--notes` it
reads no notes; `hub --none` takes it back), and adds `--lines` to be told of its deployments (see
[What the hub is told](#what-the-hub-is-told-of-a-deployment)). A declaration without it takes that
back. It works on the queue only once you press "Accept" under
"Waiting for you" on the place. A hub that the board started needs no "Accept". The hub you accept takes over from the one
before.

"Deploy", "Deploy again", "Go on" and "Start a hub" start a hub when no accepted hub lives, none is
starting or waits to be accepted, and `AGENT_BOARD_DEPLOY_HUB_DIRECTORY` names a directory. It runs
in a cage without a terminal window, with `/deploy-hub` as its first prompt. This has been tried on a
real cage, with a skill that declares that its hub reads notes: the hub was running well under a
minute after the start, with no "Accept" needed. A hub needs a working `gh`, which a cage gets from
the login of the host. `gh auth status` is no test of it: in a cage it can fail although `gh` works.
Where a cage has none, `AGENT_BOARD_DEPLOY_HUB_LOCATION=host` starts the hub outside. If a hub does
not come up, set `AGENT_BOARD_DEPLOY_HUB_WINDOW=on` to watch it in a window. A hub that has not said
within 3 minutes that it is one counts as not started. With nothing to start it with, the hub's line
says what is missing, a request is kept, and its sender is told that no hub can be started.

#### Settings of the deploys

In the environment file (see [The board service](#the-board-service)). A wrong value of a hub's
directory, location, mode, model or window, or of `AGENT_BOARD_DEPLOY_FOLLOW`, stops the server
with a configuration error.

| Setting                            | What it says                                                                             | Default                 |
| ---------------------------------- | ---------------------------------------------------------------------------------------- | ----------------------- |
| `AGENT_BOARD_DEPLOY_OWNERS`        | The GitHub owners, separated by commas, whose pull requests can be deployed.             | A built-in owner        |
| `AGENT_BOARD_DEPLOY_HUB_DIRECTORY` | The directory a hub is started in, absolute or from `~`.                                 | None: no hub is started |
| `AGENT_BOARD_DEPLOY_HUB_LOCATION`  | `cage` or `host`.                                                                        | `cage`                  |
| `AGENT_BOARD_DEPLOY_HUB_MODE`      | The mode of its cage: `auto`, `default`, `accept-edits`, `plan`, `dont-ask` or `bypass`. | `auto`                  |
| `AGENT_BOARD_DEPLOY_HUB_MODEL`     | Its model, a name or alias as `claude --model` takes it.                                 | Claude Code's own       |
| `AGENT_BOARD_DEPLOY_HUB_PROMPT`    | Its first prompt.                                                                        | `/deploy-hub`           |
| `AGENT_BOARD_DEPLOY_HUB_WINDOW`    | `on` or `off`: whether it opens in a window, whatever `AGENT_BOARD_START_WINDOW` says.   | `off`                   |
| `AGENT_BOARD_DEPLOY_FOLLOW`        | `1` or `0`: whether the deployments of the queue are followed on GitHub.                 | `1`                     |

The model is that of the hubs the board starts: a hub you start by hand keeps its session's model,
and a running hub is not changed. Restart the board after changing the setting.

#### Who may do what

- **You.** Queueing, the note, the signal, calling off, giving up, sending again, starting a hub and
  accepting one are your presses, and so is reading the whole queue. A caller that shows a session
  key is refused these. Until the board requires a credential, one that shows none is served, as
  everywhere on the port (see [Security](#security)).
- **Any session** may offer its own pull request, say that it is a hub, ask `deployment find` and ask
  to be told of a merge or a deployment.
- **The accepted hub alone** reads and writes the queue's deployments, by its session key. It may
  also add one, which gives it no new power, as it is the session that deploys. A hub without a
  session key is refused and has to be started fresh.

#### The hub's commands

`agent-board deployment` has `hub`, `add` (takes a requested pull request over, or queues a new one),
`show`, `state`, `hold` (says what it waits before), `run` (a workflow run), `note` (what is
happening) and `list` (the unfinished ones, with `--all` the succeeded too). `wait` is for any
session, see [Waiting for a merge or a deployment](#waiting-for-a-merge-or-a-deployment).
`agent-board deployment --help` gives the arguments and the states.

`agent-board deployment find <URL>...` prints, as JSON, what the queue says of each named pull
request: its state, title, note, run addresses and whether the hub's session runs, or `null` when it
is not queued. It shows nothing else of any board and takes at most 50 pull requests. It needs the
session key of the session it names, and exits with 3 when the board refuses it, 4 when no server
answers and 1 on any other failure. A session launched before the update has no session key, so
`find` is refused for it; `deploy-watch`, with its updated lines, then reads `GET /api/board` as
before and reports an error if the board refuses that.

## Sessions you can leave and rejoin

`agent-board launch` starts Claude Code in the terminal you are in, as a session you can leave and
rejoin. The program is `claude-cage` by default, or `claude` with `--host`. It runs as without the
launcher: nothing is reserved or drawn around it, with one exception, the [tag edge in a
terminal](#the-tag-edge-in-a-terminal) of a session that has a tag. The environment is the same but
for `CLAUDE_AGENT_BOARD_PROGRAM_PID`, the program's process id, which tells the session it was
launched (see "The board in every launched session"). The session is also given the hook set, which
makes it report its state to the board (see [What a launched session
reports](#what-a-launched-session-reports)), in one `--settings` argument, and its Bash commands
find `agent-board` on their `PATH`. What the launcher adds is control: the session survives the
terminal closing, and you can list it, join it from another terminal and let go of it.

```text
agent-board launch [--host | --cage] [--name <NAME>] [--cwd <DIR>] [--no-terminal] [--] [ARGS]...
agent-board list
agent-board attach <NAME>
agent-board detach <NAME>
agent-board kill [--force] <NAME>...
agent-board kill [--force] --all
```

```sh
agent-board launch                      # claude-cage in this directory
agent-board launch --host               # claude on the host
agent-board launch --resume             # claude-cage, resuming a conversation
agent-board launch --host -c "fix it"   # claude on the host, with -c "fix it"
agent-board launch --name api --cwd ~/code/api
                                          # claude-cage named api, started in ~/code/api
```

- `--host` runs `claude` and `--cage` runs `claude-cage`; with neither it is `--cage`. Giving both is
  an error.
- `--name <NAME>` names the session, `--cwd <DIR>` is the directory to start the program in, and
  `--help` shows the launcher's help (`agent-board <command> --help` works for each command).
- `--no-terminal` starts the session without a launching terminal (see [Leaving and
  rejoining](#leaving-and-rejoining)).
- The launcher's options come first. From the first word it does not recognise, that word and
  everything after it go to the program unchanged and in order, so `launch --resume` gives
  `claude-cage` `--resume`, and a mistyped launcher option reaches the program, which reports it.
  Options are recognised only in their exact spellings, with no abbreviations. The one change to the
  program's arguments is the hook set's `--settings` (see [A `--settings` of your
  own](#a---settings-of-your-own)).
- A leading `--` ends the launcher's options and is not passed on. It is needed only when the
  program's first argument is spelt like a launcher option (`--name`, `--cwd`, `--host`, `--cage`,
  `--no-terminal` or `--help`): `launch --name api -- --name x` names the session `api` and gives the
  program `--name x`.
  A first word `host` or `cage` is simply the program's first argument.
- `agent-board launch -- --resume <id>` in the session's directory puts an ended session back on its
  old row. A [pause and a silence](#pausing-and-silencing-a-session) stay, as does the [session
  tag](#the-session-tag), and nothing is typed. The board can also [start the session
  itself](#starting-an-ended-session-again).

### Linking to the board

A session started with `agent-board launch` is linked to its board session, so it has a tab on the
board while it runs, and the board's session carries `controllable`, `location` and `cwd`. At every
session start it reports its id, directory and the process id of the nearest `claude` above it to
the board server, which looks for the session host in the control-socket directory and links the
session only when that process is the host's program. The report prints nothing unless the server
refuses it at the session's start, never starts the board server and never fails the session, so it
does nothing while the server is not running. A session event of a launched session that has no link
yet (see [What a launched session reports](#what-a-launched-session-reports)) sends the same report,
unless it is the session's end or comes from a subagent, and the session's start sends it whatever
link the session has. `/clear` and resuming give the session a new id in the same session host, and
the report moves the link to it. The old session id is then released: its lifeline is ended, so it
stops being live at once, and its board is deleted when it holds nothing but the link (no title, no
items, nothing else), otherwise kept, unlinked, as an ended session with everything it holds, so no
leftover "Untitled session" tab stays. Only the board that held that session host's link is
released; every other session is untouched. Every report that links comes from a session's own
program, so the session id that loses the link is always released.

A `sid` whose link was moved is `moved`: the link it held is now held by another `sid`, and the server
remembers which. It keeps "old `sid` to new `sid`" in memory for an hour. Remembering a move to a `sid`
drops what was remembered as moved away from it, so going back to an earlier id leaves no circle, and
a restart of the server forgets every move. `GET /api/board` gives them as a top-level `moved`, an
object from old `sid` to new `sid` (`{}` when there is none), beside `sessions` and `unreadable`. A
move is not a link: the link is in the board file, and `moved` decides nothing but where a page looks.

A top-level `command` names the board's own program, the launcher's path or else `agent-board`; the
page writes it into what "Copy for agent" copies.

`GET /api/board` also gives a top-level `starting`, the starting sessions (see [When the session asks
something first](#when-the-session-asks-something-first)) as `{"name", "location", "directory"}`
objects sorted by name, `location` being `host` or `cage` and `directory` the one the start asked for
(`[]` when there is none). A starting session is never among `sessions`. Once `POST /api/start` has
answered, the page opens the session's terminal by its name. When a starting session registers, the
page on its terminal opens the Control view of the new `sid` in its place, rewrites the address to
`#<sid>/control` and hands the terminal over as it does when it follows a move. The session size
changes once, to fit the Control view, which has the message box and, in a wide window, the reading
view beside it. If the focus was in the terminal, it goes into the new one; a focus anywhere else is
left where it is.

An open page follows the move. At every board poll, on load and when the address changes, a page
whose wanted `sid` (the one in the address, or else the one on screen) is gone from the board goes to
the `sid` that `moved` leads to. Where the wanted `sid` is still on the board as an ended session,
whose link has moved on, the page follows only if its terminal was on screen (the Control view, alone
or in its pane of the side-by-side layout) or the address has the Control form (`#<sid>/control`); a
page showing only the reading view of the ended session's board stays there, and that board stays
reachable under its own address and among the ended sessions. The page follows a chain of moves and stops at a circle, at a `sid` that is
not on the board and after 10 steps. It rewrites the address in the same form, carries the remembered
view over to the new `sid` and leaves tabs that are not on screen alone. If the focus was in the
terminal when the page replaced it with the new one, the focus goes into the new terminal; a focus
anywhere else, such as the message box, is left where it is. Text in the message box stays in it.
A page that was asleep for
more than an hour, or was open across a restart of the server, finds no move and falls back as it
always did: to the session on screen, then to the first live one, or it shows the ended session's
board.

Claude Code ends the old session before it starts the new one, so for a moment the old `sid` is not
live and has no move yet. While the page's terminal connection for it is open and the server has not
said over it that the session ended, the page holds the terminal for up to two polls (about 4
seconds) instead of showing the session as ended. A session that really ended is shown as ended at
once when its session host says so, otherwise after those two polls at the latest.

A follow closes the old terminal connection and opens the new one. The session size stays as it is in
between, and the new terminal takes the size again if the page is active then.

The report of a launched session carries its session key, and the server checks the link against it.
A session resumed in a second terminal while the first still runs keeps its tab with the first, and
the second says so when it starts. A Claude started outside its terminal's process tree with an
inherited session key gets no tab link and says so. When the server cannot check a key just then, it
leaves the tab as it is, and the session says that as well.

A nested run is a `claude` started by a process of a running session, such as a `claude -p` run from
the session's Bash tool. It never takes the link. On the host the server decides: a report whose
nearest `claude` runs under the session host's program, not as that program, is answered as not
controllable and changes nothing (no board, no link moved or removed, no lifeline), so the session
keeps its tab and its Control view. In a cage every report carries the wrapper's process id, so the
hook decides there: `event` looks at the processes above it and, when a second process named
`claude` is above the nearest one, sends no report. The cage's process tree ends at the cage's first
process, so nothing outside the cage counts; on the host the hook does not apply this rule.

When the server starts, it removes the dead sessions whose board was not changed for 30 days, with
their registration records and lifeline files (see [Cleaning up](#cleaning-up) for what a dead
session is). A live session keeps its board however old it is, and so does an old file that cannot
be read as a session's board. The start also removes every board that is bare (it holds nothing but
what a registration report creates), holds no link and is not live, together with its lifeline file.
A bare board that holds a link is kept by this, as is a board that cannot be read and a board whose
lifeline cannot be checked; a failed removal is logged and does not stop the start. Removed boards
do not come back when an earlier binary is run. Every registration report for a controllable session
starts a lifeline again, and so does every command with which a launched session writes to its own
board, so a session released by mistake comes back by itself. So does one whose report was missed: at
the session's next event the server asks for the report again, which starts the lifeline. A command
that names another session, or that a nested run gives, starts none. The links are kept in the board
files, so a server restart does not lose them.

Every report is recorded in `events.jsonl` as a `registration` event (see [Security](#security)), so
you can see afterwards why a session was or was not linked. When the server asks a session for its
report again, it records a `report_wanted` event with the `reason`: `no_lifeline` when the session is
linked to the session host the event came from but is not live, `other_session_host` when it is linked
to another one. The `registration` event of such a repeated report has `again: true`. Its outcome is
`superseded` when the board of another session holds the link of the same program: a repeated report
does not take it from there and changes nothing.

### Recording a session

`agent-board launch --record <DIR>` writes a recording of the session into `<DIR>`, which is
created when missing and must not hold a recording already. The option is not shown in `--help`; it
is for studying how a session behaves, and what it records is what the program printed, so keep a
recording private. The recording is two files:

- `output.bin` holds everything the program printed, as it came.
- `events.jsonl` holds one event per line, each with a `time` and an `offset` into `output.bin`:
  `start` (the size the session began with), `output` (a stretch of `output.bin`, with its
  `length`), `size` (a new size), `owner` and `end` (with the `exit_code`).

An `owner` event says who owns the session's size afterwards: the `viewer` number and its `kind`
(left out when nobody owns it), and the `reason`: `typed`, `focus_report`, `page_asked`,
`browser_input`, `desktop_joined`, `gave_up`, `owner_left` or `handed_over`, the last one in older
recordings only. It comes beside the `size` event of the same change, written just before it, and
also when the owner changes without the size changing. Viewers let go before the recording ends, so
it usually has an `owner_left` event just before `end`. A session that is not recorded writes
nothing of this. An older binary cannot read a recording that has `owner` events.

### The board in every launched session

Every interactive session started with `agent-board launch` keeps its board, on the host and in
cages, without anyone turning it on. The launcher has no way to start a session without its reports:
a session meant to stay off the board is started with plain `claude`.

A launched session has the hook set (see [What a launched session
reports](#what-a-launched-session-reports)). With it, the board does this by itself:

- the session's tab and its title;
- its state, and the line it gave when it said that it finished;
- the dialogs and permission prompts open in its terminal, and the end of a turn with the end of the
  last message;
- typing your [answers](#answers-from-the-page) into the session;
- listing the [pull requests](#pull-requests-that-list-themselves) it opens with `gh pr create`.

What is left for the session is to record a decision it needs from you, to record an action that only
you can take (merging a pull request is one), and to say that it is finished, with `agent-board
finished ['<one line>']`. `finished` means that the session's own part is done; items for you can
still be open. The board stores it, with the line (cut at 500 characters), until the session's next
turn begins. A message sent while the session is still working begins no turn, so it stays then. The
page shows the session as "Finished", with the line [under "Result"](#the-closing-note).

#### The start note

The launcher tells the session all this in the start note, which a hook of the hook set adds to its
context. The hook runs at every start, resume, `/clear` and compaction. On a resume Claude Code adds
the note only if the conversation does not already hold the same text. The text is the same for every
session: it holds no session id. It has the session record as a [report](#reports) what you are to
read, and act on your reply to one. It says that a message which begins `Board: pause` or
`Board: resume` comes from a button you pressed (see [Pausing and silencing a
session](#pausing-and-silencing-a-session)), and that the session is to do what it says. It also has
the session ask its decisions in plain text (an open question dialog would take a typed answer as its
own), put the commands you must run on the item, and never put secrets on the board. Only the main
session writes to the board; a subagent does so only for a row a skill hands it. You see nothing of
the note in the terminal.

The same hook adds the checkout's `bin` directory to the end of `PATH` for the session's later Bash
commands, on the host and in a cage, through the file Claude Code names in `CLAUDE_ENV_FILE`, so the
session calls `agent-board` by its name. It hands on `AGENT_BOARD_PORT`, `AGENT_BOARD_STATE`
and `AGENT_BOARD_RUNTIME_DIR` the same way, where they are set. When the file is not named or
cannot be written, the note gives the command's full path instead. Claude Code waits for this hook,
for at most 10 seconds. It contacts nothing, starts nothing and always succeeds. A headless run
(`claude -p`) gets no note.

#### The commands

`item`, `show`, `done`, `finished`, `initiative` and `deployment` act on the session they run in,
which Claude Code names in `CLAUDE_CODE_SESSION_ID`; in a subagent that is the main session's id.
`--session <SID>` names another session, and outside a session it is required.
`agent-board <command> --help` is the reference for each of them.

#### What still depends on the session

No hook makes a session record an item or say that it is finished. A question it asks without
recording a decision shows on the board only as an ended turn. How often sessions did what the note
asks, as runs followed, on Claude Code 2.1.357:

| What the session has to do                               | sonnet | haiku |
| -------------------------------------------------------- | ------ | ----- |
| Record a decision, and act on the answer                 | 8/8    | 8/8   |
| Record an action, with its commands                      | 8/8    | 8/8   |
| Record a pull request for you to merge as an `action`    | 8/8    | 7/8   |
| Name the option it recommends, or what the item unblocks | 8/8    | 8/8   |
| Say `finished` once, after the work and not before       | 8/8    | 6/8   |

The runs used short made-up tasks, with several of these cases in one session. While it waited for a
decision, haiku said `finished` too early in one of 8 runs, sonnet in none. That a subagent writes
nothing, and that items reach the right board after `/clear` and after `/compact`, was seen in one
run each, on sonnet only: that is not enough to rely on. The sessions rarely ran `--help`, so a field
the note does not name was mostly left out.

The note is 2,023 characters long with the command on the `PATH`. It cost 528 input tokens at every
start, measured in one run on each of the two models before the note told of reports; the present
text has not been measured. A resume of a conversation that already holds the note adds none.

### What a launched session reports

A session started with `agent-board launch`, or [from the page](#starting-a-session-from-the-page),
reports its state to the board by itself, on the host and in a cage. It costs the session no tool
call and no tokens.

It also reports its tool calls and the start and end of its agents, from which the board says [what a
running task does](#what-a-phase-and-a-task-are-doing).

The reports come from Claude Code hooks that the launcher gives the session in a `--settings`
argument (the hook set), not from `~/.claude/settings.json`. All but the one of [the start
note](#the-start-note) run `agent-board event <name>`, which reduces the hook's input to a session event (see [Security](#security) for what that
holds) and posts it to the board server. For each command of
[`AGENT_BOARD_PR_COMMANDS`](#pull-requests-opened-by-another-command) the hook set has two further
entries. One entry, `PostToolBatch`, runs after every batch of tool calls: no other hook tells that
you refused a plan or a permission prompt with typed feedback, or a subagent's prompt in any way.
These hooks print nothing, but for the one at the session's start when the server refuses its
registration (see [Linking to the board](#linking-to-the-board)). They run in the background but for
three that Claude Code waits for: at an interrupt, where the hook stops waiting for the server
0.9 seconds after it starts and Claude Code ends it after 3 seconds, and at the session's start and
end, for at most 10 seconds each. The one at the start sends the registration
report before the event, so a session that is started again is live and controllable at once; the
one at the end ends the session's lifeline, also while the server is not running. When a report was
missed, the hook of the start itself or of a later event sends it again after its event, as soon as
the server asks for it; an event of a subagent and the session's end never do. Like the
registration report, they never start the board server and never fail the session, so what happens
while the server is not running is not reported later.

#### The states

The page shows the state on the session's tab, its row in [the sessions list](#the-sessions-list),
and in the session's header as a state mark and text, with a time where there is one. In a window
narrower than 900 px the bar at the top of the page has the mark and text instead, with a time only
in "Working, no word" (see
[On a desk and on a phone](#on-a-desk-and-on-a-phone)). The header and that bar show the mark of the
state alone. A session's row, and its mark in the rail of the closed list, also take account of what
waits. In the rail every session of the group "Waiting for you" has the amber square, whatever its
state. A row of that group has it too, unless its amber number already says that something needs you:
the mark then says what the session does, and is a grey ring where the state itself is a wait. The
first line that applies wins:

| State                   | Meaning                                                                                                                                                   | State mark       | Header, where it differs                     |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | -------------------------------------------- |
| Ended                   | The session has ended.                                                                                                                                    | Faint ring       | Session ended                                |
| Ending                  | The session is being ended.                                                                                                                               | Accent dot       |                                              |
| Starting                | Started [from the page](#starting-a-session-from-the-page) and not registered yet.                                                                        | Accent dot       |                                              |
| Blocked in the terminal | A dialog is open in the terminal: a question, a plan to approve or a permission prompt, of the session or of one of its subagents.                        | Amber square     |                                              |
| Working, no word        | A turn runs as in the next line, and nothing has been heard of the session for more than 30 minutes: no change of its board or its state, and no call.    | Accent dot       |                                              |
| Claude is working       | A turn is running, or it ended while a background task still runs.                                                                                        | Accent dot       |                                              |
| Stopped on an error     | It is your turn, and the turn ended on an error of the API, such as a reached limit.                                                                      | Amber square     | Your turn: the last turn stopped on an error |
| Waiting for you         | It is your turn, and open decisions or actions on the board wait for you, not yet handed back.                                                            | Amber square     |                                              |
| Finished                | It is your turn, and the session reported its work finished (`agent-board finished`) and has begun no new turn since.                                     | Green check mark |                                              |
| Your turn               | The turn finished or was interrupted, or the session has just started, was cleared or was resumed.                                                        | Grey ring        |                                              |
| (no label)              | None of the above: the session has reported nothing yet. Also a starting session whose terminal may not be connected again, whatever else is known of it. | Grey ring        | Idle                                         |

The header says after the state for how long it has lasted, such as `Claude is working · for 3 min`
or `Your turn · for 5 min`; in "Working, no word" that is how long nothing was heard. "Finished" and
"Stopped on an error" say how long ago that was, in a part of its own: `finished 9 min ago` and
`stopped 7 min ago`. "Session ended" and "Idle" say when the session was
last heard of, as `last active 5 min ago`, and "Ending" and "Starting" have no time. The header of a
starting session is its name alone, and a board that cannot be read has a header of its own. A state
that time alone changes shows within 30 seconds, also while no board changes.

Where Claude Code names the kind of the error, "Stopped on an error" and its header go on with it
after a colon, as in "Stopped on an error: the rate limit was reached". The kinds are "the rate limit
was reached", "the API had an error or was overloaded", "the sign-in failed", "the organisation does
not allow this sign-in", "the account is on hold", "there is a billing problem", "the API refused the
request", "the model was not found", "the answer reached the output limit" and "the cloud credentials
could not be loaded". An error of no known kind has nothing after the words.

A row has the [count of the session](#the-count-of-a-session) at its end when there is any: a
working session with open items stays "Claude is working", and a finished one with unread reports
stays "Finished". The header has no count.

A session has at most one trouble, the first of these that applies. The second line of its row says
that and nothing else, and its header says it too, after a sign:

1. the board could not be read: "This board could not be read";
2. an answer could not be delivered: "Could not deliver.";
3. one was sent and not confirmed: "Sent, not confirmed.";
4. the board reports that the session could not be ended: "Could not be ended".

Only the first also shows on an ended session. A failed ending is a trouble, not a state, so the
header never hides the state for it. Neither that sign nor a state mark has a name, as the words
beside it say what it shows, and the tooltip of a row is its title and
[the second line](#the-sessions-list). The tooltip of a count says the
[words](#the-count-of-a-session) of the table there, and its name is "1 needs you" or "N need you",
"N to read" with reports alone, or "C in all: N need you, M to read" with both.

"Blocked in the terminal" ends when the dialog is seen to be over:

- a question or a plan: when it is answered, approved or refused, also with typed feedback, or when
  the turn of the session or subagent that asked ends;
- a permission prompt: when you deny it, when the allowed call ends, or at the next step of the
  session or subagent that asked, which is its next `Bash` or `Agent` call, question or plan, a task
  it creates or completes, or the end of its turn. Claude Code says nothing at the moment you allow a
  prompt, so the tab still says blocked while the allowed command runs. Of calls that Claude makes
  together, it reports the end once all of them are over;
- any of them: when you interrupt, when the session ends, and at a `/clear` or a resume.

#### Dialogs on the board

A dialog open in the terminal of a session or of one of its subagents also shows on the page, as an
item under "Needs you". It is answered in the terminal, so its one control is "Open Control view",
which an open item has when the session has a [Control view](#the-control-view).

| Dialog              | What the item says                                                        | How it can end                                       |
| ------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------- |
| A question          | The questions with their options and the options' descriptions            | "Answered: …", "Dismissed", "Closed in the terminal" |
| A plan              | "A plan waits for approval"; the plan itself is not on the board          | "Approved", "Rejected", "Closed in the terminal"     |
| A permission prompt | "`<tool>` wants to run", with the description of a `Bash` or `Agent` call | "Denied or dismissed", "Closed in the terminal"      |

An item of a subagent's dialog says "Asked by a subagent.", and one whose question the board did not
get says "A question waits in the terminal". The answers to several questions are listed each with
its question, and a question answered with no answer reported says "Answered in the terminal".

An item ends when its dialog is seen to be over, by the rules of [when "Blocked in the terminal"
ends](#the-states). Claude Code says nothing at the moment you allow a permission prompt, so an
allowed prompt stays listed until its command ends or the session or subagent that asked takes its
next such step, and it then says "Closed in the terminal". So does a dialog that gave way to another
one of the same session or subagent. A refusal that no interrupt reports is known
by the fixed words Claude Code begins the call's result with; if a version words it otherwise, the
item still ends at that moment, but as "Closed in the terminal". An ended item counts nowhere and
stays for a minute, at most the latest five of a session. After a restart of the board server the
items are gone, though the session still shows as blocked.

#### The end of the last message

The page does not show it. When a turn has finished, the board server keeps the end of Claude's last
message and sends it in `GET /api/board`: its last 5 lines that are not blank, at most 400 characters,
with `…` in front when something was cut. It goes when the next turn starts. A turn that stopped on an
error, one that you interrupted and one that ended while a background task still runs have none. A
restart of the board server forgets it.

#### The closing note

The line a session gives with `agent-board finished` stands in its header under "Result", until a new
turn begins. It is not shown while Claude works.

The server also sends what a working session said it is doing: the description of a `Bash` or `Agent`
call, a subagent's included, or the subject of a task it created. The page does not show it, but
counts it as word of the session. It is kept in the server's memory only. The state itself is in the
board file and survives a restart.

#### A `--settings` of your own

Claude Code uses only the last `--settings` it is given, so the launcher passes exactly one. Yours,
inline JSON or a file (read on the host, relative to the session's directory, for a cage too), is
merged with the hook set: your hooks come first for each event, and everything else in it stays as
it was. Of several `--settings` the last one counts. For `claude-cage`, `claude`'s arguments are
those after the first `--`, and the `--settings` goes right after it (the launcher appends the `--`
when there is none).

#### When a session cannot be given the hook set

Every launched session gets the hook set; there is no setting for it. A launch that cannot give it
starts nothing: it ends with exit status 1 and one line on standard error, `agent-board: launch:
<reason>`, which also says what to change. A start from the page shows the same reason. It fails
when

- your `--settings` cannot take the hook set: it has no value, its file cannot be read, it is not a
  JSON object, it is over 100 KiB, it sets `disableAllHooks` to `true`, or its `hooks` is not an
  object or holds something else than a list for an event of the hook set;
- the session is to run in a cage and `AGENT_BOARD_PORT`, `AGENT_BOARD_STATE` or `HOME` does not
  say where the board is;
- the launcher's own executable is gone, because the binary was removed or replaced while it
  started.

### Names

A session's name is the one you give with `--name`, or else the name of its directory (characters
other than letters, digits, `.`, `_` and `-` become `-`), with `-2`, `-3` and so on added when that
name is taken. A name is unique among the running sessions, and a taken `--name` is refused. A name
has up to 64 letters, digits, `.`, `_` and `-`, and does not start with `.` or `-`.

### Leaving and rejoining

Closing the terminal does not end the session. List the running sessions with:

```sh
agent-board list
```

It shows each session's name, its kind (`claude` or `shell`), where it runs (host or cage), its size,
the desktop viewers (terminals) and browser viewers (Control views in a browser) showing it, and its
directory. A `shell` is a session host that runs a shell and was started without a launching
terminal; nothing starts a shell yet. A Claude session can be started without a launching terminal
too, with `agent-board launch --no-terminal`: the launcher draws nothing and reads nothing where you
run it, stays running there until the session ends, and you join the session like any other. The
session is 100 columns by 30 rows until a viewer takes its size, and its program is told it has an
`xterm-256color` terminal with 24-bit colour. The board uses this to [start a session without a
window](#starting-without-a-window). Join a session from any terminal on the host:

```sh
agent-board attach api
```

Several terminals may show one session at once, the one it was launched from included. No key
detaches. Close the terminal, or let go of the session from anywhere:

```sh
agent-board detach api
```

`detach` makes every terminal let go, the launching one too, which shows a note and can then be
closed. The session carries on and can be joined again. It ends when its program exits, or when
`kill` ends it, and the launcher then exits with the program's exit status.

### Ending a session

`kill` ends named sessions without attaching to them:

```sh
agent-board kill api
agent-board kill api web
agent-board kill --all
agent-board kill --force api
```

Each session named ends for every terminal and viewer showing it, the one it was launched from
included, and each terminal gets its prompt back as when the program exits on its own. The program
is asked to terminate (SIGTERM, and SIGCONT so that a program stopped with Ctrl+Z receives it) and
is killed if it has not ended after 10 seconds. For a cage session the container is removed by force
first, so none is left behind; `podman` must be on `PATH` for that.

`kill` returns when the sessions are gone. It prints one line per session ended and one line on
standard error per session it could not end, and its status is 0 only when every session ended. An
unknown name fails as in `attach`, and the other names are still ended. A session that is already
ending is waited for. `--all` ends every running session at once, Claude sessions and shells alike,
without asking, and with no running session it says so and succeeds. Names together with `--all`, or
neither, are usage errors and nothing is ended.

A shell is ended as if its terminal had been closed: it is sent SIGHUP (and SIGCONT) instead of
SIGTERM, which an interactive shell ignores, and is killed if it has not ended after the same 10
seconds. A job the shell leaves running in the background is not ended with it. A shell also ends by
itself when it has been unused for long (see [Where it runs](#where-it-runs)).

The program is not asked about unsaved work. To end a session politely instead, attach to it and
exit the program. `kill` needs neither the board server nor a terminal.

A session whose session host is silent, speaks another protocol version, cannot be read or does not
go is not ended, and the error names `agent-board kill --force <name>`, which ends it. `--force`
first tries the ordinary way, so a session that answers ends exactly as without it. Only when that
fails for one of those reasons does it end the session host itself: SIGTERM and SIGCONT, and SIGKILL
if it still holds the session's name after 5 seconds. The program loses its terminal then and
normally ends with it, but `kill` does not check that, and the container of a cage session may keep
running. The only process it ever signals is the `agent-board launch` or `agent-board launch-shell`
that holds the session's name in this runtime directory; if that name is held by anything else, it
signals nothing and says what it found.

The board page can end a controllable session the same way, from the session's menu (see [Ending a
session from the page](#ending-a-session-from-the-page)).

### Size

A session has one size, that of the viewer used last. Typing in a terminal gives the session that
terminal's size, as does clicking into its window while the program has focus reporting on (Claude
Code's fullscreen renderer does). A browser page that shows the session's Control view gives it the
size that fits the page by itself when you open or use it. Looking elsewhere resizes nothing (see
[The Control view](#the-control-view)). A terminal smaller than the session shows a notice until you
type or enlarge the window; a larger one shows the session in part of its window.
`launch --record` writes down who owned the size and why (see [Recording a
session](#recording-a-session)).

### The tag edge in a terminal

Every desktop terminal that shows a session with a [session tag](#the-session-tag), the one you
launched it in and each one you attach, draws a thin line in the tag's colour along its last row. The
session host draws it. That row is held: the program's output never reaches it, so the line covers
nothing. The session is told one row fewer than the terminal has while that terminal owns its size. A
terminal of fewer than four rows gets no line and holds no row. The browser's Control view never gets
the line.

The line follows the tag as you change it, and goes when you take the tag away, when you detach and
when the session ends. A change made while the program's cursor waits to wrap at the last column, or
a terminal that joins then, shows no line or the old one until the next output.
`AGENT_BOARD_TAG_EDGE`, among the [settings of the board service](#the-board-service), switches the
line off.

The limits:

- A session that runs across an update of `agent-board` gets the line only when it is started again.
- An attached terminal ended by a signal may keep the line on its last row until the shell writes.
- A program that asks the terminal for its size is told one row more than it has.
- Six terminal emulators keep their scrollback above a held row, by their sources and not by a trial.
- **Not tried in a real window:** how an emulator draws the line in your font, what a resize does to
  it before it is drawn again, and whether it flickers.

### Where it runs

The commands run on the host only; inside a cage they refuse. The control sockets are in
`$XDG_RUNTIME_DIR/agent-board/`, a directory private to the user that no cage can reach, so
`$XDG_RUNTIME_DIR` must be set. If the launcher is killed outright, a guard process restores the
terminal, but the session is lost. The session host of a shell, and that of a session started with
`--no-terminal`, has no launching terminal and no such guard.

A launcher given a `--name` that fails, or whose program ends before a board server joined the
session, leaves `<name>.error` next to the control sockets, for the board's own use. A program ended
by `kill` counts as its program ending; `kill` writes no `.error` file of its own. The report of a
shell holds its exit code and none of its output.

A shell started by `launch-shell` also leaves `<name>.record` there: when it started, which process
attached as a desktop viewer or as the board server and when it left, and how the shell ended. It
holds nothing that was typed or shown, and it stays until another shell of the name starts or
[`cleanup`](#cleaning-up) removes it. A record without an end belongs to a shell that still runs, or
whose session host was killed.

A shell that has been unused for 12 hours in one stretch is ended as if its terminal had been closed:
SIGHUP (and SIGCONT), then SIGKILL if it has not ended after 10 seconds. The session host looks once a
minute. It is in use while a viewer is attached or any other process of its terminal session is there:
a job in the foreground, in the background, stopped or disowned. A command built into the shell, such
as a waiting `read`, and a half-typed line do not count. Time in which the machine is suspended does
not count either. A Claude session has no such limit and leaves no record.

A terminal that joins later sees the session's current screen. This is polished for Claude Code's
fullscreen renderer; with the classic renderer a terminal that joins later sees the visible screen
only. A viewer that joins a shell also gets the newest rows above the screen, up to 2,000 of them; rows
and screen together take at most 500,000 bytes, unless the screen alone takes more.

### Warnings

> **Do not press Ctrl+Z in a launched session.** It does not suspend to the shell as it does with
> plain `claude`. It can hang the session or leave the terminal broken, on the host and in a cage.

## The Control view

The board page can show a controllable session's terminal, live, and type into it. A session has up
to three places:

- **Inbox:** the board's items.
- **Initiative:** the [initiative section](#the-initiative-section), for a session that has one.
- **Control:** the terminal, the Control view, for a live controllable session.

In a window 900 px wide or more, by touch as with a mouse or trackpad, the Inbox or Initiative and the
Control view are shown side by side (see [Both views side by side](#both-views-side-by-side)), and
a row of tabs under the session's header chooses between Inbox and Initiative: Inbox with its
number, Initiative with a round mark while a phase waits for you. In a narrower window the bar at
the bottom of the page chooses among all three places. The number on the Inbox is the [count of the
session](#the-count-of-a-session) without the one for a stop on an error, and it stays in sight in
the Control view. The Control view has no search, and the page's keyboard shortcuts are off while
the focus is in it, except `[` and `]`, which are off only in the terminal and the message box.
The Inbox and Initiative together are called the reading view below.

The address says which place is open: `#<sid>` is the Inbox, `#<sid>/initiative` Initiative and
`#<sid>/control` the Control view, so a link to any of them can be shared or bookmarked. An empty
address is the list of sessions on a phone. The browser tab's title names the session on screen, as
"(2) <title> - agent-board", with the number of what waits for you on all sessions that are not silenced. The page
remembers per session in the browser whether you last used the Control view, so a session you switch
to with `h` and `l`, or beside the list, comes up there again; an address with a fragment always
wins. A session you choose from the list on a phone always opens at the Inbox. A session started from the page that has not registered yet has no `sid`; its address is
`#starting:<name>` (see [When the session asks something
first](#when-the-session-asks-something-first)). When a session's link moves to a new `sid` (after
`/clear` or a resume), the page follows it and rewrites the address to the new `sid` in the same
form, `#<new sid>/control` included (see [Linking to the board](#linking-to-the-board)). In the
side-by-side layout the Control view, unless it is closed, stands beside whatever the address names.

- **A session that has not reported its terminal yet** cannot be reached and has no Control place;
  side by side it has no Control pane and no rail, and the reading view says why under the session's
  header. This passes with the session's next report.
- **A session that has ended** has no Control place either, and no Control pane or rail; side by
  side the reading view shows "This session has ended." under its header. To start a new one, see
  [Starting a session from the page](#starting-a-session-from-the-page).
- **A live session** shows its terminal and the message box, and by touch the key row too (side by
  side only while the focus is in the Control view). In a window narrower than 900 px they stand
  under the bar at the top of the page, which shows the state of the connection while there is none
  (see [On a desk and on a phone](#on-a-desk-and-on-a-phone)).

The terminal brings its own symbols fonts, so the icons of a status line or prompt show on a device
that has no Nerd Font, the padlocks and other symbols of the older Nerd Fonts 2 among them.

The terminal shows the session as it is now, at the session size, scaled down to fit the width of
the screen. A session that was started before you opened the page shows its current screen, with no
earlier history. This is polished for Claude Code's fullscreen renderer; with the classic renderer
the page shows only the visible screen at first.

The session keeps the size of the viewer used last, a page or a desktop terminal. The page you use
gives the session its own size by itself; there is no control for it. A page that shows a session's
Control view, is visible and whose window has the focus (an active page) takes the size when it
becomes active, also after a reconnection, and when you use it. The page that owns the size then
follows its room (the window, a phone or tablet turned, the panes, the on-screen keyboard, the
message box) once the room has settled, for as long as it is visible, with or without the window's
focus. A hidden page asks for nothing and is measured again when it is shown. A tablet that shows
the terminal takes the size like any other page that shows one, side by side too. The room is what
the terminal has between its top and the bottom of the window (the visible viewport by touch), less
the message box and the key row under it, and in a window narrower than 900 px less the bar of the
places and the gaps around it; there is no minimum height in pixels, but the session never gets
fewer than 5 rows. In a window narrower than 900 px it never gets fewer than 60 columns, and in the
Control view of the side-by-side layout never fewer than 40: there it gets the columns that fit the
pane at the terminal's own text size. Where the room is narrower than those fewest columns, the page
shows them scaled down. In a narrower window the Control view uses the window's full width; the
reading view keeps its reading column. In the side-by-side layout the room of the Control pane
counts, also while you only read the reading view, and scrolling the reading view does not change
it.

Opening the Control view, and every reconnection of an active page, asks for the size once, after
the room has settled (about a quarter of a second), so a page whose layout is still moving does not
resize the session several times. Showing the page's browser tab again in a focused window, and a
click or a key in the Control view, take the size at once. A window that gets the focus back takes the
size only when the focus is held for about 300 ms, so a window you pass through on the way to another
does not take the size from another viewer.

Looking elsewhere resizes nothing. The session keeps its size when you show another session, show the
Inbox or Initiative in the place of the Control view, close the Control view of the side-by-side
layout, hide the browser tab, move to another window or close the page, and when the page's
connection is lost or the board server restarts. A desktop terminal gets its size back when you use
it: by a click into its window or a switch to it where the program has focus reporting on (Claude
Code has), otherwise by the first key there. A page that owned the size and was closed, or lost its
connection, leaves nobody owning it until a viewer is used; a desktop terminal that attaches
meanwhile owns it. A page that reconnects without the focus owns nothing until you use it. A
connection that dies without saying so, such as a phone that lost its network or a laptop that went
to sleep, is noticed too: the board server pings the page every 2 seconds and ends a connection it has
heard nothing from for 6 seconds. A page that is only slow is kept as long as it answers.

A page loaded before an update of the board may still send that it gives the size up; the size stays
as it is then. A session started before the update keeps its earlier session host until it ends: that
one hands the size to a desktop terminal 5 seconds after the connection of the page that owned it
ended, and at once where the `release` of a page older still reaches it.

- **Two pages on one session**, such as a phone and a desktop browser: the one you used last
  (opened, focused, tapped or typed into) owns the size, and the other shows the session scaled
  until you use it. A narrow Control pane that owns the size can leave the session with fewer than 80
  columns, also after you closed it, until you use another viewer.
- **A desktop terminal and a page showing the same session on one screen** cannot both fit: one of
  them shows the session at the other's size, with a notice in a smaller desktop terminal and a
  scaled picture in the page.
- **Every change of the session size** is one the program redraws for. With the classic renderer each
  redraw prints the screen again into the scrollback.

When several pages and a terminal window ask at almost the same moment, the board decides for all of
them and tells every page who has the size and what it is, so they do not end up with different
ones. A page's request is answered within 3 seconds: the size is as the page wants it, something else
came first, or it is not known yet. After "not known yet" another answer follows when the board learns
more. The board's request to the session can wait longer than that; each wait has its own end:

| What the request waits for                                                       | What ends the wait                                                                                                     |
| -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| The page has just joined and is still being sent the screen                      | The end of that screen                                                                                                 |
| The board has never read the session's size                                      | The first screen the session sends; there is no answer before it                                                       |
| The connection to the session is lost                                            | The next connection. After three attempts, 1 second apart, the page is told that the session has ended                 |
| The session has the request and is known to confirm what it did                  | Its confirmation, or the end of its connection or the page's; there is no time limit                                   |
| The session has the request and is not known to confirm, as one started long ago | A change that shows it was done, a confirmation, or 3 seconds; a request behind one of the board's own waits 6 at most |
| The session sends its screen again meanwhile                                     | The confirmation. What the request came to is then unknown, and the page stays at "not known yet" until it asks again  |
| The same page has asked again                                                    | The answer to the later request, which counts for both                                                                 |
| The page is gone                                                                 | Nothing; the request is forgotten                                                                                      |
| Typed input is ahead of it                                                       | The session reads that input                                                                                           |
| A message or an answer is being typed into the prompt                            | The end of that delivery, which has 5 seconds for its writes and 5 for its end                                         |
| Earlier connections of pages that left are still being emptied                   | Their end, after 60 seconds at most                                                                                    |
| The page fell behind and its session is joined again                             | The end of the old connection, after 10 seconds without progress or 60 in all                                          |
| Too much input of the page is waiting, so the board has stopped reading the page | Room for more; the request is not read before, and there is no answer                                                  |

So there are two exceptions to the 3 seconds: a session whose size was never read, and a page the
board has stopped reading. A page from before an update asks in the older way, without an answer, and
goes on working; once a page has asked in the new way, older requests on its connection are ignored.

To type, tap or click the terminal and use the keyboard; what you type goes to the session as typed.
Two inputs help on a phone:

- **The message box** sends text as one message, even with several lines. "Send" or Ctrl+Enter sends
  it, and the box empties. The session receives it as one paste followed by Enter when its program
  has switched bracketed paste on, and as plain text followed by Enter otherwise. It is also where you
  paste on a phone: hold a finger in the message box, choose Paste, then "Send". A long press on the
  terminal offers no Paste, because the terminal is not a text field you can edit, and a page opened
  over plain HTTP cannot read the clipboard, so the board has no Paste key either. The field is a
  filled pill, as high as "Send" and as the filled "Add images" button beside it.
- **The key row** has eight keys a phone keyboard lacks: Esc, Shift-Tab, the four arrows, Enter and
  Ctrl-C, all in one row on a screen 360 px wide too. A key does not move the focus, so it does not
  open or close the on-screen keyboard. Side by side the row shows only while the focus is in the
  Control view. With a mouse or trackpad there is no key row: a desk keyboard has those keys. The
  keys stand apart, the arrows in the shade of a keyboard's letter keys and the others in that of its
  function keys, and a pressed key takes a shade of its own, plainly apart from both. While the
  on-screen keyboard is open the keys, the message box and the ground under them take the colours of
  a phone's keyboard, where a pressed key takes the other kind's shade, and otherwise those of the
  page.

A session can also be given images (see [Images](#images)).

To scroll, drag a finger over the terminal or use the mouse wheel. With the fullscreen renderer,
Claude Code scrolls its conversation; with the classic renderer the page scrolls only what it has
received since it connected, which is the last 5000 lines.

The connection state shows above the terminal: "Connecting…", "Connected", "Reconnecting… (attempt
N)" and "Ended". When the connection drops, or nothing arrives for about 10 seconds (the server sends
something every 2 seconds), the page reconnects by itself, after 1, 2, 4, 8 and then every 10
seconds, and at once when you come back to the page. Every reconnection shows the session's current screen again. While not connected, the buttons are off and
the message box keeps its text. A page that is slow, or stops reading, never slows the session or
the other viewers: the board server drops what it cannot deliver in time and sends the screen again.

The page talks to the board server over a WebSocket, which joins the session as a browser viewer.
What the page sends and the session shows is recorded as described under [Security](#security).

### On a desk and on a phone

The page has two arrangements, chosen by the room the window has, for touch and for a mouse alike.
From 900 px of width the sessions, the reading view and the Control view stand
[side by side](#both-views-side-by-side), on a tablet or a large phone on its side as well. Below
900 px the page shows one view at a time. It does so in a wider window too where the safe areas at
the window's sides, such as those of a phone's cut-outs, leave the Control view less than its least
width beside the rail of the sessions and the narrowest reading view: with 59 px at each side, below
930 px. What this page says of a window narrower than 900 px holds there as well. The pointer (a
finger or a mouse) decides only how touch behaves: the size of what is pressed, the key row, the
on-screen keyboard, dragging over the terminal and the area of the handles.

From 900 px of width:

- **The sessions** stand in [a list](#the-sessions-list) at the side, headed by "Sessions", the "New
  session" button and the button that closes the sessions to [a rail](#both-views-side-by-side). In a
  narrow column, and by touch at any width, the heading and the close button have the first line and
  "New session" stands below. When not all rows fit, a line at the lower edge of the list says how
  many are below and how many of those are in "Waiting for you"; a press on it scrolls on. Below the
  list stand the warnings, when there are any, and at the lower edge of the window
  ["Pause all"](#pausing-resuming-and-silencing-on-the-page) and the Settings button.
- **The settings** open over the page from the Settings button, which shows a drawing alone and is
  named "Board settings". They hold [these groups](#the-settings). "Close", Escape, going back and a
  press beside them close them.
- **The handle at the list's edge** changes its width, 236 px at first (264 px in a window 1300 px
  wide or more) and from 184 to 360 px, by dragging or with the keys of the
  [divider](#both-views-side-by-side). A double click or Enter resets it. The browser keeps the
  width, under `agent-board.sessions`, like the split.

In a window narrower than 900 px the page has **two levels**: the list of
sessions, and above it one session. **A bar** stands at the top of both. It stays there, and what is
below it scrolls; the page as a whole does not move.

- **The list of sessions** is a page of its own. Its bar says "Sessions" and has the Settings
  button, and "New session" stands at the foot. It has the same rows as the list at the side, each
  ending in a chevron. The warnings are here, at the end of the page.
- **A session's bar** has a back arrow with the number of other sessions that wait for you, the
  session's displayed title in at most two lines, one in Control, with its state under it, and a menu
  button `⋯`. Beside the title stands the square of the [session tag](#the-session-tag), if the
  session has one. While the terminal of the open Control view is not connected, the state of the
  connection stands in place of the state. A press on the title scrolls to the top.
- **A bar at the bottom** switches between the session's [places](#the-control-view): Inbox, with
  the number of what waits for you, Initiative and Control. It floats in the middle, clear of the
  window's edges, and what you scroll shows through it, blurred; the end of a list scrolls clear of
  it. A press on the bar beside its buttons, or just under it, does nothing. Beside the bar floats
  the [message button](#a-message-from-the-reading-view), and the message box it opens stands in the
  place of both. Where the system asks for less transparency, more contrast or its own colours, the
  three are solid. Should a device stutter under the blur, `--places-blur: none` in
  `web/src/styles/tokens.css` takes it away.
- **Back**, by the arrow, goes from any place to the list. So does the browser's or the system's
  back, which also closes the settings, the menu or the form of a new session first. After a reload
  with one of them open, the first press of back changes nothing you see, and going forward or
  reloading opens none of them again. If you tap a notification while the open page shows the list,
  the system's back from the session it opens leaves the page instead. The arrow goes to the list.
- **The menu** begins with the session's whole title, which the bar may cut. It holds the [session
  tag](#the-session-tag), "Copy session ID", "Archive session" and, while the session is live, the
  state of the connection and "End session" (see [Ending a session from the
  page](#ending-a-session-from-the-page)). For a session whose board cannot be read it holds "Copy
  session ID" alone. A starting session has no tag, no "Copy session ID" and no "Archive session".
- **The settings** open from the Settings button. In a window of 700 px or less they fill the screen
  and have a "Sessions" back button; in a wider one "Close" closes them. Escape closes them too.

With a keyboard, `?` opens the list of the page's shortcuts (not in a window narrower than 900 px).
Among them, `1`, `2` and `3` open Inbox, Initiative and Control, `n` starts a new session, and side
by side `[` and `]` close and open the sessions and the Control view. `]` is listed only for a
session that has a Control view. `m` moves the focus into the
[message box](#a-message-from-the-reading-view). `j`, `k` and the arrows walk the rows of items, phases and tasks,
Enter opens the row by itself, and Escape closes it. Space marks an action done, opens a decision at
its answer, opens the Control view for a dialog that can be answered there, and shows or hides a
phase's tasks. While a tab of [the row of tabs](#the-control-view) has the focus, the left and
right arrows, Home and End choose a place instead of the session.

By touch in a window narrower than 900 px, while the on-screen keyboard is open for a field other
than the message box and the terminal, such as the search or a field of the start form, what is below the bar
takes the height above the keyboard, and the field is brought to the middle of it until you scroll.
A long press there selects what you read, such as an item's text, a report or a command, not the
buttons, the bar or the headings that fold.

By touch, while you type in a sheet, such as an answer or a reply, the sheet stands in the part above
the keyboard with the field and its button in sight, and what is behind it stays where it is. With
little room the sheet takes all of that part and its head is one line. With still less, the button
scrolls with the sheet's text, so scroll down to it. Closing the keyboard puts the sheet back.

By touch side by side, the on-screen keyboard leaves the panes where they are, fitted into the part
of the window it does not cover. Their widths stay, so the terminal loses rows only, and a field of a
pane that is typed in is brought to the middle of it, while what you read in the reading view keeps
its place. With less than 220 px above the keyboard the bars at the top of the panes go, while
"Pause all" and the Settings button stay at the foot of the sessions. Moving the focus into or out
of the Control view while the keyboard stays open also changes the terminal's rows, because the key
row shows only while the focus is there.

Sizes go by the input alone. With a finger (a coarse pointer), at any window width, rows, buttons and
the choices in the settings are larger: a row is at least 60 px high against 50, a button 44 against 34.
With a mouse or trackpad they stay small, also in a narrow window. Only the terminal's smaller text
goes by the window, one of 700 px or less in width or 480 px or less in height.

#### The sessions list

The first row is "Deploys", which opens [the place Deploys](#deploys), once there is a queue or an
offer. The sessions' rows lie in four groups, each headed by its name and number. A group with no
session is left out.

| Group           | Which sessions                                                                                                                                                                   | Mark                                                                                              |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Waiting for you | With an open decision, action or question, blocked in the terminal, stopped on an error, waiting, or with a board not readable. Reports to read alone do not put a session here. | Amber square. Beside a count of more than reports: the state's mark, a grey ring for a wait.      |
| Running         | Every other session that has not ended, starting ones among them.                                                                                                                | Green check mark when finished, grey ring in "Your turn" and without a state, else an accent dot. |
| Paused          | With a [pause](#pausing-and-silencing-a-session), from the press on, unless it waits for you. One that does not run any more is here also when it would wait.                    | Grey pause bars                                                                                   |
| Ended           | The session has ended and has no pause.                                                                                                                                          | Faint ring                                                                                        |

A paused session that waits for you stays in "Waiting for you", with small grey pause bars after its
title. A silenced session keeps its group, with a crossed-out bell after its title; its title is not
bold, nothing of its mark is amber, and the group's number leaves it out and says "· 1 silenced"
beside it.

A row has its mark, the title in at most two lines, a second line that takes the lines it needs and,
when there is any, the [count](#the-count-of-a-session). The second line says the trouble if there is one,
and nothing else. Otherwise it says, in this order:

- **What waits,** what the count holds, such as "2 need you, 1 to read".
- **The state** with [its time](#the-states), such as "Your turn for 5 min". A row says "Working",
  "No word" and "waiting" for "Claude is working", "Working, no word" and "Waiting for you". Beside an
  initiative, "Working" has no time. After a count the state is said only where the session is
  waiting, blocked, stopped on an error, working, quiet, starting, ending or finished, and with only
  reports to read also in "Your turn" and "Idle". The words of a pause or a resumed start, such as
  "Paused" or "Resuming…", stand in the state's place; where the session waits for you by its state
  alone, the state is said before them. A stop on an error is said before them whatever else waits.
- **How far its initiative is,** such as "3 of 8 phases · 2 in work", with "1 waits for you" where the
  session has no count. It is left out while the files have a problem.

Nothing of the line is left out: a part that does not fit goes whole to the next line. The row's
tooltip has the title and the second line whole.

"Ended" is folded until you press its label; an ended session on screen keeps its row. The keys for
the previous and the next session follow the order of the list.

The back arrow of a phone's session bar counts the other sessions of the group "Waiting for you" that
are not silenced.

#### Usage and this PC

From 900 px a strip across the top of the page shows the
[usage of your subscriptions](#usage-of-claude-subscriptions), two accounts and "+N" for the others
and three from 1300 px, each with its 5-hour and weekly limit, and then the
[CPU and memory of this PC](#cpu-and-memory-of-this-pc) with lines of the last 5 minutes. From
1400 px it also names the two sessions that use most CPU. Below 900 px a line above the list of
sessions and its row "Deploys" stands in the strip's place, with the first account and this PC. The
accounts with a current reading come first. Among them an active account comes before the others, of
several the one whose use rose last; with none active the one last seen in use does; the rest follow
by the highest share of a limit. So the line shows the account in use. An old reading says its age. A
dot marks an **active** account, one whose use [rose lately](#what-the-board-tells), which need not
be the account that takes the next request. A running session's row ends with what the session uses,
CPU alone from 900 px and CPU and memory below it, and the head of the session on screen says both
where it has room for them. A press on the strip or the line opens "Usage and this PC": every
account, the graphs of the PC, the sessions by use and when the usage was read. With usage off only
this PC is shown, and the strip is away while an on-screen keyboard is open.

#### The session tag

You can give a session one of five tags, Sky, Teal, Lime, Pink or Purple, to tell it from the others
by its colour. A tag says nothing about the state of the session. Only you set it, in the session's
menu under "Tag", where "None" takes it away. A live and an ended session can be tagged; a starting
session and a session whose board cannot be read cannot. A session keeps its tag when it goes on
under a new id, unless the new one already has a tag of its own.

A tagged session shows:

- a bar in the tag's colour along the left edge of its row in the sessions list, and of its button in
  the rail of the closed list;
- in its header, a square in the colour and the tag's name after the title and labels, and in a
  phone's session bar the square alone beside the title;
- in the desktop terminals that show it, the [tag edge](#the-tag-edge-in-a-terminal).

The page shows a choice at once. When it cannot be saved, the menu says "Could not set the tag. Try
again."

#### The settings

- **Appearance on this device:** "Theme" is System, Dark or Light, and "Corners" is Soft or Square.
  A choice applies at once. This browser keeps them under `agent-board.theme` and
  `agent-board.corners`, and stores nothing for System and Soft. An earlier version of the page
  ignores both.
- **Notifications on this device:** the [three switches](#push-notifications).
- **This board:** a row for each of the board's other addresses, with "Open on phone" at the end of
  the label when there is a phone link, and "Keyboard shortcuts", which opens the list of shortcuts
  in place of the settings (not on a touch screen).

With a fine pointer the Control view is also:

- **The message box** is one line, and grows while it has the focus or holds text. There is no key
  row.
- **The terminal** ends at the bottom of the window. In a window narrower than 900 px the Control
  view has no header.

Without a fine pointer, in a window narrower than 900 px, the Control view of a live session fills
the visible viewport, the part of the window the on-screen keyboard does not cover:

- **The terminal** takes the height between the bar at the top and the bar of the places. Just above
  the bar of the places sit the message box (one line, growing while it has the focus), with the "Add images" button at its left and "Send" at its
  right, and the key row under it. On a screen at most 480 px high and at least 600 px wide, such as a
  phone on its side, the keys stand in the same row as the message box.
- **While the on-screen keyboard is open** the message box and the key row stay above the keyboard,
  the bar stays at the top and the bar of the places goes. With less than 220 px above the keyboard, such as a phone on its side,
  the bar goes, and so does the key row while the message box has the focus. Once the room has
  settled, the session gets the rows that fit above the message box; when the keyboard closes, it gets
  the larger size the same way. Each is a size change that the program redraws for.
- **With little room**, such as a phone on its side with the keyboard open, the terminal gives
  way and the message box stays in sight. The session keeps its 5 rows, and the terminal shows the
  part with the cursor's row. The focused message box grows, up to six lines, only
  as far as 5 rows of the terminal still fit; where they do not, it is one line and scrolls inside.
- **With less than 120 px above the keyboard**, such as a small phone on its side (an iPhone SE
  leaves 37 px in Safari), only the part you type in shows: the message box with its buttons, or the
  terminal. The rest is back when the keyboard closes.
- **A keyboard you close while turning the phone**, to an orientation the page has not been in
  before and with the field keeping the focus, still counts as open until the focus
  leaves the field or you have opened and closed the keyboard again.

A session that has ended, or cannot be reached yet, has no Control place: the page shows its Inbox.

#### Not tried on a device

Nothing below was tried on a phone or tablet, and neither were [the controls of pausing, resuming and
silencing](#pausing-resuming-and-silencing-on-the-page). What you might see:

- A swipe from the edge may do nothing. Use the back arrow.
- The system's back may skip a level or leave the app. The back arrow still works.
- On a session you opened from a notification or an address, the system's back may leave the app
  instead of showing the list. The back arrow still works.
- A sheet may stay open after you go back. A press closes it.
- The keys and the message box over an open keyboard may not match your keyboard's colours.
- The bar at the bottom may come back a moment late after the keyboard closes, or show above the
  keyboard for a moment.
- It may sit close to the line that the phone draws for going home.
- Its blur may look different in Safari, or make scrolling under it less smooth.
- An iPhone may give no tick when you press a switch. The switch works either way.
- In the board opened from the Home Screen, iOS may not draw its own switch as Safari does. You then
  see the browser's drawing or the page's own, and the switch works.
- Side by side on a tablet, an iPad's floating and split keyboards, the bar that a hardware keyboard
  brings and what Safari does when the tablet is turned may leave the panes higher or lower than the
  part of the window you see.

Of the app that opens from the device, these were not tried either:

| Not tried                               | What is not known                                                 |
| --------------------------------------- | ----------------------------------------------------------------- |
| iOS starting the app from the kept page | whether it opens without the PC each time, also after long disuse |
| The number on the icon                  | whether it shows, and clears when nothing waits                   |
| A tap on a notification                 | which way it reaches the page, and whether a second window opens  |
| The icon and the launch                 | how the icon is cut, and what shows before the page is drawn      |

### Both views side by side

In a window 900 px wide or more, by touch as with a mouse or trackpad, the page stands in three
panes: the sessions list, the reading view and the Control view, each scrolling by itself. This is
the side-by-side layout. The session's header is in the reading view, and there is no Control tab: a
session with an initiative has the tabs Inbox and Initiative under its header. A session without a
terminal to reach (not reported yet, ended or with a board not readable) has no Control pane, and a
starting session has its header with the `⋯` menu in the reading view, over "This session is starting.
What it reports will appear here.", beside its terminal.

- **The sessions** are 236 px wide, 264 px in a window of 1300 px or more, or what you give them
  with their handle, from 184 to 360 px.
- **The reading view** is at least 380 px wide, and as wide as you make it with the divider below
  while the Control view keeps its least. Its content is at most 680 px wide and stands in the middle
  of a wider reading view.
- **The Control view** takes the rest, and at least 375 px (less where 80 columns of the terminal
  take less). Its terminal has the columns that fit the pane at its own text size, at least 40; a
  pane too narrow for 40, as with a larger text, shows them scaled down.

The sessions and the Control view each close to a rail 48 px wide, which has no handle beside it:

- **The sessions** close with the button at their head or with `[`. Their rail has the button that
  opens them, with the number of sessions that wait for you, a mark for each session that has not
  ended, "New session" and Settings. The warnings are then one line at the head of the reading view,
  which unfolds when pressed.
- **The Control view** closes with "Close the terminal", the last control of its bar, or with `]`.
  Its rail has the button that opens it and the mark "Not connected"; `3`, `i` and the control of a
  mirrored item open it too, and so does a session started from the page. Closed, it has no message
  box, and the reading view stands in the middle of the room, its content at most 760 px wide. The
  session keeps its size when you close it, on a tablet too.

Where the window has no room for all three panes (below about 1009 px with the usual font) the
sessions and the Control view are not both open: the sessions show as their rail, and opening them
there closes the Control view to its rail. What you close or open is kept in the browser, for every
session, under `agent-board.sessions-pane` and `agent-board.terminal`, and other open tabs follow.
A rail shown only for lack of room is not kept. In a narrower window than 900 px nothing closes, and
what is kept has no effect.

A divider stands between the reading view and the Control view while both are panes, and dragging it
changes the width of both together. By touch the area that takes hold of a handle is below the bars
of the panes and reaches 12 px into the pane at its left and 23 px into the one at its right.

- **Limits:** those of the reading view and the Control view above.
- **With the keyboard:** the divider is a stop of the Tab key. While it has the focus, the left and
  right arrows move it by 16 px, with Shift by 80 px, Home and End take it to the two limits, and
  Enter resets it. A double click resets it too.
- **The session** is not resized while you move the divider: the terminal is only scaled. Moving or
  resetting the divider counts as using the page, a click alone does not, and the session takes the
  size at most once, when you let the divider go (with the keys, a quarter of a second after you
  release the last one). It then has the columns that fit the pane.
- **The split,** the reading view's share of the width of those two panes, is one for every session.
  A window of another width keeps the proportion, within the limits, and a limit does not change what
  is kept. So a much wider window, or a closed sessions list, can give a wider reading view than the
  one you set. Until you first move the divider, and after a reset, the reading view is as wide as it
  gets while the terminal keeps 80 columns at its own text size, from 380 px to 500 px, or to 560 px
  in a window of 1300 px or more.
- **Where it is kept:** in the browser, for the address the page was opened at. `localhost`, the
  `.local` name, a LAN address and a Tailscale name each have their own, and a split set at one is not
  known at another or in another browser. Other open tabs at the same address follow. A browser that
  refuses storage keeps the split until the page is closed.

- **The address:** `#<sid>` and `#<sid>/control` both show the reading view and the Control view
  unless it is closed, and `#<sid>/initiative` has Initiative in the reading view. Closing or opening a pane
  adds nothing to the browser's history, and moving the focus into the terminal does not change the
  address. When the window becomes narrower than 900 px, the page goes on at the view that has the
  focus (the reading view where the Control view is closed), else at the place that the address names.
- **Keys:** the page's shortcuts work while the focus is outside the Control view, and what you type
  reaches the session only while the terminal has the focus. In this layout `i` moves the focus into
  the terminal (a click does too) and opens a closed one, and Alt+` moves it back to the
  reading view; the program does not receive Alt+` there. The terminal is not a stop of the Tab key. The
  pane that has the focus is marked: an accent frame around the terminal, and a hint line in the
  control bar. The page opens with the focus outside the terminal. When it follows a session to a
  new `sid`, the focus stays in the terminal only if it was there. `[` and `]` close and open the
  sessions and the Control view, also while the focus is in the Control view, but not in a field or
  in the terminal, nor while a sheet or the session menu is open.
- **Archive session** and **End session** are in the session's menu, the `⋯` button of its header.
  "Archive session" is there for an ended session too, and asks before it does anything.
- **Copy session ID** in the same menu copies the session's whole id, the one `claude --resume`
  takes. The id stands under the entry, where it can also be selected. A starting session has none.
- **The header** stays full in the reading view: the title, whole, the state with its time and, under
  "Result", [the closing note](#the-closing-note). Its menu does not repeat the title.

### Images

A controllable session can be given images, such as screenshots and photos. Claude Code attaches an
image when the path of an image file is pasted into its prompt, and shows a label such as `[Image #1]`
there. So the page hands the image to the board server, which stores it and answers its path, and then
pastes that path into the session. A session that can take images has an "Add images" button. One that
cannot (a cage that cannot read the images, see below) has none, and pastes, drops and Ctrl+V work
there as before. A session started from the page takes none until it has registered: a paste or a drop
there is answered with "a session that has not registered yet takes no images".

- **At a desk** paste an image, drop image files on the terminal or the message box, or choose them
  with "Add images". **On a phone or tablet** choose them with "Add images". It is the button with a
  picture at the left of the message box.
- **Where an image goes:** pasted or dropped into the terminal, straight into the session's prompt;
  into the message box, it waits there as a pending image. Chosen with the button, it waits at the
  message box when the box has the focus, holds text or already has pending images, and goes straight
  into the prompt otherwise.
- **Pending images** stand in a row above the message box, each a card with a small picture, the
  file's name (whole in its tooltip), its state in words and a `×` to remove it. At most 10
  can wait there. The row takes its height from the terminal; in a phone view too short for that it
  lies over the terminal. The server gets an image only when it is about to be pasted. Pending images
  belong to the session like the text in the message box: they are kept when the page follows the
  session to a new `sid` and when you leave the session's Control view or close it, and dropped with
  the text when you go to another session's Control view or reload the page.
- **The status line** about images stands just above the pending images, or above the message box,
  over the terminal's lower edge; on a small upright screen (under 400 px high and 600 px wide) it
  stands below the terminal instead. It is never higher than what is seen above it: a longer text
  scrolls inside the line.
- **Send** (or Ctrl+Enter) puts the pending images into the prompt one after another, about a second
  apart, then sends the text; with no text it presses Enter. While it runs, the status line says
  "Uploading image 1 of 2…" and then "Waiting for the session…" for each image, "Send", "Add images"
  and the `×` buttons are off and the message box is read-only. "Send" is also off while an image is
  being made ready. Typing in the terminal and the key row are never held back, and with no image
  pending or on its way "Send" works as without images.
- **Types and size:** PNG, JPEG, GIF and WebP up to 5 MiB go as they are. A larger one, or another
  type the browser can read, is made smaller by the page (longest edge at most 2000 pixels) and
  becomes a JPEG, so an animated GIF loses its animation. What the browser cannot read, such as an
  SVG, is refused.

**The page looks for the prompt first.** Before each image it looks for the session's prompt on its
own terminal's screen, once before it hands the image to the board and once before it pastes the path.
Each look lasts up to 10 seconds and goes on as soon as the prompt shows, for example after you close
a menu. A lost connection, a resize or a screen sent anew only makes the page read on, within the same
10 seconds; once an image is in the prompt, the page also writes nothing more unless the prompt still
holds what it held ("The image's label showed, then the prompt changed."). When all images of a
"Send" are in the prompt and a question out of view or a low terminal stops its message, the line says
so and, with no text, to press Enter in the terminal. A look that stops otherwise says one of these,
or, when only some images of a "Send" are in the prompt, "The message was not sent." with how many
are:

- "Looking for the session's prompt…": a look has taken more than a second. Wait, or close what is
  open in the terminal.
- "The board found no prompt at the terminal's cursor that can take an image. Close what is open
  there, or type something if the prompt's last line is empty, then send again. Nothing was sent; your
  message and images are kept." The screen held still and showed no usable prompt.
- "The session's screen kept changing for 10 seconds, so the board could not find its prompt. Send
  again when it is calm. Nothing was sent; your message and images are kept." The screen never held
  still, or the terminal was still drawing or settling its size.
- "The terminal is not connected to the session. Send again when it shows the session. Nothing was
  sent; your message and images are kept."
- "The session is waiting for your answer, out of view. Scroll down in the terminal and answer it,
  then send again. Nothing was sent; your message and images are kept." The session's view is scrolled
  up and a question is open below it.
- "The terminal is too low to show the session's prompt. Close the keyboard or make the terminal
  taller, then send again. Nothing was sent; your message and images are kept." Claude Code shows no
  prompt in a terminal of five rows, which is all a small phone may have left with its keyboard open
  and an image waiting. On a touch screen a "Send" with images therefore closes the keyboard by
  itself and goes on when the prompt shows; you see this line only if the terminal stays too low. A
  touch device whose main pointer is a mouse or trackpad does not count as a touch screen here: the
  keyboard stays open and this line can show. Close the keyboard or make the terminal taller, then
  press "Send" again; your text and images are kept.
- "the session's program takes no paste at the moment": the program has bracketed paste off. The page
  says so at once; send again when the session is back at its prompt.

"Send" after such a stop looks again from the start.

**The page waits for the label.** It pastes the path and waits for Claude Code to show `[Image #N]`.
The page reads only the prompt at the terminal's cursor, so where the label does not show there, the
board cannot confirm an image. A view that is scrolled up does not hide the prompt. Of a draft too
tall for the prompt box, Claude Code shows only the last rows. The page then compares the rows that
show both before and after the paste; if there are none, the image is not confirmed. The next image,
or the message, follows half a second after the label. An image leaves the message box once its
label has shown. The status line says "Uploading image 1 of 2…" while the page uploads an image of a
"Send" ("Uploading image…" for one that goes straight into the prompt), and "Waiting for the
session…" after that, until the label shows.

A resize (the keyboard of a phone or tablet is one), a screen sent anew or a lost connection does not
end a "Send". The page reads on when the screen is steady again, and writes only if the prompt still
holds what it held. It allows:

- 10 seconds in which the screen can be read, for the label;
- 60 seconds for the whole wait from the paste, whether the screen can be read or not;
- 90 seconds for the upload of one image, after which the upload is cancelled ("The image could not be
  uploaded within 90 seconds.").

If the page stops, nothing more is sent, the message stays in the box, the images not taken stay as
pending images, and a line over the terminal's lower edge says why. A refusal by the board stops it
the same way, with the board's reason. If the prompt changes within the half second after a label,
nothing more is sent either ("The image's label showed, then the prompt changed."). The line about a
stop stays until you close it, or until your next paste, drop, choice of files or "Send".

**An image that is not confirmed.** The session may have it all the same. The status line says "Image
not confirmed: look for [Image #N] in the terminal.", or, when some images of a "Send" were taken
already, "The message was not sent." and that the next one is not confirmed. Then it says which of
these happened:

- "The board did not see it within 10 seconds", when the screen showed no label in that time;
- "The session is waiting for your answer, out of view", when at the end of the wait a question is open
  below a view that is scrolled up: scroll down in the terminal to answer it;
- "The terminal is too low to show the session's prompt", when it is so at the end of the wait;
- "The board could not check whether the session took it", when something was typed into the
  terminal during the wait and no label showed, when the screen could not be read long enough within
  the 60 seconds, or when you leave or close the Control view while a label is awaited.

The text and the images are kept, the awaited image with "not confirmed" on its card and the ones
behind it as waiting. Look at the terminal: if `[Image #N]` is there, the image is in the prompt. The
next "Send" sends nothing and warns that the image may already be there. "Send" once more attaches the
image again; "Send the text alone", offered when the box holds text, sends just the text and keeps the
images pending. If the image's path shows in the prompt as text, delete it there.

**For one minute after such a stop, a message may still go out by itself.** A label that shows within
that minute still counts. It finishes the "Send", with its other images and its message, if the box
holds the same text, the same images are pending and nothing was typed into the terminal since;
otherwise the page only says "The session took the image after all. It is in the prompt." When the
minute is over, the page no longer looks, and the status line, if it still says what it said at the
stop of a "Send", says "Image still not confirmed: look for [Image #N] in the terminal. The board
stopped watching for it, so nothing goes out by itself any more. Your message was not sent; it and
your images are kept." (or the same of the next image, after "The message was not sent."). The page
also stops looking when it next writes into the prompt.

**The board types into whichever view is open.** The board types messages, answers and images into
whichever view is open in the session's terminal, and a subagent receives a pasted image as a file
path that it must read itself.

**The list of agents.** An image is also taken while the cursor is in the list of agents below the
prompt. An image sent without text is then put into the prompt but not sent, because Enter would act
on the list: "The images are in the prompt, but the cursor is in the list of agents below it, where
Enter would not send them. Press Escape in the terminal, then Enter."

**A message without an image is sent without a look,** into whatever the terminal shows.

**Ctrl+V** in the terminal of a session that takes images is now the browser's paste. A clipboard with
text pastes its text; one with an image and no text pastes the image. With a clipboard that gives the
browser neither, the key goes to the session as before (at most a quarter of a second later), where
Claude Code reads the clipboard of the session's own machine.

Known limits:

- With a permission question open, Claude Code shows the label where the page does not see it, so the
  page sends nothing on, although the image is in the prompt.
- During the wait, an image attached by another viewer, `[Image #N]` typed, or an earlier prompt
  called back with Up is taken as the page's own.
- Typing in the terminal between the paste and its label can hide the label from the page, which then
  cannot tell whether the image was taken.
- Enter in the terminal sends what is in the prompt, a picture included. Before the label shows,
  the picture may be lost.
- A prompt whose last line is empty takes no image.
- Other colour themes have not been measured. While the list of agents has the focus, a prompt whose
  upper line has scrolled off the screen takes no image.
- While the list of agents has the focus, only the `Message @<name>…` hint counts as an empty prompt;
  with another hint in the prompt, the page may not see the label.
- While the list of agents has the focus, an image is refused if the list holds more than one
  subagent or is cut short.
- The fullscreen renderer was measured on Claude Code 2.1.358 only (columns x rows). At 45x18, 45x30
  and 36x14: an image pasted while Claude was idle, or with the view scrolled up while it ran a
  command, and a question out of view. With the view at the bottom while a command ran: only at 45x18.
  A cut-off draft: at 45x18 and 36x14. While an answer was printed, by a stand-in for the model: at
  several sizes from 36x14 to 60x18, and in low terminals, where the prompt showed from six rows and
  not at five. At other sizes or in another version the page may not know a cut-off draft, a question
  out of view or a terminal that is too low.
- The check reads the terminal's screen and gets no word from the session. When the screen could not
  be read long enough, or something was typed meanwhile, it cannot tell whether the image was taken,
  and sending it again can attach it twice.
- A label that shows very late still finishes a "Send" whose text stands unchanged in the box.
- A page's request that is already on its way can take the size back from a terminal window on the PC
  that has just taken it. A key press in that window takes it again.
- A page's request that had no final answer when the board's connection to its session was replaced
  is asked again, and may win over a viewer used in between.
- With a session started long ago, the board's answer can take up to 3 seconds. Such a session may
  never confirm anything; a page can then stay at "not known yet" although the owner and the size
  are right.
- When a session's host process hangs, size changes from a page wait until the process goes on, or
  until the session or the page connects again.
- The resize case is held by changing the window's size in a test browser. It was not tried with a real
  tablet's keyboard, a real photo from a tablet, or a large photo in a busy session. Closing the
  keyboard on a "Send" was tried with an imitated keyboard only.
- A path that arrives as plain text is not attached. The model may then read the file without asking
  (auto mode), ask first (manual mode) or be refused (a cage in dont-ask mode).
- Files dropped anywhere but on the terminal or the message box are the browser's, which may open the
  file in place of the board.
- In a phone view only 170 px high with the keyboard closed, the row of pending images also covers the
  bar with the `⋯` menu button. At 120 px or less with the keyboard open, an image cannot be removed
  until the keyboard closes.
- When the page follows the session to a new `sid` in the middle of a Send, its images stay pending,
  although the first may already be in the prompt.

**Where the images are.** The images directory is `images/` in the state directory, with one directory
for each session host. A file is named by the time it was taken (UTC) and a random number, and only
your user can read it. A session host keeps at most 20 images and the whole directory at most 200 MiB,
the oldest going first. An image also goes once it is 24 hours old, or when its session host is gone.
The server applies this with every image it takes, when it starts and once an hour, and removes only
files it named itself; [`cleanup`](#cleaning-up) removes the whole directory of a session host that is
gone. Claude Code keeps copies of its own of the images it attaches, which the board does not remove.

A cage can read the images only when the state directory is under `~/.claude`, as by default, or under
a cage work root; otherwise a cage session takes no images. No session takes one when the path of the
state directory holds a quote, a backslash or a control character: the board refuses it and says so.
`GET /api/board` names what the board takes in a top-level `images` (`maxBytes` and `types`), and has
`"images": true` on each session that can take an image now.

### Ending a session from the page

"End session" is in the session's menu, the `⋯` button of the session's header (in a window narrower
than 900 px, of the bar at the top), in every place and at every window size. It is offered for a live controllable
session and for a starting session (see [When the session asks something
first](#when-the-session-asks-something-first)); for any other the menu has none. The session list,
the places and the Control view have no such control of their own. It
does exactly what `agent-board kill` does (see [Ending a session](#ending-a-session)): the
polite stage, a grace period of 10 seconds, then the forced stage. For a cage session the container
is removed, which needs `podman` on the `PATH` of the board service; the service has the user
manager's `PATH`.

- Open the menu and tap "End session". It turns into "End <title>?", with the session's title as the header shows it
  (or "Untitled session"), and "Cancel". Nothing is ended yet, and no browser dialog is shown. Tap
  "End <title>?" to end the session. If you do nothing for 5 seconds, or choose "Cancel", another
  session or another place, it turns back into "End session".
- The control then shows "Ending…" until the session is gone, and the message box and the key row
  are off meanwhile. The terminal stays visible and live. Every page showing the session shows the
  same, because the board server holds the ending, not the page that asked. The session's tab and
  header say "Ending" meanwhile.
- When the session has ended, it has no Control place any more: a page that shows its terminal goes
  to the Inbox. Side by side the Control view goes and the reading view shows "This session has ended."
  under the session's header.
- When it could not be ended, the page says "Could not end this session:" with the reason, in the
  menu and above the lists (by touch in a window narrower than 900 px, over the terminal), the
  "End session" button comes back, and the message box and the key row work again. Using the control again clears the reason. A page that cannot reach the board says so, and the control comes back.
  A failure that the board reports is also marked on the session's tab (see [The
  states](#the-states)).

A window the board opened for the session closes because its launcher exits. A session that is not
linked to a tab cannot be ended from the page, unless it is a starting session; end it with
`agent-board kill`. If the board service restarts while a session is being ended, the board server's part of it
is dropped, and a polite stage already sent still takes effect; `agent-board kill` remains
available.

Ending a session this way also ends its [pause](#pausing-and-silencing-a-session), which
`agent-board kill` leaves. For a session that has a pause and does not run any more, `POST
/api/sessions/<sid>/ending` ends the pause only and answers 200 `{"pauseEnded": true}`; the page's
menu has "Give up the pause" for it, which asks "Give up the pause of <title>?" first. The menu of a
live paused session says "Ends the pause too" under "End session". The same request forgets a failed
[resumed start](#starting-an-ended-session-again) of the session, with the same answer. A request that
is refused leaves the pause.

### Pausing and silencing a session

You can pause a session, resume it and silence it, [from the page](#pausing-resuming-and-silencing-on-the-page)
or with [the requests](#the-requests) below. You see the typed messages in the terminal.

A pause asks the agent to stop, by a fixed message that the board types into the session. It has two
strengths:

- **Pause**, the gentle one, tells the agent to start nothing new, to let its agents stop at their
  next safe point, to tell you where each piece of work stands, and to wait.
- **Force pause** is a message too, and presses no key. It tells the agent not to let the work in
  hand run to its end, to have its agents wrap up now, and to leave long background commands running.

A session is paused once it has the message and its turn has ended. A gentle pause also waits until
no background task runs. A forced pause does not, and says how many still run. A session with a
dialog open in the terminal is not paused yet.

| The board says                                     | When                                                                      |
| -------------------------------------------------- | ------------------------------------------------------------------------- |
| "Pausing…"                                         | From the press until the session is paused.                               |
| "Pausing… waits for the question in the terminal"  | A question is open there.                                                 |
| "Pausing… the message was not seen to arrive"      | It could not be typed, or was typed 30 seconds ago and has not been seen. |
| "Paused"                                           | The session is paused.                                                    |
| "Paused, working again"                            | A turn runs in a paused session.                                          |
| "Paused, its Claude Code is not running"           | A session with a pause, whatever its stage, does not run.                 |
| "Resuming…"                                        | From the press of Resume until the session has the resume message.        |
| "Resuming… waits for the question in the terminal" | A question is open there.                                                 |
| "Resuming… waits for the dialog in the terminal"   | Another dialog is open there, or was and is not proven over.              |

- **A question holds the message.** Text typed while a question is open in the terminal would answer
  it, so a pause or resume message is typed once the question is closed.
- **Any dialog holds the resume message.** It waits for a question, a plan and a permission the board
  knows of, until the dialog is proven over, also when the board no longer shows it. A restart of the
  board server does not forget them.
- **What the board cannot see.** A dialog that no event of Claude Code reports can receive a typed
  message; the one that `/exit` opens while work runs in the background is an example. A dialog that
  ended while the server was down can hold the resume message until the session does something again;
  you end that wait by typing in the terminal. And the board does not see the moment a permission is
  given, so the resume message waits until the batch or the turn of that permission ends, also after
  you allowed it, and also when the board no longer shows the session as blocked. Calls run side by
  side, and an event of a second call proves nothing about the permission of the first; the state the
  board shows goes by the looser rule. A subagent that vanishes without its end, beside a background
  task that never ends, holds the message until an interrupt or a new start.
- **Pressing again.** Where the message was not seen to arrive, the same press types it again. Force
  pause turns a gentle pause that is still "Pausing…" into a forced one. Pause on a paused session
  changes nothing, and Pause while it is "Resuming…" begins a new pause.
- **What ends a pause:** the resume message, once the session has it; a prompt of your own, typed in
  the terminal or sent from the page; a [message from the reading view](#a-message-from-the-reading-view),
  from the moment the board accepts it; "End session"; and Resume where no pause message was ever
  typed and no resume message is on its way. A pause pressed after the board accepted a message
  stays, and its pause message is typed first.
- **A pause whose Claude Code is gone** is resumed by [starting the session
  again](#starting-an-ended-session-again), which makes the resume message due.
- **What leaves it:** the end of the program, a restart of the board server, an answer from the board
  and `/clear`. At the end of the program and at `/clear`, a session that was "Pausing…" or
  "Resuming…" is paused from then on, and a message it was not seen to have is dropped. A session
  that goes on under a new id keeps its pause and its silence.
- **Pause all** pauses every live session that works or is blocked. Idle sessions are left alone,
  with nothing typed or recorded, and so are those that have a pause already, those that cannot be
  paused and those that are still starting. Sessions that do not run are not counted.
- **The pause target** is what the button pauses: all sessions, or only those with one [session
  tag](#the-session-tag). A pause of one session tag covers the sessions that carry it when the press
  is handled, and counts no others; a starting session has no session tag. It is one press and no
  standing state: a session that gets the session tag or starts working afterwards is not paused, and
  changing or removing a session tag ends no pause. A session that has a pause is left alone,
  whatever the pause target of the next press. Resuming stays per session.
- **Which sessions** can be paused: a live one that was launched with the launcher, takes typed
  messages and is not being ended.

A silenced session raises no notification, neither a push one nor one of an open board page, until
you end the silence. A silence does not touch a pause, and any session with a board can be silenced,
whether it runs or not.

#### Pausing, resuming and silencing on the page

The controls are in the session's menu, the `⋯` button, between "Tag" and "Archive". A starting
session and a session whose board cannot be read have none. Paused sessions are in the group
"Paused" of [the sessions list](#the-sessions-list), and a paused session's header says since when.

- **"Pause" and "Force pause"** type the two messages above. Neither interrupts anything or kills
  anything: the agent reads the message when its running step ends. "Force pause" says so under it,
  and is also offered while a gentle pause is still "Pausing…".
- **"Resume"** is in the menu and, beside the state, in the header. On a live session that is pausing
  or paused it types the resume message. On a session that does not run it makes a [resumed
  start](#starting-an-ended-session-again) where the session ran, in its directory, paused or not.
- **"Resume in…"**, for a session that does not run, opens a sheet with the directory, the session
  location and, for a cage, the cage mode. It is offered where there is more than one location, or
  the one there is is a cage.
- **"Silence"** takes the session out of what calls for you until you choose "Unsilence": no
  notification, and it is left out of the numbers of the list's groups, of the back arrow and of the
  browser tab's title. Its row stays where it is, and its items and reports are listed as before,
  with their number in grey.
- **"Pause all (n)"**, at the foot of the sessions list (without its words in a narrow list, an icon
  on the closed list), asks only the sessions that work or are blocked. It asks first, "Pause 3
  working sessions?", with "Pause", "Force pause" and "Cancel", and afterwards reports how many were
  asked, which wait for a question, which did not answer, could not be saved or could not be
  reached, and how many cannot be paused or were idle and left alone. With no session to ask it is
  off, and its tooltip says "No session is working".
- **The arrow beside "Pause all"** chooses the pause target: all sessions or one session tag.
  Choosing pauses nothing, and the browser remembers the choice. With a session tag chosen, the
  button, its question and its report are about the sessions with that session tag alone. With none
  of them at work the button is off; the arrow stays usable, and the pause target does not go back to
  all sessions by itself.

Where a control cannot be used, the page says why:

| The page says                                                                                                          | What it means                                           |
| ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| "Cannot be paused from the board: not started with the launcher"                                                       | Only a session started with the launcher can be paused. |
| "Cannot be paused from the board: its terminal takes no messages"                                                      | The board cannot type into it.                          |
| "The board has no record of where this session ran. In its directory, run Claude Code with --resume and the id below." | Start it by hand; the header shows the id with "Copy".  |
| "Its directory is gone: <directory>"                                                                                   | There is nowhere to start it.                           |
| "Its conversation is no longer on this PC."                                                                            | There is nothing to go on with.                         |
| "Its Claude Code still runs, but the board has lost touch with it. End it in its terminal, then resume it here."       | The program runs, so the board starts no second one.    |
| "Its conversation can be opened only where it ran."                                                                    | The chosen session location was refused.                |

Right after the board server has started, an ended session, a paused one that does not run among
them, can say for a moment "Its conversation is no longer on this PC." and offer no "Resume", also
when the conversation is there. The server has not read the conversations yet; the page asks again
every 10 seconds and then shows what is so.

What was not tried with a real session is listed under [session locations](#session-locations), and
none of these controls was tried on a phone or tablet (see [Not tried on a
device](#not-tried-on-a-device)).

#### The requests

For whoever builds on them. A session in the board's answers has these two members, each only where
there is one:

```json
"pause": {"state": "pausing", "forced": false, "words": "Pausing…", "askedAt": "2026-12-29T10:00:00.000Z"},
"silenced": {"since": "2026-12-29T10:00:00.000Z"}
```

| Member of `pause`   | What it holds                                                                                                        |
| ------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `state`             | `pausing`, `paused` or `resuming`.                                                                                   |
| `forced`            | Whether the latest press that changed the pause message was Force pause.                                             |
| `words`             | The words of the table above.                                                                                        |
| `askedAt`           | The first press of this pause.                                                                                       |
| `pausedAt`          | Once it was paused; written once.                                                                                    |
| `resumeAskedAt`     | While resuming.                                                                                                      |
| `held`              | Only `true`: the message waits for a question or another dialog in the terminal.                                     |
| `heldBy`            | Only `dialog`, beside `held`: the message waits for a dialog other than a question.                                  |
| `unseen`            | Only `true`: the message could not be typed, or was not seen to arrive within 30 seconds.                            |
| `workingAgain`      | While a paused session works: `{"since": "…"}`, with `"noticeDue": true` from two unbroken minutes, once in a pause. |
| `notRunning`        | Only `true`.                                                                                                         |
| `backgroundRunning` | The number of background tasks, commands and agents alike, that still run in a force-paused session at rest.         |

`backgroundRunning` is left out when it is 0 or not known (a session whose hooks are older than this
count), and `words` stays `Paused`; the reader adds the number.

| Request                                                              | Answer                                                                                              |
| -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `POST /api/sessions/<sid>/pause` with `{"force": true\|false}`       | `{"pause": {…}}`, with `held` where the message waits.                                              |
| `POST /api/sessions/<sid>/resume` with no body                       | `{"pause": {"state": "resuming", …}}`, or `{"pause": null}` where no pause message was ever typed.  |
| `POST /api/pauses` with `{"force": true\|false}`, optionally `"tag"` | Pause all, as below; with `"tag": "<word>"`, only the sessions with that session tag.               |
| `POST /api/sessions/<sid>/silenced` with `{"silenced": true\|false}` | The session, as the request that archives it answers it.                                            |
| `POST /api/sessions/<sid>/tag` with `{"tag": "<word>"\|null}`        | The session, as the request that archives it answers it.                                            |
| `GET /api/session-controls`                                          | `{"sessions": {"<sid>": {"pausable": true}, "<sid2>": {"pausable": false, "why": "not_launched"}}}` |

A session with a [session tag](#the-session-tag) also has the member `tag`: `sky`, `teal`, `lime`,
`pink` or `purple`. The request that sets it takes one of these words, or `null` to take the tag
away, and nothing else in the body; anything else is refused with 400, and a session that is not
known with 404. A session key is refused (see [Security](#security)).

`why` is `not_live`, `not_launched` or `takes_no_messages`. A session that is being ended still says
`"pausable": true`, though a press on it is refused.

For a session that is not live, the session controls also say whether a [resumed
start](#starting-an-ended-session-again) can be made of it:

| Member            | What it holds                                                                                   |
| ----------------- | ----------------------------------------------------------------------------------------------- |
| `resumable`       | `true` or `false`.                                                                              |
| `whyNotResumable` | Where it is `false`: `resuming`, `running`, `no_record`, `directory_gone` or `no_conversation`. |
| `locations`       | The session locations it can be started in; empty when the board has no record.                 |
| `location`        | Where it ran, `host` or `cage`; only with a record.                                             |
| `directory`       | Its directory; only with a record.                                                              |

`running` means that the session's program still runs although the session is not live. The session
controls answer from what the server keeps: this answer, and whether a directory is there, can be
about 10 seconds old, and right after a start of the server an ended session says `no_conversation`
until the server has read the conversations.

The body of Pause all is `{"force": true|false}`, or `{"force": true|false, "tag": "<word>"}` with
one of the words of a session tag. Anything else, `"tag": null` included, is refused with 400. With
`tag`, a session without that session tag is not asked, written or counted, and `starting` is 0.

The answer to Pause all has each session it was for in one place:

```json
{
  "asked": [{ "sid": "…", "title": "…" }],
  "held": [{ "sid": "…", "title": "…" }],
  "notReached": [
    { "sid": "…", "title": "…", "reason": "the session does not answer", "kind": "not_answering" }
  ],
  "leftAlone": { "idle": 3, "alreadyPaused": 1, "cannotBePaused": 0, "starting": 0 }
}
```

All four members and all four counts are always there, and `title` is `null` for a session without
one. The `kind` of an entry in `notReached` is `not_answering` where the session host was asked and
did not answer, or `not_saved`, with the `reason` "the pause could not be saved", where it answered
but the pause could not be written to the session's board. Nothing is typed into either, and a pause
that could not be saved does not stop those of the other sessions. A session that could first be
paused while the others were being asked is left out of the answer, and is not paused.

A pause or a resume that is refused answers `{"error": "<words>", "kind": "<kind>"}`, without `kind`
for 503:

| Status | `kind`             | `error`                                                       | When                                                                                                |
| ------ | ------------------ | ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| 409    | `cannot_be_paused` | "cannot be paused from the board"                             | No link, a link that takes no messages, a session being ended, or, for Pause, one that is not live. |
| 409    | `not_paused`       | "the session has no pause"                                    | Resume without a pause.                                                                             |
| 409    | `not_running`      | "This session is not running. Press Resume again to start it" | Resume of a session that is not live.                                                               |
| 503    |                    | "the session does not answer"                                 | Its session host does not answer. Nothing is recorded.                                              |

Resume checks `not_paused`, `not_running` and `cannot_be_paused` in this order. A body other than the
one named is answered with 400, a session without a board with 404.

## Starting a session from the page

The "New session" button opens a form that starts a session on the machine the board runs on, in a
window on its desktop or [without a window](#starting-without-a-window). The button heads the sessions list, and stands in its rail while the list is closed; in a
window narrower than 900 px it is at the foot of the list's page. The key `n` opens the form too.

With a terminal on screen the form opens over the page, beside the sessions list or its rail: nothing
moves, the terminal keeps its size, and the session gets no size change from it. In a window narrower
than 900 px it is a page of its own. A form taller than the window scrolls
inside itself, and the wheel over it never scrolls the page behind it. On a phone, choosing a place
or a session, the one on screen included, or opening a session's address, also from a notification,
hides the form and shows what was chosen; "New session" brings it back as it was left. A start that
is under way goes on meanwhile, and if it fails the form comes back with the error. Everywhere else it opens as a part of the page, above the session's
header. Its Close button closes it, and so does Escape while the form is in view and the focus is
outside the Control view (in the terminal, Escape goes to the session); a click beside it does not.
Going back in the browser or with the system's back closes it too.
Closing discards what was typed, as does reloading the page. It asks for:

- **Directory.** Type an absolute path (`~` and `~/...` stand for the home directory), pick one of
  the recent directories (the ten most recent ones a session was started in, kept in
  `recent-directories.json` in the state directory), or browse the directories on the machine. The
  directory must exist.
- **Where it runs.** `cage` (preselected) or `host`.
- **Cage mode**, for a cage only: `auto` (preselected), `default`, `accept-edits`, `plan`,
  `dont-ask` or `bypass`, the names of agent-cage's permission modes.
- **First prompt**, optional. A blank one counts as none, and one that starts with `-` is still a
  prompt, never an option.
- **Open a terminal window**, a switch under "Where it runs". It opens on, or off with
  `AGENT_BOARD_START_WINDOW=0` (see [Settings of starting a session](#settings-of-starting-a-session)).
  Off, the session [starts without a window](#starting-without-a-window).

"Start" runs the checkout's own `agent-board launch` (see [Sessions you can leave and
rejoin](#sessions-you-can-leave-and-rejoin)), with the switch on in a terminal window of its own.
Either way a started session is an ordinary launched session: it has a name, it is listed by `agent-board list`, it links to the
board when it registers, and notifications find it like any other. As soon as the session is up, the
page closes the form and shows its terminal (see [When the session asks something
first](#when-the-session-asks-something-first)), and once the session has registered, its Control
view. That can take a while, because a cage may need tens of seconds to start its agent, and there
is no time limit; if the session ends before it registered, the page says so. When the session's
link names another directory than the one asked for, the page tells where it runs.

While the monitors are powered off and the switch is on, the form shows a note: "the monitors are powered
off, so the session's window will get no workspace of its own; it will appear on the workspace a
monitor shows when the monitors come on" (see [While the monitors are powered
off](#while-the-monitors-are-powered-off)). It is the `startNotice` of the start information the page
asks for when the form opens (`GET /api/start`), and it is `null` otherwise. The start does not rely
on it: it looks at the monitors afresh when Start is pressed, so a note that was shown or missing a
minute earlier does not decide anything.

- **A cage outside the work roots** gets `--mount-cwd`, so the directory is mounted into the cage. A
  directory at or under a work root needs none (see `AGENT_BOARD_CAGE_WORK_ROOTS`). The home
  directory itself is never mounted: agent-cage runs that session in its own scratch directory
  (`~/tmp/cage-home`), and the page says where the session runs.
- **A host session** starts with Claude's default permission prompts: the form has no mode for it.
- **The window and the session survive restarts of the board.** The window is a child of the window
  manager, and the session host is a child of the window, never of the board service. Closing the
  window does not end the session either (see [Leaving and rejoining](#leaving-and-rejoining)).

### Starting without a window

With "Open a terminal window" off, the form says "The session runs without a window. Use it from the
board, or join it later with `agent-board attach`." The board then runs `agent-board launch
--no-terminal` as a unit of the user manager of its own, with `systemd-run --user`, whatever
`AGENT_BOARD_WINDOW_MANAGER` says:

- Nothing opens on the desktop, and no desktop session is needed: the start works where one with a
  window is refused because none is reachable. It needs `systemd-run` on the board server's `PATH`.
- `claude` or `claude-cage` is looked up on the user manager's `PATH`, which may differ from your
  shell's. The board does not check for it before a start.
- The session goes on through a restart of the board, since it is not a child of the board service.

The page says "Starting without a window…" while it starts, and then shows its terminal as for any
start. Until the session has registered, the page also says that `agent-board attach <name>` joins it
from a terminal. Use the session from the board, join it with that command, or open a window for it
from its menu.

The menu of a live controllable session, however it was started, has the line `agent-board attach
<name>` with a "Copy" button, and "Open a window on the desktop". The latter opens a terminal window
that runs `attach`, where a start's window would open; closing it leaves the session running. It
needs what a start with a window needs, and when no window opens the menu says why and the session is
untouched. It works also with `AGENT_BOARD_START_WINDOW=0`.

The menu stays open after the press and says what it did: on which workspace of which output the
window opened, that it waits for the monitors to come on, or that a window the board opened for this
session is still open. In the last case no other window opens. Close that window, or detach in it, to
open a new one.

- Only a window opened from the menu counts. A terminal in which you ran `agent-board attach`
  yourself does not, nor does the window the session was started in.
- A window counts while its `attach` runs, so a press in the moment it closes may still say that it
  is open.
- Two boards that run from one checkout and have sessions of the same name are told apart by the
  directory of their control sockets. Where the process in a window does not show which one it uses,
  they are not.

A press that failed leaves no window behind. A terminal that comes up after the menu said that no
window opened attaches to nothing and closes itself, and the next press opens a window. A terminal
that is set to stay open after its command shows one line, "the board gave up opening this window, so
no session is attached in it", and stays until you close it. If the terminal had already attached
when something else failed, the menu says that a window opened on the desktop, that the board could
not tell where, and why.

What the menu says, that a second press opens no other window, and that a press that failed leaves
none, was tested with a stand-in for the desktop only: not tried in a real window.

The "Resume in…" sheet of an ended session has the same switch. "Resume" follows the setting.

For a script, `POST /api/start` and `POST /api/sessions/<sid>/resumed-start` take an optional boolean
`window`; without it the setting decides. `GET /api/start` has `openWindow`, the setting, and
`withoutWindow` with `available` and `reason` for a start without a window. `POST
/api/sessions/<sid>/window` with `{}` opens the window; a paired device and the owner may ask, a
session never. Its answer has `window`: `outcome` is `opened`, `waiting` (every monitor is powered
off) or `alreadyOpen`, and `says` is the sentence the menu shows. Where they are known it also has
`output`, `workspace` and `newWorkspace`, and `fallback` if the window is not on the session output.

By the manual pages only, not tried: if the launcher prints a line outside the session's own
terminal, the journal keeps it with the command line of a process of that unit, which can hold the
session's name, directory, options, start id and first prompt.

**What was and was not tried.** With a real Claude Code (2.1.358), on the host only and with no
terminal emulator, a start without a window came up and registered, answered its first prompt and a
message typed by the board, was joined later by a page's terminal and by `agent-board attach`, and
held a folder-trust question until it was answered from the page. A stand-in took the place of
`systemd-run`, so a real unit of the user manager was not tried. **No start in a cage was tried**,
and neither was a real browser, a real window or a phone: none of this was tried on a device.

In the tried session Claude Code, which only got an answer about the terminal's device attributes
while nobody was attached, used neither synchronised output nor its extended keyboard protocol, also
after a viewer joined.

### When the session asks something first

Before Claude Code runs any hook it may ask something, such as whether to trust the folder (a cage
session started with `--mount-cwd` in a new folder outside the work roots, for instance), to log in,
or to read a notice. Until that is answered no hook runs, so the session does not register and has
no tab with a board. Until it registers it is a starting session: a session host the board server
started, which still answers under its name as the one that was started, and to which no live
session is linked.

The page shows its terminal at once after Start, under the line "`<name>` has not registered yet; if
it asks something, answer it here", with the key row where the Control view has one (by touch; side
by side only while the focus is in it) and no message box. What the start has to tell about the window is not shown there, but in
the session's Inbox once it has registered (see [Where the window
opens](#where-the-window-opens)). Answer the
question there with the keyboard or the key row; click or tap the terminal first, because the page
does not move the focus into it. The board never answers for you: it sends nothing to a starting
session by itself (no Enter, no message, and no page shortcut is typed into it), it never trusts a
folder, and it does not recognise what is asked. A first prompt from the form goes to the program as
its argument, not through the terminal.

- **The tab.** Every open page shows a row for each starting session in the "Running" group of the
  sessions list, after the sessions there, with the name and "Starting" in its second line. It has no
  count. While it is being ended it says "Ending…" instead, and once its terminal may not be
  connected again, "Idle". Its address is `#starting:<name>`, which survives a reload. In a window
  narrower than 900 px the page of a starting session shows its terminal alone, with no bar of
  places, and the top bar shows a shorter form of the line above the terminal, with the whole
  line in the session menu.
- **Ending it.** "End session", then "End `<name>`?", ends it as `agent-board kill` does. If it is
  still running 20 seconds later, the control says "Could not end this session: it is still
  running".
- **It ends before it registers**, for instance because you answered No to the folder-trust question,
  which makes Claude Code exit: the page says "`<name>` ended before it registered", followed by
  "(exit status N)" when the status is known, and keeps the last screen until you leave the tab.
- **It registers**: the page opens its Control view in the same place. The focus goes into the new
  terminal only if it was in the starting session's terminal.
- **The monitors are powered off**: the session's window shows on no monitor, so the page is where
  you can see and answer the question.
- **It started without a window**: above the terminal the page also says "`agent-board attach
  <name>` joins it from a terminal".
- **The board server restarts**: it keeps starting sessions in memory only, so it forgets them,
  while the session runs on. A page that was showing it says "the board server no longer knows
  `<name>`; it may still run: agent-board list shows it, agent-board attach `<name>` joins it,
  agent-board kill `<name>` ends it". Once the question is answered, in the session's window, if it has one, or
  at a terminal that attached, the session registers by itself and gets its tab, and a page still
  showing it goes to its Control view.

A start that failed, including one that gave up waiting (see [When a session cannot be
started](#when-a-session-cannot-be-started)), is not a starting session, even when something of it
still runs.

### Where the window opens

This section and the next are about a window: a start [without one](#starting-without-a-window)
changes nothing on the desktop and has no notice.

With the `umbriel` integration, the window opens on a new last workspace of one monitor (see
`AGENT_BOARD_SESSION_OUTPUT`), and the desktop is then returned to how it was. This is what a start
does while the monitors are on; [While the monitors are powered
off](#while-the-monitors-are-powered-off) says what it does otherwise.

1. The monitor's last workspace must be empty (umbriel keeps an empty one at the end of every
   monitor); the board switches the monitor to it, unless it already shows it and has the focus.
2. The board has the window manager spawn the terminal, and waits until the session host is up and
   the window of its process is found.
3. Every monitor it changed shows the workspace it showed before, and the window that had the
   keyboard has it again.

You see the target monitor show an empty workspace, then the terminal, then what it showed before, in
well under a second plus the window manager's animations. If the target is not the monitor you are
using, that monitor's picture does not change, but it is without the keyboard for that moment.
Anything you type during it goes into the new session. Someone starting a session from a phone sees
nothing of it. The board only switches workspaces and focuses the window that had the focus: it
never moves, resizes or closes a window.

If the window turns out to be on another workspace than the new one, the session runs, the page shows
its terminal all the same, and a notice names the workspace and the monitor. The window is left where
it is.

A notice of a start is a quiet line in the session's own Inbox, below the open items, with a
"Dismiss" button. It is there once the session has registered, and dismissing it removes it on every
device. The board server keeps it in memory only, so a restart of the server loses it.

With the `plain` integration the terminal is started with `systemd-run --user`, and the desktop puts
the window wherever it wants: the board changes nothing on the desktop and reports no placement. Use
it on any desktop but umbriel's.

The unit that `systemd-run` makes has a fixed description, and no word of the start is in it. By the
manual pages only, not tried: if the terminal, its shell or something they start outside the
terminal's own screen prints a line, the journal keeps it with the command line of a process of that
unit, which can hold the session's name, directory, options, start id and first prompt.

### While the monitors are powered off

A monitor that umbriel lists as enabled but not powered (`umbriel outputs --json` says `"powered":
false`) is powered off, as after the desktop went idle. When some monitor is enabled and none of the
enabled monitors is powered, umbriel refuses every request to show a workspace, so the placement above
cannot work. The board notes which window has the keyboard, has the window manager spawn the terminal,
waits for the session's window, and then gives the keyboard back to that window, if there was one and
it still exists. It sends no workspace request and no power request. Nothing lights up: the monitors
stay off, and waking them is not something the board does.

The keyboard is given back because umbriel gives the focus to the new window although no monitor
shows it, so without this your next keys would go into the session. It has limits:

- Between the spawn and the end of the wait, what you type can go into the new session, as in an
  ordinary start.
- If umbriel refuses the focus request, the start still succeeds, and the board's log says so.
- If no window had the keyboard, nothing is given back.
- If the start gives up before the window has appeared and the window opens later, the board does not
  act on it, so it may take the keyboard.

The window the terminal opens has no workspace of its own. When the monitors come on it appears on the
workspace a monitor shows then, next to whatever is there; several such starts leave several such
windows. The session runs from the start, and the page shows its terminal at once, which is then the
only place to see and answer a question it asks (see [When the session asks something
first](#when-the-session-asks-something-first)). Once it has registered, its Inbox has this
notice:

> This session's window has no workspace of its own, because the monitors are powered off; it will
> appear on the workspace a monitor shows when the monitors come on

The board never moves the window afterwards, neither when the monitors come on nor later. If umbriel
did put the window on a workspace after all, the notice is the one of a window on another workspace
(see [Where the window opens](#where-the-window-opens)).

This is how umbriel 1.1.0 behaved in a recorded check on the user's host with both monitors powered
off by idle: every request to show a workspace was refused; the spawn request was accepted, and within
a moment the window was listed with its process id and on no workspace and no monitor; when the
monitors came on, the window landed on the workspace the session output was showing.

A second check, on 2026-12-22 with umbriel 1.1.0, looked at the keyboard. It used small terminals that
record the keys they get, one of which had the focus when the monitors were powered off, and a virtual
keyboard pressed the keys; a real key may behave differently. The check sent the requests itself, not
through a start of the board. In each of two runs one key was pressed in the dark and another after the
monitors had come on:

- With the spawn request alone, the new window had the focus in the dark, and both keys went into it.
- With the focus then given back (the request was accepted about 50 ms after the new window was
  listed), both keys went to the window that had the focus before. No monitor came on or changed
  within 2 seconds of the request, and the new window, on no workspace in the dark, landed on the
  workspace the monitor showed after the wake.

Not seen were a lock screen, several waiting windows, and what a start does with one monitor off and
one on. In that case the start is an ordinary one: it uses a monitor that is powered, and an
`AGENT_BOARD_SESSION_OUTPUT` that names the monitor that is off falls back to a powered one (see
[Settings of starting a session](#settings-of-starting-a-session)).

### When a session cannot be started

The start fails with a message that says why. What a failed start leaves behind depends on how far
it got.

Nothing is left running when:

- the request is wrong: no directory at the path, a path that is not absolute, a location that is not
  `cage` or `host`, or a mode that is unknown or given for a host session;
- the board server does not know where its launcher is, or cannot use its control-socket directory,
  or every session name for the directory is taken;
- no desktop session is reachable: `systemctl` is not on the board server's `PATH`, the user manager
  does not answer, or its environment has neither `WAYLAND_DISPLAY` nor `DISPLAY` (this and the
  reasons below about the desktop, the window manager and the terminal are those of a start with a
  window);
- for a start without a window, `systemd-run` is not on the board server's `PATH` or cannot start the
  unit: "the session could not be started: <detail>";
- the window manager does not answer, cannot be reached or refuses a request (see below), or
  `umbriel` is not on the desktop's `PATH` (or `systemd-run` not on the board server's, for `plain`);
- the terminal's program is not on the desktop's `PATH`;
- the window manager reports no monitor that has the focus, the monitor has no empty workspace at its
  end, or it did not move the focus to the new workspace;
- the terminal could not be started.

A failed request to the window manager is worded by what kind of failure it was:

- "the window manager does not answer: <detail>" only when nothing answered: `umbriel` could not be
  run, did not finish in time, or printed something that is not readable, such as "umbriel's outputs
  are not a list". The detail is the umbriel client's own message.
- "the window manager cannot be reached: <words>" when there is no window manager to ask. The words
  are umbriel's own, such as "error: cannot find umbriel socket (is the compositor running?)", or the
  board's reason, found before any request was sent: "UMBRIEL_SOCKET is not set in the user manager's
  environment" and "umbriel is not on the desktop's PATH".
- "the window manager refused `<request>`: <words>" when umbriel was reached and answered with an
  error. The request is the command line as the `umbriel` client was run, and the words are umbriel's
  own message, or its exit status ("exit status: 1") when it gave none.

When the request that failed is the one that starts the terminal, the message says that first, with
the kind after it: "the terminal could not be started: the window manager refused `<request>`:
<words>", and likewise for the other two. A terminal that `systemd-run` could not start, for the
`plain` integration, is "the terminal could not be started: <detail>", as before. The start
information (`GET /api/start`) asks the window manager too: when that fails, it says `available:
false` with the message of the failure as its `reason`, which the page shows above the form, whose
Start button is then disabled while "Open a terminal window" is on.

No session is left either when the launcher failed, or the session ended at once (within 2 seconds
of coming up); the message then shows what it printed. The terminal window closes together with the
launcher, as `alacritty -e` does when its program ends; a terminal setting that keeps the window
open keeps it.

Something may be left running when the start gave up waiting. The board does not end what it
started, so the message "the session's window did not appear within 15 seconds" or "the session's
control socket did not appear within 15 seconds" does not mean that nothing runs:

- a terminal window may be open on the desktop, because it opened late, or because its program is
  not running the launcher;
- if the session came up but the board could not match its window to it (a window that publishes no
  process id, for instance), the session runs and registers on the board later like any other;
- after a start without a window, the unit may still be running the launcher.

Such a start is not a starting session: the page shows no terminal for it. To clean up after such a
timeout, run `agent-board list`: a session that runs shows there under the name the start used,
which comes from the directory. End it with `agent-board kill <name>`; closing its window does not
end it. Close a stray terminal window by hand.

When a start fails after the desktop was touched, the desktop is returned to how it was, in every
case above: the workspaces shown, and the window that had the keyboard. Only one session is started
at a time; the board keeps answering meanwhile. A failed start is written to the server's log (see
[The board service](#the-board-service)).

### Starting an ended session again

A **resumed start** starts a session that does not run any more, on the same conversation. The board
starts the launcher with `--resume` and the session's id in the session's directory, with or without
a window as for any start. The page has ["Resume" and "Resume in…"](#pausing-resuming-and-silencing-on-the-page)
for it.

`POST /api/sessions/<sid>/resumed-start` with `{}` starts the session where it ran. The body can name
a session location (`"location": "host"` or `"cage"`) and, for a cage, a `mode`, as a new start
does; a cage without one gets `auto`. It can also name `window`, a boolean, as a new start can, and
nothing else: no directory, prompt or arguments.
The directory is always the board's own record of the session. The answer is that of a start from
the page: `{"name": "<name>"}`, with a `warning` where the window needs one.

When the session has registered, it is on its old row. A silence stays, and a paused session is sent
the resume message. Where Claude Code gives the session a new id, the old row moves to it, unless the
new id's own board already holds something.

While the resumed start is under way, the session in the board's answers has
`"resuming": {"name": "<name>", "words": "Resuming…"}`, where `name` can be `null`. After one that
failed it has `"resumeFailed": {"reason": "<reason>", "words": "Could not be resumed: <reason>"}`,
until a new resumed start or `POST /api/sessions/<sid>/ending`. A live session has neither. On a
paused session these words are also `pause.words`. The server keeps both in memory only, so a restart
forgets them: a resumed start under way then ends like a start by hand, and no resume message is
typed.

A failed resumed start shows one of these reasons:

| Reason                                              | When                                                              |
| --------------------------------------------------- | ----------------------------------------------------------------- |
| "the launcher failed: …"                            | The launcher could not start the session.                         |
| "the session ended at once with exit status N"      | The program ended while the start waited for it.                  |
| "it ended before it registered, with exit status N" | The program ended later, before the session registered.           |
| "it ended before it registered"                     | The same, where the session host reports nothing about the end.   |
| "it did not register"                               | The board waited 2 minutes and saw no registration of this start. |
| "the board server did not finish the start"         | The start was given up inside the server.                         |

Where the program's last line is known, the reason goes on with `; its last line was "<line>"`. The
board shows how the program ended and names no cause, since it does not know one. The line is in no
log. The session host reports the exit status and the line only for a program that ended by itself
and whose terminal no page had joined.

A resumed start that is refused answers 409 `{"error": "<words>", "kind": "<kind>"}`. The first of
these that holds is the answer:

| `kind`            | `error`                                            |
| ----------------- | -------------------------------------------------- |
| `running`         | "this session is running"                          |
| `resuming`        | "this session is being resumed already"            |
| `no_record`       | "the board has no record of where it ran"          |
| `other_location`  | "its conversation can be opened only where it ran" |
| `directory_gone`  | "its directory is no longer there"                 |
| `no_conversation` | "its conversation is no longer on this PC"         |

A session without a board is answered with 404. A body that is not valid is answered with 400, before
`other_location` is looked at. A start that fails answers as a failed start from the page does, with 503.

#### Session locations

A session that ran on the host can be started again on the host or in a cage. One that ran in a cage
can be started in a cage only; it is not offered the host, also when it came from the host. A session
that ran in the home directory itself is offered the host alone, since a cage has a scratch directory
in its place and would not find the conversation. The home is compared as it is configured, so a
home reached through a symlink may still be offered a cage.

No start in a cage was tried with a real session, neither one of a session that ran on the host nor
one of a session that ran in a cage. If a start in a cage does not find the conversation for another
reason, the start fails, the board shows how the program ended and its last line, where the session
host reports them, and the session can be started on the host again.

Also not tried with a real session: a conversation that is gone, and a forced pause while an agent
runs in the foreground.

### Settings of starting a session

They go into the environment file `~/.config/agent-board/agent-board.env`; then run `systemctl
--user restart agent-board.service`. An empty value counts as unset.

| Setting                       | Default                                                              | Meaning                                                                                                                                                                                                                                                                                                                                                                         |
| ----------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `AGENT_BOARD_TERMINAL`        | `alacritty -e`                                                       | The terminal command: the launcher's words are appended to it, each quoted for the shell. Its first word is the terminal's program, which must be on the desktop's `PATH`.                                                                                                                                                                                                      |
| `AGENT_BOARD_WINDOW_MANAGER`  | unset: `umbriel` when the desktop has `UMBRIEL_SOCKET`, else `plain` | `umbriel` or `plain`. Any other value stops the board server from starting.                                                                                                                                                                                                                                                                                                     |
| `AGENT_BOARD_SESSION_OUTPUT`  | unset: the monitor that has the focus                                | The monitor the window opens on, by its connector name, such as `DP-3`, or by its identity, the `config_name` of `umbriel outputs --json`, either without regard to case. When no connected, enabled monitor matches at the moment of a start, or the one that matches is powered off, a powered monitor is used (the focused one, among the powered ones) and the start warns. |
| `AGENT_BOARD_CAGE_WORK_ROOTS` | `~/code`, `~/code-private`, `~/triage-issues`, `~/tmp`               | The directories a cage reaches without `--mount-cwd`, separated by commas or whitespace. Every entry is absolute or starts with `~`.                                                                                                                                                                                                                                            |
| `AGENT_BOARD_START_WINDOW`    | on                                                                   | A switch: `1`, `true` or `yes` on, `0`, `false` or `no` off. Whether a start from the page opens a terminal window when its request does not say. Any other value stops the board server from starting.                                                                                                                                                                         |

The work roots also matter for [images](#images): with a state directory outside `~/.claude`, a cage
session can take them only when that directory is under a work root.

To have sessions start without a window unless the form's switch says otherwise, add
`AGENT_BOARD_START_WINDOW=0` to the environment file and restart the service.

To choose the monitor, add `AGENT_BOARD_SESSION_OUTPUT=DP-3`, with the monitor's connector name
from `umbriel outputs`, to the environment file and restart the service. The monitor's identity
works too, and survives a replug that gives the monitor another connector name: it is the
`config_name` that `umbriel outputs --json` reports for it (make, model and serial), such as
`AGENT_BOARD_SESSION_OUTPUT=LG Electronics LG ULTRAGEAR 000000000000`, written without quotes.
Either is matched without regard to case, and an identity wins over another monitor's connector
name. The setting is checked at every start, so a monitor that is unplugged does not stop starts:
the focused monitor is used, and the session's [notice](#where-the-window-opens) says "This session's
window opened on <monitor used>, because the session output <monitor> is not connected". A monitor
that is connected but powered off, while another one is powered, is handled the same way, and the
notice ends "is powered off". The monitor used is followed by its identity in parentheses when it has
one. When every monitor is powered off, the session output plays no
part (see [While the monitors are powered
off](#while-the-monitors-are-powered-off)).

The board reads the user manager's environment (`systemctl --user show-environment`) at every
start with a window, never its own, because the board service has no display variables of its own. `WAYLAND_DISPLAY`
or `DISPLAY` there means a desktop session is reachable.
`UMBRIEL_SOCKET`, `umbriel`, the terminal's program and everything the window manager runs are looked
up on that environment's `PATH`; `systemctl` and `systemd-run` are found on the board server's own.
Every start is also recorded in the event log (see [Security](#security)).

## Usage of Claude subscriptions

The board can read how much of the 5-hour and weekly limits of your Claude subscriptions is used, as
another program, `cswap`, reports it. It is off by default, and while it is off the board starts no
process for it.

To switch it on, find the absolute path of `cswap` with `command -v cswap`, add these lines to the
environment file (see [The board service](#the-board-service)), with that path, and run `systemctl
--user restart agent-board.service`:

```sh
AGENT_BOARD_USAGE=1
AGENT_BOARD_USAGE_COMMAND=/absolute/path/to/cswap
```

`~` is not expanded there. To switch it off, remove the `AGENT_BOARD_USAGE` line, or set it to `0`,
and restart the board.

### What runs

With usage on, the board runs `cswap list --json` when it starts and then once every interval,
whether or not anyone looks. Nothing else causes a run: no page load, request or command. `cswap` can
refresh a login while it answers, so **switching usage on makes that occasional refresh of a login
automatic.** The board runs no other `cswap` command, never switches accounts and itself opens no
file of `cswap`'s or Claude's.

A refresh that is cut short can lose the login. Each run is therefore a transient user unit of its
own, `agent-board-usage`, outside the board's unit: the board never ends a run, and restarting the
board does not stop it. While one is alive, another board of the same user cannot start one beside it
and tries again at its next interval. The unit has a time limit: after 15 minutes `cswap` is
interrupted, and killed if it is still there 4 minutes later.

What remains:

- A logout without lingering, a shutdown or a power loss during a refresh can still lose a login.
- A run writes its output to the board. If the board is gone, after a restart for example, a
  program that writes in the middle of a run and does not handle the broken pipe could end there.
  Whether `cswap` does has not been tried.

### The interval

The interval is 5 minutes unless `AGENT_BOARD_USAGE_REFRESH_MINUTES` sets another, at least 4, since
`cswap` answers from its own cache for 180 seconds. In `cswap` each account also has its own time of
the next poll, roughly 3 to 10 minutes away, so not every run brings something new. With more
accounts choose a longer interval, as it is not known whether they share a request budget. After a
failed run the interval doubles, again after each further one, up to an hour (or the set interval, if
that is longer); the next successful run restores it.

### What the board tells

For each account: a label, how much of the 5-hour and of the weekly limit is used, when each resets,
how old those figures are and a status. At most 8 accounts are listed, in the order of `cswap`'s
slots, and the rest are only counted.

The label is the account's alias in `cswap`. It is "Account N", with the number of the slot, when
there is no alias, or the alias is longer than 24 characters, holds anything but letters, digits,
spaces, `-`, `_` and `.`, reads like "Account 2", or repeats the account's e-mail or organisation
name.

An account that must sign in again, one without credentials and an API key have no figures, and the
board says which of these it is. Nor are there figures for an account for which `cswap` gave no usage
or a status the board does not know. Where there is no current usage but an earlier one, that one is
shown as not current. A limit whose reset time has passed since the reading has no percentage. When
nothing newer has been read for three intervals, the whole reading is stale, and the board says why.
After the computer slept, a reading can be stale until the next run.

### Nearly used up and used up

The page tints what is running out: orange from `AGENT_BOARD_USAGE_WARN_PERCENT`, 80 by default, and
red at 100. Each of the two limits of each account is judged by itself, on the percentage as the page
shows it, so 99.9, shown as "99%", is not red. A limit that is over is marked on its bar and its
percentage, and the account's name takes the colour of the worse of its two limits. The usage line of
a phone shows one account: its "+N more" takes the colour of the worst of those it leaves out. An
earlier usage is judged like a current one, and a limit without a percentage is not judged. A screen
reader is told "nearly used up" or "used up". With 100 nothing turns orange; red cannot be moved.

`GET /api/usage` holds the setting as `warnAtPercent`, absent when usage is off. The widget on the
Noctalia bar is not tinted by it.

The board also tells which accounts are **active**: the used share of the 5-hour or of the weekly
limit of such an account rose in a reading within the last 20 minutes, or three refresh intervals if
that is longer. It does not mean that the next request goes to that account, that no other account is
in use, or that the use was this computer's: any machine or tool on that login moves the same figure.
Two accounts can be active at once, and use too small to move the figure is not seen. What it tells
lags by the refresh interval and `cswap`'s own wait, usually 5 to 15 minutes. It is not known after a
start until two readings could be compared, and whenever `cswap` gave nothing new for longer than
that span. For an account with status `ok`, `agent-board usage` then says that it is not known. For
an account with any other status, `stale` and `error` among them, the command gives the status or
the reason and says nothing on use, and the answer leaves `active` and `roseSecondsAgo` out. That
silence does not mean that the account is not in use; the board never says that of any account.

`GET /api/usage` has three fields for this:

- `activeWithinMinutes`, beside `intervalMinutes`: that span in whole minutes. It is absent only when
  usage is off.
- `active`, of an account: `true` if its share rose within the span, `false` if readings were
  compared within the span and none showed a rise. It is absent when this is not known: nothing was
  compared yet, the last comparison is older than the span, the account's status is not `ok` or the
  `state` of the answer is not `ok`.
- `roseSecondsAgo`, of an account: the whole seconds since the figures in which the last rise was
  seen. It stays after `active` has become `false` or absent. It is absent when no rise was seen
  since the board started or since it dropped what it had seen of the account, and when the account's
  status or the `state` is not `ok`.

`agent-board usage` prints what the running board holds, with times in local time. It runs nothing
and never starts the board; `GET /api/usage` answers the same as JSON. With made-up accounts:

```
$ agent-board usage
the board read the usage 2 minutes ago; it reads every 5 minutes
example-one  5 hours: 42%, resets 2030-01-01 15:00  week: 17%, resets 2030-01-05 09:00  2 minutes old  active: use last rose 2 minutes ago
example-two  5 hours: ended, nothing newer known  week: 61%, resets 2030-01-03 09:00  6 hours old  not current
Account 3  sign in again in cswap
example-four  5 hours: 3%, resets 2030-01-01 14:00  week: 9%, resets 2030-01-06 09:00  4 minutes old  no rise in the last 20 minutes
```

The widget [on the Noctalia bar](#on-the-noctalia-bar) shows the usage too.

The reading is kept in memory only: after a restart there is nothing until the first run ends. No
file and no log line of the board holds a label, a figure, the path of the program or what it
printed; the log says why reading failed when that begins or changes, and when it works again.

### What is not certain

The figures are another program's reading of an endpoint that is not documented. It may change or be
rate-limited, the terms of using it are unclear, and suspension or termination of an account is a
possible consequence.

## CPU and memory of this PC

The board can tell how much of the PC's CPU and memory is in use, and how much of that each running
session uses. The page [shows it](#usage-and-this-pc), and `GET /api/machine` answers it as JSON.
There is nothing to switch on, and the board starts no program for it.

The first request starts the reading. It is repeated every 5 seconds for as long as somebody asks,
and stops 30 seconds after the last request, so nothing is read while no page asks. The PC's own
values of the last 5 minutes are kept, in memory only, and are gone after a restart.

### What the figures mean

- **CPU** is a percentage of all cores together, over the time between two readings: on a PC with 8
  cores, one fully busy core is 12.5%. The first reading has nothing to compare with, so a value is
  `measuring` until the second.
- **Memory** of the PC is what is in use: the total without what is still available to programs.
  What the system can give back at once, such as its cache of files, is not in it.
- **A session's CPU and memory** are those of its session host and of everything that runs below it.
  For a session in a cage, those of its container are added.
- **A session's memory is smaller than in a system monitor.** A monitor usually counts the program
  files that a process has mapped, and counts memory that several processes share once for each. The
  board leaves out the mapped files, which the PC's own figure does not count as in use either, and
  divides shared memory among the processes that share it. When reading the memory takes long, it is
  read less often than the CPU, at the least every 30 seconds.

`other`, "Other on this PC", is what is left of the PC's figures without those of the sessions, and
never below zero. It holds every other program, the system itself and the board. It also holds what
a session started that no longer runs below its session host, such as a program that detached
itself, and the whole use of a session whose figures cannot be read.

### When a session has no figures

Each running session has a `state`. With `ok` it has figures, with `measuring` they are still to
come, and with `cannot_be_read` there are none, for one of these reasons:

- The session has no session host that confirms it, for example because it was not started with
  `agent-board launch`.
- It runs in a cage whose container the board does not know. The board learns of the container from
  a record that agent-cage leaves in `$XDG_RUNTIME_DIR/agent-cage`. That takes an agent-cage that
  writes the record and a cage started since; a cage started by an older one has no figures until it
  is started again. A cage without a record is `measuring` for its first minute.
- The board server has no `XDG_RUNTIME_DIR`, for a session in a cage.
- Two boards belong to one session host, when its program went on to another session. The one that
  changed last has the figures.

No process name, command line, path, process id or container id is in the answer or in the log. The
log says that something cannot be read when that begins or changes, and when it works again; it
names a session by its session id alone.

## On the Noctalia bar

A plugin for Noctalia, a desktop shell, shows on its bar how many
things of the board's sessions wait for you; [the deploys](#deploys) are not counted there. It needs Noctalia 5.4 or newer, and `xdg-open` to open the
browser. Its first version ran on a real bar, a horizontal one with a dark theme. The tests run it
without a bar; a light theme, a vertical bar, a second screen and the figures of the subscriptions
have not been tried.

The **bar widget** is the board's mark, a glyph in the color of the bar's icons:

- With things waiting, their number stands beside it, below it on a vertical bar, as text in the
  theme's color, `99+` above 99, and the tooltip says "{count} waiting for you".
- With nothing waiting it is the same glyph at full strength without a number, "Nothing waits for
  you".
- Before the first reading it is dimmed, "Reading agent-board".
- When the board cannot be reached it is dimmed and crossed off, "agent-board cannot be reached". One
  reading that fails to run changes nothing; the second in a row does this. A reading without an end
  is given up, at the earliest after ten seconds, and counts as one that failed.
- With a board older than the command it looks the same, "The board is older than this widget:
  restart it".

A press on it opens the **widget panel**: the number that waits, and the sessions under "Waiting for
you", "Running" and "Paused", each with its title, its state and its own number. More than 5
sessions with nothing waiting are folded into one line, which a press unfolds. Without any session
it says "No live sessions". A press on a session opens the board at it, and "Open the board" opens
the board; both close the panel. A right press on the mark opens the board at once. Where there is
nothing to list, the panel says why instead: "Reading agent-board", "agent-board cannot be reached",
"The agent-board command was not found" or "The board is older than this widget: restart it". After
an update of the board it may also say "This widget is older than the board. Run: agent-board
noctalia install".

Where the board reads the [usage of Claude subscriptions](#usage-of-claude-subscriptions), the bar
also holds the figures of one of them, after the mark and the number: `35% (5h)/70% (7d)`, the used
shares of the 5-hour and of the weekly limit, in the color of the bar's text. On a vertical bar the
two figures stand one under the other, without the names. An unknown share reads `–`. The tooltip
goes on with the account's name, when its limits reset and what is known of its use.

- The account is an **active** one, in the sense of [What the board tells](#what-the-board-tells):
  of several, the one whose use rose last.
- The figures are dimmed where no account is active: they are then those of the account whose use was
  last seen to rise, or of the only account that has figures.
- Nothing stands there with usage off, with several accounts and no rise seen since the board
  started, and where the board cannot be asked.

The panel then lists under "Claude subscriptions", after the sessions, when the usage was read and
every listed account: its name, "active" where it is, and both limits with their figures and reset
times. An account has a line of words only where its figures are not current or it has none, and the
line says why. The account on the bar has the stronger name. The widget shows nothing of the CPU or
memory of this computer.

The widget reads through `agent-board waiting --json`, every five seconds unless set otherwise. It
writes nothing, keeps no credential and never starts a stopped board.

### Installing and removing it

Run this yourself; the board never does:

```sh
agent-board noctalia install
```

It writes the plugin's files and `installed.json`, which names the program that installed them, into
`noctalia/plugins/agent-board/` under `$XDG_DATA_HOME`, or under `~/.local/share` where that is not
set, and prints each file. Two steps are left, both in Noctalia:

1. `noctalia msg plugins enable marcinjahn/agent-board`
2. Settings, the bar, "Add widget", "agent-board"; or, in the configuration, a widget with
   `type = "marcinjahn/agent-board:mark"` named in a bar's start, center or end.

The plugin has two settings:

- "Seconds between readings": 2 to 60, by default 5.
- "Path of the agent-board command": empty by default, which means the program that installed the
  widget.

The widget on a bar has three more:

- "Hide at zero": hides the mark while nothing waits for you; off by default. The mark still shows
  when the board cannot be reached. Where figures of a subscription stand on the bar, they stay and
  the mark alone goes.
- "Usage on the bar": "Both limits, with their names", by default (`35% (5h)/70% (7d)`), "Both
  limits, short" (`35%/70%`) or "Hidden". The tooltip and the panel say the same with each.
- "Color of the count": "The theme's color", by default, which is the `primary` role of the theme's
  palette, or "The bar's color", which is the color of the bar's text. It differs from the mark's
  where you gave the bar's icons a color of their own. The number in the panel stays amber.

After an update of the board, run `agent-board noctalia install` again. It also removes a file of its
own that the new version no longer has, and prints `Removed <path>`. `agent-board noctalia status`
says which of these holds:

```text
Not installed.
Installed, version 1.2.0, the one this agent-board carries.
Installed, version 1.1.0; this agent-board carries 1.2.0. Run: agent-board noctalia install
```

`agent-board noctalia uninstall` removes the files, prints each, and leaves you the two steps: take
the widget off the bar, and `noctalia msg plugins disable marcinjahn/agent-board`. With nothing
installed it prints `Not installed.`. `install` and `uninstall` change nothing in a directory that is
not this plugin's, and exit with 1: `<directory> holds another plugin; nothing was changed.` All
three commands take `--data-dir <directory>` for another data directory.

### For another bar or a script

`agent-board waiting` prints what waits for you and never starts the board:

```text
3 waiting for you
  2  Tidy the import script: 1 needs you, 1 to read · Your turn
  1  Plan the garden shed: 1 needs you · Your turn
```

The first line is `Nothing waits for you.` when nothing does. A line follows for each session with a
number, and a silenced one ends in ` (silenced)`. `agent-board waiting --json` always prints exactly
one document, also when the board cannot be read:

```json
{
  "state": "ok",
  "boardUrl": "http://127.0.0.1:7433/",
  "widgetVersion": "1.2.0",
  "version": 1,
  "total": 2,
  "groups": [
    {
      "key": "waiting",
      "title": "Waiting for you",
      "sessions": [
        {
          "id": "0a1b",
          "title": "Tidy the import script",
          "state": "1 needs you, 1 to read · Your turn",
          "count": 2,
          "url": "http://127.0.0.1:7433/#0a1b"
        }
      ]
    }
  ],
  "usage": {
    "state": "ok",
    "words": "Read 2 min ago",
    "accounts": [
      {
        "label": "example-one",
        "active": true,
        "onBar": true,
        "fiveHour": { "figure": "35%", "resets": "resets in 2 h 10 min" },
        "sevenDay": { "figure": "70%", "resets": "resets in 3 d 4 h" }
      },
      {
        "label": "example-two",
        "active": false,
        "fiveHour": { "figure": "–", "resets": "reset, nothing newer known" },
        "sevenDay": { "figure": "9%", "resets": "resets in 5 d" }
      }
    ],
    "accountsLeftOut": 0,
    "bar": {
      "label": "example-one",
      "fiveHour": "35%",
      "sevenDay": "70%",
      "dimmed": false,
      "words": "example-one: 5 hours 35%, resets in 2 h 10 min; week 70%, resets in 3 d 4 h; use last rose 2 min ago"
    }
  }
}
```

| Field           | What it is                                                                    |
| --------------- | ----------------------------------------------------------------------------- |
| `state`         | `ok`, `unreachable` or `older board`.                                         |
| `boardUrl`      | The address of the board's page; missing where that address is not known.     |
| `widgetVersion` | The version of the Noctalia plugin that this command carries.                 |
| `reason`        | With `unreachable` only, why.                                                 |
| `version`       | The version of the document's form, 1.                                        |
| `total`         | How many things wait for you, those of silenced sessions left out.            |
| `groups`        | `waiting`, `running` and `paused`, in that order; an empty group is left out. |
| `key`, `title`  | Of a group; the titles are "Waiting for you", "Running" and "Paused".         |
| `sessions`      | Of a group, its sessions.                                                     |
| `id`, `title`   | Of a session.                                                                 |
| `state`         | Of a session, what the page's sessions list says of it, in the page's words.  |
| `count`         | Of a session, how many things of it wait for you.                             |
| `silenced`      | `true` on a silenced session; absent on any other.                            |
| `url`           | Of a session, the address of the board's page at it.                          |

`version`, `total` and `groups` are there with `ok` only. The `reason` is `nothing is listening`,
`no answer in time`, `the board refused the request`, `the board answered with an error`, `the
answer could not be read` or `the board's address is not known`.

`usage` is there with `ok` only, and only where the board reads the
[usage of Claude subscriptions](#usage-of-claude-subscriptions). It holds what the board last read,
in words and figures to show as they are; asking for it causes no reading. Its fields:

| Field                  | What it is                                                                                                                                                                                 |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `state`                | `ok`, `stale`, `no_reading_yet`, `not_available` or `no_accounts`.                                                                                                                         |
| `words`                | The state in words, with `ok` and `stale` also the time since the reading.                                                                                                                 |
| `accounts`             | The listed accounts; missing where there is no reading.                                                                                                                                    |
| `accountsLeftOut`      | How many accounts are not listed; missing where there is no reading.                                                                                                                       |
| `bar`                  | The account to show where there is room for one; missing where none has a figure, or several have one and no use was seen to rise.                                                         |
| `label`                | Of an account and of `bar`, the account's name.                                                                                                                                            |
| `active`               | Of an account, whether its use rose lately; missing where that is not known, the account has no current usage or the `state` is not `ok`.                                                  |
| `onBar`                | `true` on the account that `bar` shows; missing on any other.                                                                                                                              |
| `fiveHour`, `sevenDay` | Of an account, its two limits; both missing where it has no usage. Of `bar`, their figures as text.                                                                                        |
| `figure`               | Of a limit, the used share, or `–` where it is not known or the limit has reset since. `100%` is shown only once the limit is reached.                                                     |
| `resets`               | Of a limit, when it resets; missing where that is not known.                                                                                                                               |
| `words`                | Of an account, how old its figures are where they are not current, or why it has none; missing on any other. Of `bar`, all of it in one line with what is known of its use, for a tooltip. |
| `dimmed`               | Of `bar`, always there: `false` where the account is active, `true` where it only was the last seen to rise or is the only one with a figure.                                              |

| Exit code | `state`       | On standard error, without `--json`                 |
| --------- | ------------- | --------------------------------------------------- |
| 0         | `ok`          |                                                     |
| 3         | `unreachable` | `The board cannot be reached: <reason>.`            |
| 4         | `older board` | `The board is older than this command: restart it.` |

Where the board's address is not known, as with an `AGENT_BOARD_PORT` that is no number, `--json`
ends with 3, and the plain form with an error and exit code 1.

The command asks the board with `GET /api/waiting`. That route is meant for a paired device or you
and not for a session key, though like the page's poll it is not yet refused to anyone who can reach
the board.

## Cleaning up

`agent-board cleanup` removes what the board keeps for sessions that are gone. It lists what it
would remove, with sizes and a total, and asks before it removes exactly that. Each session is listed
with its last change, size and id, and with "archived" when it is archived on the board. Run
it on the host; it refuses inside a cage, which cannot tell which of the host's sessions are running.

```sh
agent-board cleanup --dry-run          # list only, remove nothing
agent-board cleanup                    # list, ask, remove
agent-board cleanup --older-than 36h   # a lower age than the default of 7 days
```

`--yes` removes without asking. Without a terminal it is the only way to remove anything.

**Dead sessions.** A session is dead when nobody holds its lifeline, its board's link names no session
host that is there, and the board server remembers no start of it. A session that is not dead is never
touched, however old it is. Where this cannot be told (a board or its link cannot be read, the
lifeline cannot be probed, or there is no telling whether the session host is there), everything of
the session stays, and the listing names it under "Staying". A board whose link cannot be read may
link any session host, so the files of all session hosts stay as well, as they do when there is no
telling which session hosts are there. The listing says so when that keeps files that are old enough
to go, and names the boards that cause it.

**Age.** `--older-than` takes days or hours (`7d`, the default, or `36h`). A session's age is measured
from the last change of its board file, not from the moment the session ended:

- a session that was not touched for ten days and ended yesterday goes at once;
- archiving a session, ticking one of its items or setting its [session tag](#the-session-tag)
  changes the board, so its age starts again.

A tag keeps no board: a tagged session goes like any other. A board with a tag holds content, so it
is removed by age only.

Whatever the age asked for, nothing changed within the last 60 seconds goes, as it may be being
written.

The record of a shell that has ended goes by age too, counted from its last change.

**Paused sessions.** A session with a [pause](#pausing-and-silencing-a-session) is kept, however old
it is. The listing and the report of a removal count those that would otherwise go, as "1 paused
session kept" or "3 paused sessions kept". To give one up, choose "Give up the pause" in its menu on
the page, or end its pause with `POST /api/sessions/<sid>/ending`. A silenced session is removed as
any other.

A dead session goes with its board, registration record, lifeline and images, so its ended tab
disappears from the board. Leftovers of the same age go too: files and directories of the board that
belong to nothing any more (the table below).

**With and without the board server.** When the server is running, the command asks it to list and to
remove over the owner's channel only (`POST /api/cleanup`, see [Pairing and
callers](#pairing-and-callers)). A server older than the command does not know that request: nothing
is removed, and the command says to restart the service. A server that runs without the owner's
channel refuses it, and nothing is removed either. When the server is not running, the command
works on the state directory itself and never starts it; while the question is open it holds the state
directory's lock, so the server cannot start before you answer. Either way it looks at every entry
again right before removing it. One that came into use since it was listed is kept and reported.

**Exit codes.** 0 when it listed (`--dry-run`), found nothing, was told no, or removed everything it
could, entries kept because they came into use included. 1 when something could not be removed, when
it needed `--yes`, or when it could not do its work at all (a cage, a server that is too old, say).

### What the board writes

`<state>` is the state directory (`~/.claude/agent-board`), `<runtime>` is
`$XDG_RUNTIME_DIR/agent-board`, `<private>` is the private directory (`~/.local/state/agent-board`,
or `AGENT_BOARD_PRIVATE_DIR`), which is made with mode 0700, its files with mode 0600, only once
something is written there.

| What                  | Where                                                                                                                    | What bounds it                                                                                                          | Removed by `cleanup`                                 |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Boards                | `<state>/boards/<sid>.json`                                                                                              | The server's start removes bare ones and those of sessions dead for 30 days.                                            | Yes, of dead sessions.                               |
| Registration records  | `<state>/sessions/<sid>.json`                                                                                            | Nothing writes them any more.                                                                                           | Yes, with a dead session, or when there is no board. |
| Lifeline files        | `<state>/lifelines/<sid>`                                                                                                | They go with a board the server removes.                                                                                | Yes, with a dead session, or when there is no board. |
| Images                | `<state>/images/<session host>/`                                                                                         | See [Images](#images): 24 hours, 20 per session host, 200 MiB in all.                                                   | Yes, with a dead session, or when no board links it. |
| Watcher directories   | `<state>/watchers/<watcher>/`                                                                                            | Nothing writes them any more.                                                                                           | Yes, when unmarked for over an hour.                 |
| Window layout notes   | `<state>/layouts/<window>.json`                                                                                          | Nothing writes them any more.                                                                                           | Yes.                                                 |
| Unfinished writes     | `*.tmp` in `boards`, `sessions` and `layouts`, and `<state>/recent-directories.tmp`                                      | The server's start removes those of boards.                                                                             | Yes.                                                 |
| Session host files    | `<runtime>/<name>.sock`, `.lock`, `.error`, `.record`, and an unfinished `.<name>.error.<pid>` or `.<name>.record.<pid>` | A session host removes its own when it ends, but for the record of a shell; the runtime directory is emptied at logout. | Yes, when nothing holds or answers to the name.      |
| Opening marks         | `<runtime>/.<word>.opening`                                                                                              | One a window being opened, removed by its viewer or when the opening fails; emptied at logout as above.                 | Yes.                                                 |
| Event log             | `<state>/events.jsonl`, `events.jsonl.1`                                                                                 | Rotated at 4 MiB, with one previous file.                                                                               | No.                                                  |
| Recent directories    | `<state>/recent-directories.json`                                                                                        | The ten most recent.                                                                                                    | No.                                                  |
| Server lock           | `<state>/server.lock`                                                                                                    | One empty file.                                                                                                         | No.                                                  |
| Settings and the unit | `~/.config/agent-board/`, `~/.config/systemd/user/`                                                                      | One file each.                                                                                                          | No.                                                  |
| Push key              | `<private>/push-key.json`                                                                                                | One file, made on first use and never replaced.                                                                         | No.                                                  |
| Push subscriptions    | `<private>/push-subscriptions.json`                                                                                      | At most 8; see [Push notifications](#push-notifications).                                                               | No.                                                  |
| Switches for reports  | `<private>/report-notifications.json`                                                                                    | At most one entry a subscription.                                                                                       | No.                                                  |
| Deploy queue          | `<private>/deploy-queue.json`                                                                                            | The server's start removes deployments finished for more than 30 days.                                                  | No.                                                  |
| Deploy readings       | `<private>/deploy-readings.json`                                                                                         | A reading goes with its entry; a workflow's jobs are forgotten after 90 days unused.                                    | No.                                                  |
| Deploy lines          | `<private>/deploy-lines.json`                                                                                            | What the hub declared and was told; what concerns a deployment goes with its entry.                                     | No.                                                  |
| Paired devices        | `<private>/paired-devices.json`                                                                                          | One entry a device, until `devices revoke`.                                                                             | No.                                                  |
| Timeline files        | `<private>/timelines/<sid>.jsonl`                                                                                        | 5,000 entries. The server's start removes those without a board, and all with the setting off.                          | Yes, with the session's board.                       |
| Repository reads      | `<private>/repository-reads/read-<random>/`                                                                              | One a running read, removed after it; the server's start removes what was left.                                         | No.                                                  |
| Owner's channel       | `<runtime>/owner-<port>.channel`                                                                                         | One a port; the next start replaces a left one.                                                                         | No.                                                  |
| Recordings            | the directory given to `launch --record`                                                                                 | Nothing.                                                                                                                | No.                                                  |

Outside these, `agent-board noctalia install`, which only you run, writes the plugin's files into
`noctalia/plugins/agent-board/` of your data directory (see [On the Noctalia
bar](#on-the-noctalia-bar)). `agent-board noctalia uninstall` removes them; `cleanup` does not.

The record of a shell (`.record`) never holds a keystroke, anything the shell or its programs
printed, or a title.

The directory of a read of [a task's or a phase's changes](#the-changes-of-tasks-and-phases) is a
small `git` directory with a fixed configuration, rebuilt indexes and tree objects: they hold names,
modes and ids, never the content of a file. Where there is no private directory, or the directory
cannot be made in it, commits are read through such a directory in the system's temporary directory,
and working files are not read. The server's start does not remove one left there.

A server without a deploy queue makes it from the deploy rows of the boards. One that cannot use the
file leaves it as it is, says why in its log and deploys nothing until you mend it or move it away
and restart it. A server without a private directory deploys nothing either.

A server that cannot use the file of the deploy lines says so in its log, leaves it as it is and
keeps what it learns in memory: the hub has to declare `--lines` again after a restart.

The list of paired devices holds a digest of each device token, not the token. Pairing codes and
terminal tickets are kept in memory only.

`cleanup` also never removes what is not the board's own: Claude Code's files (its settings and
transcripts, for example) and the files of other tools.

**Running it regularly.** A `systemd` user timer, or a cron job, can call
`~/code-private/agent-board/bin/agent-board cleanup --yes`; the board installs nothing of the
kind, and without a terminal `--yes` is needed. cron sets no `XDG_RUNTIME_DIR`, so a run from it while
the server is stopped keeps every board that has a link.

## Updating

Before an update that changes what the board stores or how sessions are started, copy the state
directory first (see [Going back](#going-back)).

Build the new version before moving the default checkout to it, so the binary is already in place
when the checkout changes. On the host:

```sh
cd ~/code-private/agent-board
jj git fetch
jj workspace add --name board-build -r main@origin ~/code-private/agent-board-build
~/code-private/agent-board-build/scripts/build --into ~/code-private/agent-board
jj new main@origin
~/code-private/agent-board/.bin/agent-board install
jj workspace forget board-build
rm -rf ~/code-private/agent-board-build
```

When the build or `install` asks you to end the sessions (see [Building](#building) and
[Installing](#installing)), end them and run that step again. Keep the build workspace until both
have succeeded.

`install` restarts the service, which runs the new build. Open pages and devices take up the new page
by themselves, a page in sight within about a minute (see [What the device
keeps](#what-the-device-keeps)). Only a page still open from a version before the board kept its page
is reloaded once by hand.

## Going back

Before an update that changes what the board stores or how sessions are started, the first step is a
copy of the state directory:

```sh
cp -a ~/.claude/agent-board ~/agent-board-copy
```

A version from before the name `agent-board` needs steps of its own, which use the copies in
`~/.claude/agent-board-before-<date and time>`; `install` alone does not bring the old names back.

To go back to an earlier version that already has the name `agent-board`:

1. End every controllable session (`agent-board kill <name>`, or `agent-board kill --force
   <name>` for one that does not answer).
2. Put the checkout back to the earlier commit. This comes first, because an older build script looks
   for a file that the newer checkout does not have.
3. Build it, and run that build's `install`, which puts back the hooks and the skill link that
   version uses.

Nothing has to be cleared on the devices. The board is asked for the page first, so they show the
earlier page, also one from before the page was kept: its service worker takes the place of the newer
one and leaves every page to the board. What the device had kept then lies unused in the browser's
storage for the address, until you clear that or a later version replaces it.

A commit from before `web/` existed does not ignore the packages, the page build and what a run of
the browser suite leaves there, and jj would take them into a commit. Before going to such a commit,
remove these directories:

```sh
rm -rf ~/code-private/agent-board/web/node_modules ~/code-private/agent-board/web/dist \
  ~/code-private/agent-board/web/test-results ~/code-private/agent-board/web/playwright-report
```

Building such a commit needs no Node. Then:

```sh
cd ~/code-private/agent-board
jj new <earlier commit>
scripts/build
.bin/agent-board install
```

The earlier binary reads boards that the newer one saved. One from before the [deploy
queue](#deploys) does not read the queue's file, and shows a hub's rows as they were when you
updated.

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

While working, the Rust tests of one crate and of all that depends on it (`rdeps`), or of that
crate alone (`package`):

```sh
cargo nextest run --locked --workspace -E 'rdeps(<crate>)'
cargo nextest run --locked --workspace -E 'package(<crate>)'
```

Everything, once before a push:

```sh
(cd web && npm ci --ignore-scripts && npm run check && npm run build && npm test)
cargo nextest run --locked --workspace
cargo build --locked -p board-cli
(cd web && npm run test:browser)
```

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
Playwright.

## Security

The board has no authentication yet: [pairing a device](#pairing-and-callers) is built, and optional
until the board requires a credential. It speaks plain HTTP with no TLS, though [`tailscale
serve`](#over-tailscale-serve) can put https in front of it. Whoever can reach the board can read
every session's board (titles, items and answers), answer decisions, tick actions as done, send
[messages](#a-message-from-the-reading-view) into sessions, archive sessions, queue
[deployments](#deploys), give the hub your signals, call deployments off, and start or accept a
deploy hub. An answer or a tick is also typed
into a session with the hook set as a message (see
[Answers from the page](#answers-from-the-page)), which allows no more than the Control view already
does; they can also close an open decision. Titles from Claude Code (the names you give with
`/rename` and Claude Code's automatic titles) appear on the board too, read from the transcripts.
Through the Control view they can also watch the terminal of every controllable
session, host sessions included, and type into it: a host session runs what they type as you, on the
host. A process in a cage that can reach the board can do the same.

They can also end any controllable session, host sessions included, with `POST
/api/sessions/<sid>/ending` (the page's End session control): the program is asked to
terminate and then killed, and for a cage session the container is removed, without anyone being
asked anything and without any unsaved work being saved. Like every endpoint that writes, it takes
only JSON and goes through the `Host` header check, which keep web pages out and nothing else.

The routes that start, resume, pause, silence and tag sessions, and the one that sends a message
(`POST /api/sessions/<sid>/messages`), refuse a caller that shows a session
key, with 403 "this is not for a session". Until every request needs a credential, they serve a caller
that shows none, like everywhere on the port: any program on the PC, a session in a cage, a device
on a network the board listens on. So a program in a session that leaves its key out is served too.
What the routes that [pause and silence sessions](#pausing-and-silencing-a-session) add: a fixed
message can be typed into any session that can be paused, though ending one is open today already;
and, new in kind, a session can silence itself or another session, which shows in the events log and
stops that session's push notifications until you end the silence. Neither takes a word of the
message. The message route does: whatever text it is given, up to 100,000 bytes, is typed into a
session that takes typed messages, which the Control view allows already.

`POST /api/cleanup` (see [Cleaning up](#cleaning-up)) lists and removes what the board keeps for dead
sessions and its leftovers, and nothing else. It is answered over the owner's channel only; on the
port it gets 403.

They can also start sessions: `POST /api/start` starts a session on the machine the board runs on
(see [Starting a session from the page](#starting-a-session-from-the-page)), in any directory they
name, with any prompt. A host session runs as you, on the host, and a cage session in agent-cage.
Nothing asks you first. With a window, it appears on your screen; [without
one](#starting-without-a-window), which the request can ask for, nothing shows there. A tailnet
listener is included: every device in the tailnet can do it. The same holds for a [resumed
start](#starting-an-ended-session-again), which starts an ended session in its own directory, as the
board recorded it, with no prompt. Both refuse a caller that shows a session key, as above, and so
does `POST /api/sessions/<sid>/window`, which opens a window for a running session.

A session started this way can be reached by its name before it registers, when it has no `sid`:
`GET /api/start/<name>/terminal` (a WebSocket) watches and types into its terminal, and `POST
/api/start/<name>/ending` ends it; `GET /api/board` lists its name and directory. Both work only for
sessions the board server itself started and only until they register; after that they answer 409
with the `sid`, though a connection to the terminal that is already open stays open. Nothing started
from a desk terminal becomes reachable by name. Like everything on the board, they need no
authentication.

They can also give images to controllable sessions: `POST /api/sessions/<sid>/images` stores an image
in the state directory and answers its path, with no authentication either. Like every endpoint that
writes, it takes only JSON and goes through the `Host` header check. What bounds it: an image is at
most 5 MiB and must begin as a PNG, JPEG, GIF or WebP does, whatever it is called; the server chooses
the file's name, so nothing in a request becomes part of a path; and the images directory holds at
most 20 images a session host and 200 MiB, so someone who sends many can push older ones out.

With the state directory under `~/.claude`, as by default, or under a cage work root, every cage can
read all the images, whichever session they were given to. A photo sent as it is keeps its metadata,
such as the place and time it was taken; one the page had to make smaller does not. Each image taken
is recorded in the event log as `image_taken`, with the `session`, the session host's `name`, the
`file` name, the `type`, the `bytes` and, when known, the `remote` address of the requester.

They can also make the server read from any directory on the host that holds a `PHASES.json`, as far
as the user it runs as can: `POST /api/sessions/<sid>/initiative` names the directory, and the page
then shows the fields listed under [The files it reads](#the-files-it-reads). Only `PHASES.json` and
the `TASKS.json` one directory below it are opened, only those fields leave the server, and the
[limits](#the-files-it-reads) hold. A refusal also tells whether the directory exists and holds a
readable `PHASES.json`. The path is never sent to a page, though the last part of it is shown as the
name of an initiative whose file gives none. It is stored in the session's board file and goes with
it; the planning files are never written or deleted.

For [the changes of tasks and phases](#the-changes-of-tasks-and-phases) the server also reads the
repository that the planning files name, and its workspaces. So whoever can reach the board can read
the changes of a repository that a planning file on the host names, as far as the user the server
runs as can read it.

The board server starts `gh`, when it is installed, with the login of the user it runs as, and so
reaches GitHub with that user's access. It only reads: `gh pr view`, for the state, draft, review
decision and checks of a pull request, and `gh api graphql`, with a query and never a mutation, for
the checks of a commit. [Following the deploy queue](#what-it-reads-of-a-deployment) adds
`gh api --method GET` reads of pull requests, workflow runs, their jobs and approvals, and
comparisons of commits. The board holds no token of its own, and starts no program that a repository
names. So whoever can reach the board can queue a pull request of an owner of
`AGENT_BOARD_DEPLOY_OWNERS` and read the names of the workflows, jobs, steps and environments that
your login can see of it. Which pull requests `gh pr view` reads follows from the board's open `pr`
items and from the `prUrl` of the planning files that sessions name, and which commits are checked
from their `commitUrl`. So whoever can reach the board can add an item and read on the page the state and
checks of any pull request your login can see, in private repositories too, and can likewise have
the checks of a commit named in a planning file read with that login. The server's log names the
address of a pull request or commit that cannot be read, never what `gh` printed.

With [usage of Claude subscriptions](#usage-of-claude-subscriptions) on, any device that can open the
board, and any program or session on the PC, cages included, can read the aliases, percentages and
reset times, because the board has no sign-in yet. So do not make an alias something private.

Any device that can open the board, and any program or session on the PC, cages included, can also
read how much CPU and memory the PC and each running session use (see [CPU and memory of this
PC](#cpu-and-memory-of-this-pc)), now and over the last 5 minutes for the PC. The figures tell when
the PC is busy, but not with which programs.

They can see what each launched session is doing: its state, the description of its latest `Bash`
or `Agent` call or the subject of its latest task, the questions and options of its open question
dialogs and the answers they got, the tool and description of a permission prompt, and the end of
its last message. The texts among these are yours or Claude's, and can mention anything the session
works on, quoting files and command output included.

Of a session that works on an initiative they can also see the calls of each task's agents, with
their descriptions, the paths of the edited files and the command text. With
`AGENT_BOARD_TASK_ACTIVITY=off` the paths and the command text are left out.

Of such a session they can also read the changes of its tasks and phases, as they can its plan: the
names of the changed files, their line counts, the text of their diffs and the subjects of commits.
[The deny list](#the-changes-of-tasks-and-phases) keeps back the content of some files, with the
limits told there. With `AGENT_BOARD_TASK_ACTIVITY=off` no changes are read.

That comes from session events (see [What a launched session
reports](#what-a-launched-session-reports)), posted to `POST /api/sessions/<sid>/events`. An event
holds only the session's name, the hook event's name and time and, where they apply:

- the subagent's id, the tool's name, whether a prompt is the report of a background task, whether a
  background task still runs and how many, how the session started and why a turn was interrupted;
- of a turn that stopped on an error of the API, the fixed name of the error's kind, such as
  `rate_limit`, and never its details or its message;
- of each tool call its id, how long it took, whether it was interrupted, the id of an agent it
  launched with whether that one runs on or is done, and the mark that it entered a jj workspace;
- the jj workspaces a call names in its paths or its command, at most 8 of them, each with whether
  the call enters it, edits in it or only names it;
- the path of a file that a call edits or writes, within its jj workspace; of a file outside of one
  only that it is outside;
- the text of a `Bash` command, as one line of at most 500 characters, with a mark when it was cut;
- of a finished batch of calls, for each of at most its last 100 calls the tool's name, the call's
  id, its description, jj workspaces, file and command as above, and whether you refused it, the
  permission rules denied it or the tool failed;
- the mark that the hook could not read its input to the end, and then nothing else;
- the description of a `Bash` or `Agent` call, also when it asks for permission, or the subject of a
  created task, as one line of at most 200 characters;
- of a question dialog, at most 8 questions (1000 characters each) with at most 8 options each (a
  label of one line and a description of at most 500 characters), and, once answered, the answers
  (500 characters each);
- when the main session's turn ends with no background task running, the end of its last message (at
  most 5 lines and 400 characters);
- the address of a pull request (its URL, repository and number) that a `gh pr create` call, or a
  call of a command in `AGENT_BOARD_PR_COMMANDS`, opened or found open;
- of a submitted prompt, only the delivery marks in it.

The rest of a prompt, the content of a file before or after an edit, the path of a file that is only
read, the pattern of a search, any other input of a call beyond what is listed here, the rest of a
tool's output, the text of a plan and any other part of Claude's messages are never sent.

A timeline file for each session, in the private directory, holds the calls of each of its agents
with their descriptions, paths and command text, which are shown on a task's sheet. With
`AGENT_BOARD_TASK_ACTIVITY=off` the hook sends the same, but the server drops the paths and the
command text on arrival and keeps no timeline file.

The questions, options, answers, the prompt's tool and description, the end of the message and the
subject are kept in the server's memory only, and so is the turn. None of
those texts, and no description, path or command text of a call, is stored in a board file or
written to a log; with [push
notifications](#push-notifications) on, what a blocked session asks is also sent, encrypted, to the
push services of the subscribed devices. The board file stores the
derived state (the state, its reason, when it began and when the turn started, and the open dialogs
without their text: whose each is, its kind, when it opened and what matches its end) and, from the
address of a pull request, its `pr` item. The event log records each event taken as a `session_event` with
the `session`, the `hook_event` and, when there is one, the `tool`, but not those that tell only what
an agent does and change nothing of the session's state. The line of `agent-board
finished`, posted to `POST /api/sessions/<sid>/finished`, is stored in the board file too, and anyone
who can reach the board can post one. These entries are frequent, so
the log moves to `events.jsonl.1` sooner and reaches less far back. An event is accepted
only for a session that is linked, under the name in its link, and with no authentication, like
everything else: whoever can reach the board can post one and change what is shown.

Who can reach it:

- Every process on this machine, including every agent in a cage, because cages share the host's
  network and reach loopback.
- Once you set `AGENT_BOARD_LISTEN_ADDRESSES`, everyone on the networks those addresses belong to.
  Plain HTTP also means that others on the same network can read the traffic.

The limits of the kinds of caller, as they are now:

- Every program of yours on this PC, sessions included, can use the owner's channel, as the user id
  cannot tell them apart.
- A cage started the default way has neither the runtime directory nor the private directory.
- A cage that you start by hand with `--mount-cwd` from the private directory, or from a directory
  above it, gets the list of paired devices. That is your choice to make.
- The owner's `push` commands and `POST /api/shutdown` still answer on the port.
- A registration without a session key is not checked.
- The routes that start, resume, pause, silence and tag sessions, and the one that sends a message,
  refuse a session key, but serve a caller that shows no credential, so a program in a session that
  leaves its key out is served.

By default the board listens on `127.0.0.1` only; listening on a LAN is off until you configure it.
Never put secrets, tokens or passwords on the board, and listen only on networks you trust.

Can the internet reach it? Not by default. The board listens only on loopback and the addresses you
configure. It never asks the router for a port mapping (UPnP, NAT-PMP or any other), and it makes no
outbound connection to announce itself. With [push notifications](#push-notifications) on, it does
connect to Apple's or Google's push service to send them, and a subscribed device gets them even
where it cannot reach the board; see [Who can subscribe and manage](#who-can-subscribe-and-manage).
A board on a private address behind a router is reachable from the internet only if the router forwards its port to it, which the board neither does nor can
see, or if `AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES` is set and the machine has a public address. Public
addresses are refused otherwise; see [Address classes and the public-address
refusal](#address-classes-and-the-public-address-refusal). A board that was listening on a public
address, or was reached on one through `0.0.0.0` or `::`, is no longer served there until you set
`AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES=1`.

The refusal does not make a wildcard safe on a cafe, hotel or office network, where your address is
private too. List specific addresses there.

If you listen on a tailnet address (see [Reaching the board over
Tailscale](#reaching-the-board-over-tailscale)) or use
[`tailscale serve`](#over-tailscale-serve), every device and user in the tailnet can read and
drive every session, from outside your local network. Tailnet membership is then the only barrier.

The `Host` header check and the requirement that requests carry JSON only keep web pages in a
browser from driving the board. They do not protect it from local programs, and they do not protect
it from other machines that can reach a listen address: those can send any `Host` header and any
JSON they like.

The JSON-only rule cannot protect a WebSocket, because a page on another site may open one to the
board without the browser asking first. The terminal WebSocket (`GET /api/sessions/<sid>/terminal`,
and `GET /api/start/<name>/terminal` for a starting session) therefore checks the `Origin` header,
which the browser sets to the page that opens it, and refuses with 403 unless it is `http://`
followed by a name or address the `Host` header check accepts, with the port (none means port 80),
or `https://` followed by a name of `AGENT_BOARD_HOST_NAMES` that is not an IP address or
`localhost`, with the board's port or none. Any other `https` origin, a request with no `Origin`
header at all and the origin `null` are refused. This keeps web pages out; like the other
checks, it does not stop a program that sends any `Origin` it likes.

Typed delivery is recorded in the event log too, as `typed_sent`, `typed_failed`, `sent_again`,
`closed_by_user`, `report_read` (you pressed "Got it" on a report) and `confirmed` (with `seen` set
to `typed`, or to `null` when a write ended an input that was never typed), each with the session,
the item and the number of the input, never the message. For a pause or resume message, `typed_sent`
and `typed_failed` hold the session and `input` (`pause` or `resume`) instead.

A [message from the reading view](#a-message-from-the-reading-view) is recorded as `message_requested`, with
`session`, `from` (`a page`) and `outcome`: `accepted`, with `message`, its id, or `refused`, with
`error` and `status`, for 409 only. Its `typed_sent`, `typed_failed` and `confirmed` hold the session
and `message`. None of these holds the text.

A [pause and a silence](#pausing-and-silencing-a-session) are recorded as four events of the
requests, each with `from` (`a page`) and `outcome`:

- `pause_requested` (with `session` and `force`) and `resume_requested` (with `session`): the
  `outcome` is `asked`, `held`, `unchanged`, `pause_ended` (Resume ended a pause of which the session
  was never told) or `refused` (with `error` and `status`, for 409 and 503);
- `pause_all_requested` (with `force`, and with `tag`, the word of the session tag, where only its
  sessions were to be paused): the `outcome` is `accepted`, and `asked`, `held`, `notReached` and
  `notSaved` are lists of session ids. `notSaved` has those of `notReached` whose pause could not be
  saved;
- `silence_changed` (with `session`): the `outcome` is `silenced` or `ended`. A request that changes
  nothing is not recorded.

A change of a [session tag](#the-session-tag) is recorded as `tag_changed`, with `session`, `from`
(`a page`) and `tag`, the word or `null`. A request that changes nothing is not recorded.

What happens to a pause afterwards is recorded as `pause_confirmed` (the session has the message),
`paused` and `pause_ended`, each with the `session`.

Messages and key input from the Control view are recorded in `events.jsonl` in the state directory
(the log moves to `events.jsonl.1` when it grows past 4 MiB). A `message` event holds the
session, the session host's name, the time, the remote address of the page, the `connection` and the
message text; a `key_input` event holds the same without text, and is recorded when a page types,
at most once a minute for each page connection. Input that holds only focus reports and mouse
reports is not typing and records nothing. The `connection` is a number the board server gives each
connection of a page, from opening to end; a page that reconnects gets a new one, so the events of
one connection can be told apart from another's. The events of a connection opened by name hold the
session host's name and no session. Raw keystrokes are never recorded, so a password typed in the
terminal is not in the log, but a password in a message is. The state directory is readable from
every cage, so anything in a message is readable there too; do not send secrets in messages.

Every request to end a session that reached a session with a board is recorded too, as an
`end_requested` event, with the session, the session host's name (not for a refused request), the
remote address of the requester when known, and the `outcome`: `ended` (the program ended when
asked to, or was already ending), `killed` (the forced stage was needed), `gone` (the session was
already gone), `failed` (with the reason in `error`), `refused` (with the refusal in `error` and
`status` 409: the session is not controllable, or has ended), `pause_ended` (the session did not
run, and only its pause was ended; no session host's name) or `failed_resume_forgotten` (the session
did not run and had no pause, and only its failed resumed start was forgotten; the session host's
name only where that start got as far as having one). A request that joined an ending
already under way has `joined` set to `true`, and is recorded when that ending finishes, with the
same outcome. A request to end a starting session by its name is recorded the same way, with the
session host's name and no session, a refused one included (`status` 409: it has registered); a name
that is neither is not recorded. A request still being ended when the service restarts is not
recorded. A failure is also written to the server's log.

Every registration report (see [Linking to the board](#linking-to-the-board)) is recorded as a
`registration` event, written after the answer is decided; a failure to write it changes nothing.
It holds the `session` that reported, the `pid` it reported and, when a session host matched, its
`name`, `location` and `program_pid`. The `outcome` is `linked` (with `released`: each `session` that
lost the link and what became of its `board`, `deleted` or `kept`), `nested_run` (the answer was
"not controllable"), `no_session_host` (with `link_removed`: whether a link was removed),
`superseded` or `refused` (with `reason`: `not_its_terminal`, `linked_elsewhere` or
`key_not_checked`). A repeated report also has `again: true`; [Linking to the
board](#linking-to-the-board) says what it and `superseded` mean. The working directory is never
recorded.

A pairing and a revocation are recorded as `device_paired` and `device_revoked` events, each with the
`device`'s name.

Every session started from the page is recorded as a `session_started` event, once the session is up
(a warning about the window included): the session host's `name`, the `location` (`host` or `cage`),
the `directory`, the cage `mode` (cages only), the first `prompt` (only when one was given, and in
full, so do not put secrets into a prompt) and the `remote` address of the requester when known. A
start that failed is not recorded there; it is written to the server's log.

A [resumed start](#starting-an-ended-session-again) that worked is recorded as a `session_resumed`
event instead: the `session`, the session host's `name`, the `location`, the cage `mode` (cages
only), `from` (`a page`) and the `remote` address of the requester when known. It holds no directory
and no prompt, and one that failed is not recorded there.

A window opened for a running session from the page is recorded as a `session_window_opened` event.
