# agent-board for Noctalia

A bar widget that shows how many items on agent-board wait for you. A press on it opens a panel with
the live sessions and the number of waiting items in each; a press on a session, or on "Open the
board", opens the board in the browser. A right press on the mark opens the board at once.

Where agent-board reads the usage of your Claude subscriptions, the bar also holds the used shares of
the 5-hour and weekly limits of an active one, as `35% (5h)/70% (7d)`, dimmed where none is active,
and the panel lists every subscription. Nothing stands on the bar where the board cannot tell which
one to show. The widget shows nothing of the CPU or memory of the computer. The figures have not been
tried on a real bar.

The widget only reads. It runs `agent-board waiting --json` on an interval, keeps no credential and
writes nothing.

## Install and remove

`agent-board noctalia install` puts these files in place, and `agent-board noctalia uninstall`
removes them. Then enable the plugin in Noctalia's settings and add its widget to a bar. Run the
install command again after an update of agent-board.

It needs Noctalia 5.4 or newer, and `xdg-open` to open the browser.

## Settings

Of the plugin:

- **Seconds between readings**: 2 to 60, by default 5.
- **Path of the agent-board command**: empty by default, which means the program that installed the
  widget.

Of the widget on a bar:

- **Hide at zero**: hides the mark while nothing waits for you; off by default. The mark still shows
  when agent-board cannot be reached, and figures of a subscription stay where there are some.
- **Usage on the bar**: both limits with their names (the default), both limits short (`35%/70%`),
  or hidden.
- **Color of the count**: the theme's color, which is the `primary` role of its palette, or the bar's
  color, that of its text; the theme's by default. The mark takes the color of the bar's icons, so
  the two differ where you gave the icons a color of their own.
