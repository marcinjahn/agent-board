# Phone, network and pairing

## Opening the board on a phone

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
phone](control-view.md#on-a-desk-and-on-a-phone)), a row each, and says which is not listening yet.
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
IP address or `localhost`. It also accepts the host and port of
[`AGENT_BOARD_HTTPS_ADDRESS`](#over-tailscale-serve). Names match in any letter case; addresses
match exactly.
It does not accept `0.0.0.0` or `::` as a name, so with them you must list the address the phone
uses: under `0.0.0.0`, its IPv4 address in either `AGENT_BOARD_LISTEN_ADDRESSES` or
`AGENT_BOARD_HOST_NAMES`; under `::`, its IPv6 address in `AGENT_BOARD_LISTEN_ADDRESSES`, because
host names accept no `:`. An address listed next to `0.0.0.0` or `::` is served through that socket
and gets no socket of its own. An IP address given in `AGENT_BOARD_HOST_NAMES` is classified like
a listen address (see below); a public one gets no link on the page.

The Control view's terminal WebSocket checks its `Origin` header against the same names and
addresses; an `https` origin is accepted for the https address and the names of
`AGENT_BOARD_HOST_NAMES` only (see [Security](security.md)).

`install` creates the environment file only when there is none, and never changes an existing one.
If your file is older, add the lines by hand. A fresh file has them commented out.

The board does not ask for a credential yet, even with [devices paired](#pairing-and-callers), so
read [Security](security.md) before you do this.

### Address classes and the public-address refusal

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
gets a private address there too, so a wildcard exposes the board, which asks for no credential, to
everyone on that network. List the specific addresses you need instead of `0.0.0.0` or `::`.

If you listened on a public address, or reached the board on one through a wildcard, the board no
longer serves it there until you set `AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES=1`. Boards on loopback and
private addresses are not affected.

## Local name and QR code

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
[push notifications](notifications.md#push-notifications), to Apple's or Google's push service, and only when they
are on. The `gh` it runs reaches GitHub (see [Security](security.md)).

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

### When the local name does not answer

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

### Home-screen shortcut

Open the local name's URL on the phone and add it to the home screen from the browser's menu. The
shortcut shows the board's icon and keeps working when the PC's address changes, because it uses the
name. At this plain `http` address it is a bookmark: no app is installed. Added from the https
address of [tailscale serve](#over-tailscale-serve), the board opens from the Home Screen as an app of
its own, which an iPhone needs for [notifications](notifications.md#notifications-on-a-phone), and also while the PC
is not reached.

### What the device keeps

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

## Reaching the board over Tailscale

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
wherever a device of the tailnet is. Until the next release the board asks for no credential there,
so tailnet membership is the only barrier: every device and user in the tailnet, and anyone the
tailnet or this machine is shared with, can read and drive every session.

The range `100.64.0.0/10` is not only Tailscale's. Other services use it too, for example Cloudflare
WARP, or a provider's carrier-grade NAT that hands out such an address directly. The board cannot
tell them apart from the number and does not try, so an address in that range is served whoever it
belongs to, when you list it or when a wildcard is configured. With explicit listen addresses only
the listed one is served, which is the setup to use.

### Over tailscale serve

`tailscale serve` can put https in front of the board: it serves it at the machine's tailnet name,
with a certificate from Tailscale. The board itself still speaks plain HTTP. A phone needs this
address for [notifications](notifications.md#notifications-on-a-phone).

Set `AGENT_BOARD_HTTPS_ADDRESS` to the address the phone is to open, for example
`AGENT_BOARD_HTTPS_ADDRESS=https://mypc.tail1234.ts.net/`, and run
`systemctl --user restart agent-board.service`. The value is `https://<host>/` or
`https://<host>:<port>/`, with the trailing slash and nothing after it. An empty value counts as
unset, and any other form stops the server with a configuration error. The board accepts that host
and port, so the name needs no entry in `AGENT_BOARD_HOST_NAMES`, and pairing links and QR codes
use the address. `AGENT_BOARD_LISTEN_ADDRESSES` is not needed for this. Then serve the board on
https port 443 or on the board's port, and write the address to match:

```sh
tailscale serve --bg --https=7433 http://127.0.0.1:7433   # https://mypc.tail1234.ts.net:7433/
tailscale serve --bg --https=443 http://127.0.0.1:7433    # https://mypc.tail1234.ts.net/
```

On Linux this may need `sudo`, or your user set as Tailscale's operator. On the board's port, serve
needs that port on the machine's tailnet address, so it clashes with a board that listens on that
address, on `0.0.0.0` or on `::`; then use 443.

- Until the next release, every device and user of the tailnet reaches the board without a
  credential and can read and steer every session.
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

## Pairing and callers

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

A paired device can also make pairing codes, list the devices and revoke them, over the port.
`callers` shows what the server has counted since it started, which it keeps in memory only. When
the server does not take one of these commands over the owner's channel, the command says to update
the board server or restart it.

Pairing is optional: a browser that is not paired is never made to pair. What a device token
protects, and what it does not, is in [Security](security.md#what-a-device-token-protects).

### Pairing a device

1. For a phone, set [`AGENT_BOARD_HTTPS_ADDRESS`](#over-tailscale-serve) first. Without it the
   pairing link leads to the PC itself only, and `agent-board pair` says so and names the setting.
2. Run `agent-board pair` on the PC. It prints a code, how long it is good for, the pairing link
   and the link as a QR code.
3. On the device, do one of these:
   - scan the QR code or open the link. The board opens at its pairing screen with the code filled
     in; press "Pair".
   - open the board, choose "Pair this browser" and type the code, or paste the whole link into the
     same field; press "Pair".

The pairing screen suggests a name for the device from its browser, such as "Firefox on Linux",
which you can change. A name given with `agent-board pair --name` is used instead. A paired browser
says which name it is paired as. In a paired browser on a computer, "Open on phone" can make a code
too and show its link as a pairing QR code; without `AGENT_BOARD_HTTPS_ADDRESS` it names the setting
instead. A browser whose main pointer is a finger does not offer "Open on phone".

A code pairs one device, within 10 minutes, and at most 5 can wait at once. The link carries it
after `#`, which a browser does not send to the server, and the page removes it from the address at
once.

**Each address is paired by itself,** because the browser keeps what it stores for one address apart
from every other. `http://127.0.0.1:7433/` on the PC, the https address and the app on the Home
Screen each need a code of their own. A QR code scanned with an iPhone's camera opens in Safari, so
to pair the Home Screen app, open the app and type the code or paste the link there.

**The userscript** on GitHub (see [Deploys](deploys.md)) is paired by itself too. In the userscript
manager's menu on a GitHub page, choose "Pair with the board" and enter a code or a pairing link. It
pairs as "GitHub userscript".

### A lost phone

1. On the PC, find its name with `agent-board devices` and run `agent-board devices revoke <name>`,
   with quotes around a name that has spaces. Its token and the codes it made stop working, and the
   terminals it opened are closed.
2. Remove the phone from your tailnet in Tailscale's admin console. **Revoking alone does not keep
   it out:** the board still serves a caller that shows no token. If the phone also knows a Wi-Fi
   network on which the board listens, change that network's password or stop listening there.
3. Look through `agent-board devices` for devices that you do not know, as a paired device can pair
   others, and revoke them.
4. If it had notifications, find it with `agent-board push list` and run
   `agent-board push remove <id>`.

The phone still has [the last board it read](#what-the-device-keeps). A browser whose pairing was
revoked forgets its token at its next request and says that it is no longer paired.
