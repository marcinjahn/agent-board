# Claude Code board

The session board is a live page that shows what you owe each Claude Code session: pull requests to
merge, decisions to make, things only you can do. One local server holds the boards of all sessions,
and agents read and write them through the `session-board` command (called `sb` in `SKILL.md`).
This repository is the `board` skill, and also the server and the tools that build and install it.

## Repository layout

- `SKILL.md`: the `board` skill, which tells agents how to use the board.
- `board.html`: the page the server serves.
- `deploy-hub.user.js`: the userscript that adds a "Send to deploy-hub" button to GitHub pull requests.
- `icons/`: the favicon in plain and badged form as SVG, and the rasters generated from it by
  `icons/render-rasters` (the ICO that browsers request unasked, and the phone home-screen icon).
- `bin/session-board`: a shim that runs `.bin/session-board`, the CLI that agents and hooks call; on
  the host it starts the board service when it is needed and not running.
- `crates/`: the Cargo workspace that builds the `session-board` binary: `board-core` (the board's
  model and storage), `board-server` (the HTTP server) and `board-cli` (the executable: it builds
  the one `session-board` binary, with every `sb` subcommand as well as `serve` and `install`).
- `scripts/build`: builds the binary and places it at `.bin/session-board`.
- `scripts/bootstrap-manifest`: prints the checksums of the first commit's files, which `install`
  compares the skill directory against.
- `tests/support.py`: the Python fixture that `deploy-watch`'s tests load to run a real board; it
  starts the board with `bin/session-board serve`. Every board test is in Rust.
- `rust-toolchain.toml`, `Cargo.toml`, `Cargo.lock`, `clippy.toml`, `deny.toml`: the Rust toolchain
  and workspace configuration.

## Prerequisites

On the host:

- `rustup`, which installs the pinned toolchain from `rust-toolchain.toml` on the first build.
- `tmux`, which `install` checks for and later features use.
- systemd with user services (`systemctl --user`), which runs the board server; `install` checks it.
- `setsid`, which the board uses to start lifelines detached.
- `curl`, `jq` and `flock`, needed only to roll back to the Python and bash board.
- `jj`, for the update procedure below.
- Python 3, only for the tests of skills that use the Python fixture (`deploy-watch`).

## Building

```sh
scripts/build
```

This builds a static (musl) release binary with the pinned toolchain and places it atomically at
`.bin/session-board` in the checkout the script lives in. `bin/session-board` runs that file, and the
page and the userscript are embedded in it, so rebuild after changing either.

To build the sources of one checkout and place the binary into another, for example from a separate
workspace into the default checkout, pass `--into`:

```sh
scripts/build --into ~/code-private/claude-code-board
```

Replacing the binary never restarts anything. The running service keeps running the old binary until
it is restarted: `install` restarts it, or run `systemctl --user restart session-board.service`.

## Installing

The board runs from `~/code-private/claude-code-board`. Run this once on the host, never inside an
agent cage, where it refuses to run:

```sh
~/code-private/claude-code-board/.bin/session-board install
```

Before anything changes it checks that `tmux` (`tmux -V`) and systemd user services
(`systemctl --user show-environment`) are available; if either is missing, it stops there. Then it
does the following:

1. Checks that `~/.claude/skills/board` is still the unmodified copy of the first version of the
   skill. If it is not, it stops and lists the files that differ.
2. Moves `~/.claude/skills/board` to `~/.claude/board-skill-backup-<UTC timestamp>`, printing that
   path, and replaces it with a symlink to the checkout.
3. Points the `relink` and `ended` hooks in `~/.claude/settings.json` at the checkout's
   `bin/session-board`.
4. Updates the board's command path in `~/.claude/skills/deploy-hub/SKILL.md`.
5. Points the `deploy-watch` skill's test support (`~/.claude/skills/deploy-watch/tests/support.py`)
   at the checkout's `tests/support.py`, the Python fixture, by its absolute path.
6. Writes the unit `~/.config/systemd/user/session-board.service` (under `$XDG_CONFIG_HOME` when it
   is set) and creates the environment file `~/.config/session-board/session-board.env` when there
   is none, with every setting commented out (see "Opening the board on a phone"). An existing
   environment file is never overwritten.
7. Reloads systemd, enables the unit, and stops a board server that the unit does not run, waiting
   until it no longer answers and its state directory is free.
8. Restarts the unit and waits until the board answers.

It is safe to run again, and every later run restarts the unit, which is how a new build goes live.
The board then runs as `session-board.service` on the same port (7433) and with the same state
directory (`~/.claude/session-board`).

### The board service

- Status: `systemctl --user status session-board.service`.
- Logs: `journalctl --user -u session-board.service`.
- Settings go into the environment file `~/.config/session-board/session-board.env`; then run
  `systemctl --user restart session-board.service`.
- The service restarts by itself after a crash and after `POST /api/shutdown`.
- On the host, `sb start` and `sb stop` map onto the service, and an `sb` command starts it when the
  server does not answer. Inside a cage `sb` only talks to the server: `sb stop` refuses there, and
  the other commands fail with a message naming the service when the server does not answer.
- `SESSION_BOARD_SERVICE` names the service explicitly. A process with its own `SESSION_BOARD_STATE`
  or `SESSION_BOARD_PORT` and no `SESSION_BOARD_SERVICE` never runs `systemctl`; run `sb serve` for
  such a board, which runs a server in the foreground.

### Opening the board on a phone

By default the board listens on `127.0.0.1` only. To open it from a phone on your LAN, add the
settings to the environment file `~/.config/session-board/session-board.env`, for example:

```sh
SESSION_BOARD_LISTEN_ADDRESSES=192.168.1.20
SESSION_BOARD_HOST_NAMES=laptop.local
```

- `SESSION_BOARD_LISTEN_ADDRESSES`: extra IP addresses (IPv4 or IPv6) to listen on, separated by
  commas or spaces. Every listener uses the board's port (7433). An entry that is not an IP address
  stops the server with a configuration error naming the variable.
- `SESSION_BOARD_HOST_NAMES`: extra names the board may be opened under, for example a `.local` name
  or one your router provides. Letters, digits, `-` and `.` only.

Then run `systemctl --user restart session-board.service` and open `http://192.168.1.20:7433/` on the
phone. If the host runs a firewall, it may need to allow the port.

To see the result, check the journal (`journalctl --user -u session-board.service`), which shows
`listening on http://<address>:7433/` for each address that is up. The board page also shows a
"Reachable at ..." line at its foot, with each address and whether it is listening yet.
`GET /api/addresses` returns the same as JSON. Each entry has a `class` (`private`, `tailnet` or
`public`), and the top level has `publicAddressesAllowed` and `wildcardConfigured`; the other fields
are unchanged.

An address that is not on this machine yet, for example before the network is up after login or on
another network, is retried every 2 seconds, and the journal says `cannot listen on <address>:7433
yet: <reason>; trying again every 2 s`. It never stops the board from serving on loopback.

To listen on every interface, write `0.0.0.0` (all IPv4 interfaces, loopback included) or `::` (all
IPv6 interfaces) explicitly; the board never does it on its own. The `Host` header check accepts
`127.0.0.1`, `localhost`, each configured listen address and each host name, always with the port.
It does not accept `0.0.0.0` or `::` as a name, so with them you must list the address the phone
uses: under `0.0.0.0`, its IPv4 address in either `SESSION_BOARD_LISTEN_ADDRESSES` or
`SESSION_BOARD_HOST_NAMES`; under `::`, its IPv6 address in `SESSION_BOARD_LISTEN_ADDRESSES`, because
host names accept no `:`. An address listed next to `0.0.0.0` or `::` is served through that socket
and gets no socket of its own. An IP address given in `SESSION_BOARD_HOST_NAMES` is classified like
a listen address (see below); a public one gets no link on the page.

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

- A public address listed in `SESSION_BOARD_LISTEN_ADDRESSES` is not bound. The page and
  `GET /api/addresses` show it as "not served, public address".
- Under `0.0.0.0` or `::`, a connection that arrived on a public address is closed before any request
  is read, for every route including the page.
- The server logs a warning for each.

Many networks give the machine globally routable IPv6 addresses, and `::` would otherwise put the
board on them; the refusal covers that.

`SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES` lifts the refusal. `1`, `true` or `yes` lift it; `0`, `false`,
`no` or no value keep it; any other value stops the server with a configuration error. Nothing else
lifts it. Even then, a public address never gets a link on the page. While it is lifted, the page
shows a warning, and it shows another whenever `0.0.0.0` or `::` is configured ("listens on every
network this machine joins").

The refusal does not protect you on an untrusted network. A laptop on a cafe, hotel or office network
gets a private address there too, so a wildcard exposes the board, with no authentication, to
everyone on that network. List the specific addresses you need instead of `0.0.0.0` or `::`.

If you listened on a public address, or reached the board on one through a wildcard, the board no
longer serves it there until you set `SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES=1`. Boards on loopback and
private addresses are not affected.

### Reaching the board over Tailscale

Tailnet addresses are private, and the board never refuses them; that is fixed, not a setting. To
reach the board from a device in your tailnet:

1. Find the machine's Tailscale address: `tailscale ip -4`, a `100.x.y.z` address.
2. Add it to `SESSION_BOARD_LISTEN_ADDRESSES` in the environment file, for example
   `SESSION_BOARD_LISTEN_ADDRESSES=192.168.1.20,100.101.102.103`.
3. Run `systemctl --user restart session-board.service`, and open `http://100.101.102.103:7433/`.

Nothing adds the address automatically, and the board does not detect or call Tailscale. If Tailscale
starts after the board, the address shows as "not listening yet" and is served once it can be bound;
the board retries every 2 seconds.

Listening on a tailnet address makes the board reachable from outside your local network, from
wherever a device of the tailnet is. There is still no authentication, so tailnet membership is the
only barrier: every device and user in the tailnet, and anyone the tailnet or this machine is shared
with, can read and drive every session.

The range `100.64.0.0/10` is not only Tailscale's. Other services use it too, for example Cloudflare
WARP, or a provider's carrier-grade NAT that hands out such an address directly. The board cannot
tell them apart from the number and does not try, so an address in that range is served whoever it
belongs to, when you list it or when a wildcard is configured. With explicit listen addresses only
the listed one is served, which is the setup to use.

### Browser notifications

The board page can raise a browser notification when an item starts needing you: an open action or
decision that is not handed back, in a live session. They are off until you switch them on with the
control at the foot of the page, which is when the browser asks for permission. The choice is
remembered in that browser. Switching off stops them without changing the browser's permission.

- Items already waiting when the page loads do not notify. Each item notifies once, and again if it
  is done and later opened again. Several items of one session arriving together give one
  notification with their number.
- Nothing is notified while a board tab is visible, in any window. With several board tabs open,
  each item notifies once. Clicking a notification brings up the board on that session. There is no
  sound.
- They need a secure origin: they work at `http://127.0.0.1:7433/` or `http://localhost:7433/` on the
  computer that runs the board, not on a phone or over the LAN, where the control says why. The two
  loopback names are separate origins to the browser, so a board open under both can notify once
  from each.
- They come only from an open board tab, with no service worker or push, and are independent of the
  desktop reminders.

## Updating

Build the new version before moving the default checkout to it, so the binary is already in place
when the checkout changes. On the host:

```sh
cd ~/code-private/claude-code-board
jj git fetch
jj workspace add --name board-build -r main@origin ~/code-private/claude-code-board-build
~/code-private/claude-code-board-build/scripts/build --into ~/code-private/claude-code-board
jj new main@origin
~/code-private/claude-code-board/.bin/session-board install
jj workspace forget board-build
rm -rf ~/code-private/claude-code-board-build
```

`install` restarts the service, which runs the new build; watchers reconnect by themselves.

## First adoption from the Python board

The first commit of this repository, `1c536224a332f317406fdcafb3bbcab0ec340701`, is the skill as it
was before the Rust server. It has no ignore rule for `.bin/` and `target/`, and jj tracks every new
file, so a binary placed into a checkout that is still on that commit would be recorded in its
working-copy change, and deleted again when you move the workspace. The first adoption therefore
moves first and builds second. Nothing runs from the checkout yet, because the skill directory is
still a plain copy.

```sh
cd ~/code-private/claude-code-board
jj git fetch
jj new main@origin
scripts/build
.bin/session-board install
```

Every update after that uses the procedure above.

## Rolling back to Python

To go back to the Python server:

```sh
cd ~/code-private/claude-code-board
mv .bin .bin-rollback
rm -rf target
.bin-rollback/session-board stop
rm -rf .bin-rollback
jj new 1c536224a332f317406fdcafb3bbcab0ec340701
```

`.bin/` is moved aside, not deleted, so that the binary, which the shims can no longer reach, can still
stop the server it runs. With `.bin/` out of the way, a watcher that loses the server cannot restart the
Rust one through `bin/board-server`. `.bin-rollback/` and `target/` are removed before the workspace
moves, because the first commit has no ignore rule for them. The hook and skill-text paths that
`install` wrote exist in both versions, and the next `bin/session-board` command starts the Python
server on the state directory the Rust server used.

To go all the way back to the original setup:

1. Remove the symlink `~/.claude/skills/board`.
2. Move the backup directory `install` printed, `~/.claude/board-skill-backup-<UTC timestamp>`, to
   `~/.claude/skills/board`.
3. In `~/.claude/settings.json`, set the `relink` and `ended` hook commands back to
   `~/.claude/skills/board/bin/session-board relink` and `... ended`.
4. In `~/.claude/skills/deploy-hub/SKILL.md`, change the board's command path back to
   `~/.claude/skills/board/bin/session-board`.

This works as long as the Rust server writes nothing to the state directory that the Python server
does not understand.

## Running the tests

```sh
cargo nextest run --workspace
```

Every test runs its own server on a free port with a temporary state directory and home, so none
touches a running board. No test runs the real `systemctl`; they use a stand-in service named
`board-test.service`.

## Security

The board has no authentication and speaks plain HTTP, with no TLS, pairing or token. That is a
decision, not an omission. Whoever can reach the board can read every session's board (titles,
goals, items and answers), answer decisions, tick actions as done, archive sessions, and request
deployments through the deploy hub.

Who can reach it:

- Every process on this machine, including every agent in a cage, because cages share the host's
  network and reach loopback.
- Once you set `SESSION_BOARD_LISTEN_ADDRESSES`, everyone on the networks those addresses belong to.
  Plain HTTP also means that others on the same network can read the traffic.

By default the board listens on `127.0.0.1` only; listening on a LAN is off until you configure it.
Never put secrets, tokens or passwords on the board, and listen only on networks you trust.

Can the internet reach it? Not by default. The board listens only on loopback and the addresses you
configure. It never asks the router for a port mapping (UPnP, NAT-PMP or any other), and it makes no
outbound connection to announce itself. A board on a private address behind a router is reachable
from the internet only if the router forwards its port to it, which the board neither does nor can
see, or if `SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES` is set and the machine has a public address. Public
addresses are refused otherwise; see [Address classes and the public-address
refusal](#address-classes-and-the-public-address-refusal). A board that was listening on a public
address, or was reached on one through `0.0.0.0` or `::`, is no longer served there until you set
`SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES=1`.

The refusal does not make a wildcard safe on a cafe, hotel or office network, where your address is
private too. List specific addresses there.

If you listen on a tailnet address (see [Reaching the board over
Tailscale](#reaching-the-board-over-tailscale)), every device and user in the tailnet can read and
drive every session, from outside your local network. Tailnet membership is then the only barrier.

The `Host` header check and the requirement that requests carry JSON only keep web pages in a
browser from driving the board. They do not protect it from local programs, and they do not protect
it from other machines that can reach a listen address: those can send any `Host` header and any
JSON they like.
