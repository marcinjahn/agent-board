# agent-board

[![CI](https://github.com/marcinjahn/agent-board/actions/workflows/ci.yml/badge.svg)](https://github.com/marcinjahn/agent-board/actions/workflows/ci.yml)

agent-board is a live web page that shows what each of your Claude Code sessions is doing and what
it needs from you: decisions to make, things only you can do, pull requests to merge. One local
server holds the boards of all sessions, and sessions read and write them through the `agent-board`
command. It works with Claude Code only.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/board-dark.png">
  <img alt="The board, with the sessions list and one session's inbox" src="docs/images/board-light.png">
</picture>

## Limits

- **The board does not require a sign-in yet.** Whoever can reach it can read every session, type
  into its terminal, which for a host session means running commands as you, and end it. You can
  pair a device, but one that is not paired is still served. The board speaks plain HTTP. Let it
  listen only on a network where you trust every device.
- By default it listens on `127.0.0.1` only.
- It runs on Linux and works with Claude Code only.

[Security](docs/security.md) says what leaves a session, what the board keeps and who can do what.

## What it needs

- Linux with systemd user services, and `setsid`.
- Claude Code.
- A Rust toolchain through `rustup`.
- Node 22.12 or later with npm. The build fetches packages from the npm registry, and Cargo fetches
  crates.

Optional:

- [agent-cage](https://github.com/marcinjahn/agent-cage), to run sessions in a cage. A cage session
  needs `claude-cage` on the `PATH` of the board server itself.
- [umbriel](https://github.com/noctalia-dev/umbriel), to place the windows of sessions started from
  the page.
- Tailscale, to reach the board from outside your network.
- `git` 2.45 or later, to show the changes of tasks and phases, and `gh`, to follow pull requests.

## Install

```sh
git clone https://github.com/marcinjahn/agent-board ~/code/agent-board
~/code/agent-board/scripts/build
~/code/agent-board/.bin/agent-board install
```

Run `install` on the host, never inside a cage. It installs and starts `agent-board.service`, and the
board is then at `http://127.0.0.1:7433/`. Put `~/code/agent-board/bin` on your `PATH` to call
`agent-board` from your shell. See [Installing, updating and cleaning up](docs/updating.md).

## What you do with it

**Launch a session.** `agent-board launch` starts Claude Code in your terminal, in a cage, which
needs [agent-cage](https://github.com/marcinjahn/agent-cage), and `agent-board launch --host` starts
it on the host. Close the terminal and the session goes on: `agent-board list` shows it and
`agent-board attach <NAME>` shows it again. The session reports its own state to the board. See
[Sessions and the launcher](docs/sessions.md).

**Read and answer.** Each session has an inbox of items and reports. Choose an option or tick an
action, and the answer is typed into the session. See [Items and answers](docs/items.md).

**Control it from the page.** The Control view shows a launched session's terminal. Type into it,
send a message, pause or end the session. See [The Control view](docs/control-view.md).

![The Control view of a session](docs/images/control-view.png)

**Open it on a phone.** Add your LAN or Tailscale address to the settings, then scan the QR code of
"Open on phone". `agent-board pair` pairs a device. See
[Phone, network and pairing](docs/phone-and-network.md).

<img alt="The board on a phone" src="docs/images/phone.png" width="300">

**Start a session from the page.** "New session" takes a directory, a place to run and a first
prompt. There is no deploy owner until you set one, and the only default cage work root is `~/code`.
See [Starting a session from the page](docs/starting-sessions.md).

## How it works

One server, a single binary with the page inside, keeps each session's board in
`~/.claude/agent-board` and serves it on port 7433. The launcher gives each session a set of Claude
Code hooks that report what it is doing. A session host holds each launched session's terminal, so
that terminals and the page can join and leave it. Sessions write items through the `agent-board`
command, and the server types your answers back.

The `/deploy-hub` and `/deploy-watch` skills that the deploys mention are the author's own and not
published: everything about them is skipped when they are absent.

## Reference

- [Sessions and the launcher](docs/sessions.md)
- [The Control view](docs/control-view.md)
- [Starting a session from the page](docs/starting-sessions.md)
- [Items and answers](docs/items.md)
- [Initiatives](docs/initiatives.md), with [the plan of an initiative](docs/initiative-plan.md)
- [Deploys](docs/deploys.md)
- [Phone, network and pairing](docs/phone-and-network.md)
- [Notifications and push](docs/notifications.md)
- [Images](docs/images.md)
- [Usage and this PC](docs/usage.md)
- [The Noctalia bar plugin](docs/noctalia.md)
- [Settings](docs/settings.md)
- [Installing, updating and cleaning up](docs/updating.md)
- [Security](docs/security.md)
- [Developing and tests](docs/developing.md), [custom views](docs/custom-views.md) and
  [internals](docs/internals.md)

## Contributing

[Developing and tests](docs/developing.md) says how to build and check a change. A commit subject is
`type(scope): text`, at most 72 characters with no full stop, and the scope may be left out. The
types are `feat`, `fix`, `docs`, `refactor`, `perf`, `test`, `build`, `ci`, `chore` and `revert`; the
scopes are `page`, `server`, `cli`, `core`, `session-host`, `install`, `views`, `docs`, `ci`, `deps`,
`desktop` and `bar`. Merge commits are not checked.

## Licence

[MIT](LICENSE). What the board ships of others is listed in [THIRD-PARTY.md](THIRD-PARTY.md).
