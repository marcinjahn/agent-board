/* The page's address, whose hash names the session on screen and its view. */

import type { View } from "./rules/page-layout.ts";
import { STARTING, startingName } from "./server.ts";

export type AddressTarget = {
  sid: string;
  view: View;
  /** The item a notification was about. */
  item: string | null;
};

const ITEM = "item/";

/* #<sid> is the Overview, #<sid>/item/<id> an item in it and #<sid>/control the Control
   view; an encoded sid holds no "/", and any other suffix means the Overview.
   #starting:<name> is a starting session. */
export function hashTarget(): AddressTarget {
  const raw = location.hash.replace(/^#/, "");
  if (raw.startsWith(STARTING))
    return {
      sid: STARTING + decodeURIComponent(raw.slice(STARTING.length)),
      view: "control",
      item: null,
    };
  const slash = raw.indexOf("/");
  const suffix = slash < 0 ? "" : raw.slice(slash + 1);
  return {
    sid: decodeURIComponent(slash < 0 ? raw : raw.slice(0, slash)),
    view: suffix === "control" ? "control" : "overview",
    item: suffix.startsWith(ITEM)
      ? decodedItem(suffix.slice(ITEM.length))
      : null,
  };
}

function decodedItem(encoded: string): string | null {
  try {
    return decodeURIComponent(encoded) || null;
  } catch (e) {
    return null;
  }
}

/* What the address names if that is an item, which it then names no longer: reading the address
   again, also after a reload, finds the session alone. */
export function takeAddressedItem(): AddressTarget | null {
  const target = hashTarget();
  if (target.item === null) return null;
  showFragment(target.sid, target.view);
  return target;
}

/* Names what is shown in the address, without an entry in the history. Without a session that is
   the sessions list. */
export function showFragment(sid: string | null, view: View): void {
  try {
    history.replaceState(null, "", addressOf(sid, view));
  } catch (e) {}
}

function addressOf(sid: string | null, view: View): string {
  /* An empty address would leave the fragment that stands there. */
  if (sid === null) return location.pathname + location.search;
  const name = startingName(sid);
  return name === null
    ? "#" + encodeURIComponent(sid) + (view === "control" ? "/control" : "")
    : "#" + STARTING + encodeURIComponent(name);
}
