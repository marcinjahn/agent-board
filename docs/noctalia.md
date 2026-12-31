# On the Noctalia bar

A plugin for Noctalia, a desktop shell, shows on its bar how many
things of the board's sessions wait for you; [the deploys](deploys.md) are not counted there. It needs Noctalia 5.4 or newer, and `xdg-open` to open the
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

Where the board reads the [usage of Claude subscriptions](usage.md#usage-of-claude-subscriptions), the bar
also holds the figures of one of them, after the mark and the number: `35% (5h)/70% (7d)`, the used
shares of the 5-hour and of the weekly limit, in the color of the bar's text. On a vertical bar the
two figures stand one under the other, without the names. An unknown share reads `–`. The tooltip
goes on with the account's name, when its limits reset and what is known of its use.

- The account is an **active** one, in the sense of [What the board tells](usage.md#what-the-board-tells):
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

## Installing and removing it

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

## For another bar or a script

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
[usage of Claude subscriptions](usage.md#usage-of-claude-subscriptions). It holds what the board last read,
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
