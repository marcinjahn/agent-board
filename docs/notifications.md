# Notifications and push

## Browser notifications

The board page can raise a browser notification about a live session that is not archived, for six
things:

- an item starts needing you: an open action or decision that is not handed back. "Decision to
  make" or "Action to take", with the item's title. Of several, "3 decisions to make", "3 actions to
  take", or "3 items need you" when they are of both kinds;
- a session is blocked in the terminal: a dialog is open there (see [Dialogs on the
  board](sessions.md#dialogs-on-the-board)). One notification for one dialog: "Question to answer" with the
  first question, "Plan to approve", or "Permission to give" with the tool and what it wants to run,
  or "Blocked in the terminal" when the board does not know what it asks. A click opens the session's
  Control view when it has one;
- a turn stops on an error of the API: "Stopped on an error", with [the kind of
  error](sessions.md#the-states) where it is known;
- a turn ends: "Turn ended". Not for a turn you interrupted, one that stopped on an error or a
  session that has just started;
- a session writes a [report](items.md#reports): "Report to read" with the report's title, or "3 reports to
  read", never a report's text;
- a [paused](control-view.md#pausing-and-silencing-a-session) session works again for two unbroken minutes: "Paused,
  but working again", once in a pause.

The heading of a notification is what it is for, one of the quoted words above. Its text names the
session, followed where there is more to say by a colon and the item's title, the question, what
would run or the kind of error. A silenced session raises none of these, and neither an ended turn
nor a stop on an error is told of while a session has a pause.

[The deploys](deploys.md) raise one too, apart from any session, for each thing that calls for you
there: "Deploy waits for your signal", "Deploy failed", "Deploy needs you", "Deploy needs a hub" or,
where something on GitHub asks for one, "Needs a hub: ready to merge" (or "a gate waits", "a run
failed"), "This hub does not read notes" when a deployment has a note that the hub does not read,
and "A session says it is the deploy hub". Its text names the repository and the number of the pull
request, or for a session that says it is the hub reads "Deploys".

Blocked sessions, ended turns and stops on an error need the [hook
set](sessions.md#what-a-launched-session-reports). There are three switches under "Notifications on this device"
in the board's settings, which the Settings button opens (see [On a desk and on a
phone](control-view.md#on-a-desk-and-on-a-phone)): "Something needs you" for items, blocked sessions, stops on an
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
  serve](phone-and-network.md#over-tailscale-serve)), not over plain HTTP from elsewhere, where the control says why.
  Many phone browsers do not raise them even over https; a phone gets [push
  notifications](#notifications-on-a-phone) instead. Each address is a separate origin to the
  browser, so a board open under two can notify once from each.
- They come only from an open board tab; the board's service worker takes no part in them. [Push
  notifications](#push-notifications) are separate: the server sends them, with or without a tab.

## Push notifications

The board's server can send Web Push notifications to subscribed devices, a phone for example, while
nobody uses the PC. It is off until you set `AGENT_BOARD_PUSH_NOTIFICATIONS=1` (see [The board
service](updating.md#the-board-service)) and restart the board. A device subscribes with the switches in the
board's settings.

A device can subscribe only with the board open at the https address of
`AGENT_BOARD_HTTPS_ADDRESS`, or under a name of `AGENT_BOARD_HOST_NAMES` on port 443 or the board's
port (see [Over tailscale
serve](phone-and-network.md#over-tailscale-serve)), and only with a subscription at Apple's (`web.push.apple.com`) or
Google's (`fcm.googleapis.com`) push service. No setting adds another. Sending needs a processor with
the AES, AVX2, ADX and BMI2 instructions and their like, which the TLS library `graviola` uses; on
one without them nothing is sent, and `agent-board push status` names a missing one.

### Notifications on a phone

On the PC, switch push notifications on, and serve the board over https with [tailscale
serve](phone-and-network.md#over-tailscale-serve), with the address in `AGENT_BOARD_HTTPS_ADDRESS`, for example
`https://mypc.tail1234.ts.net/`. The phone needs Tailscale on to reach the board. A notification arrives without
Tailscale; what opens from it without Tailscale is [what the device keeps](phone-and-network.md#what-the-device-keeps).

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

### What a tap on a notification opens

- One about items opens the session's Inbox, scrolls once to the item, marks its row for a moment
  and opens its sheet. Of several items it goes to the one that has waited longest. An item that no
  longer waits for you leaves you at the top of the lists instead, with no sheet, as does one that
  your search hides. If you have scrolled, touched, clicked or typed since the tap, the page is not
  scrolled and opens nothing.
- One about reports goes to its report as one about items goes to its item.
- One about a deployment opens it in [the place Deploys](deploys.md), and one about a hub to accept
  opens the place.
- One about a blocked session opens its Control view, where it has one.
- One about an ended turn opens the session in the Inbox or the Control view, whichever you used last
  there.

A click on a [browser notification](#browser-notifications) does the same.

When the page opens with [the kept board](phone-and-network.md#what-the-device-keeps), which may be older than the
notification, it goes to the item once the board answers. From a window that a notification opened,
the system's back leaves the app; the back arrow goes to the list of sessions.

### When one is sent

- A device is told of what [browser notifications](#browser-notifications) tell of, in live sessions
  that are not archived: items that need you, blocked sessions and stops on an error, unless that
  switch of its subscription is off, ended turns, only when that switch is on, and reports, unless
  that switch is off. Blocked sessions, ended turns and stops on an error need the hook set. A
  report's notification reads "Report to read", with the session and the report's title, never its
  text. What calls for you among [the deploys](deploys.md) is told under "Something needs you".
- A [silenced](control-view.md#pausing-and-silencing-a-session) session gets none. While a session has a pause, no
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

### What leaves the PC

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

### Who can subscribe and manage

Subscribing and managing subscriptions ask for no credential yet, so:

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

### The `push` command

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
