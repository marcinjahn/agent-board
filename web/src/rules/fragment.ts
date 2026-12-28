/* The fragment of the page's address: `<sid>` for a session's items, `<sid>/item/<id>` for one of
   them, `<sid>/initiative`, `<sid>/control`, and `starting:<name>` for a starting session. An empty
   one is the sessions list. */

import type { Place } from "./places.ts";

export type Address = {
  /** The id of a starting session is its name after STARTING. */
  sid: string;
  place: Place;
  /** The item a notification was about, which is among the items. */
  item: string | null;
};

/* No sid holds a colon. */
export const STARTING = "starting:";

const ITEM = "item/";

/* Null for the sessions list. Takes the text with or without its "#". */
export function readFragment(text: string): Address | null {
  const raw = text.replace(/^#/, "");
  if (raw.startsWith(STARTING)) {
    const name = decoded(raw.slice(STARTING.length));
    return name ? { sid: STARTING + name, place: "control", item: null } : null;
  }
  /* An encoded sid holds no "/". */
  const slash = raw.indexOf("/");
  const sid = decoded(slash < 0 ? raw : raw.slice(0, slash));
  if (!sid) return null;
  const suffix = slash < 0 ? "" : raw.slice(slash + 1);
  return {
    sid,
    place: suffix === "control" || suffix === "initiative" ? suffix : "items",
    item: suffix.startsWith(ITEM) ? decoded(suffix.slice(ITEM.length)) : null,
  };
}

/* Without its "#". */
export function writeFragment(address: Address | null): string {
  if (!address) return "";
  const { sid, place, item } = address;
  if (sid.startsWith(STARTING))
    return STARTING + encodeURIComponent(sid.slice(STARTING.length));
  const session = encodeURIComponent(sid);
  if (place !== "items") return session + "/" + place;
  return item === null
    ? session
    : session + "/" + ITEM + encodeURIComponent(item);
}

/* Null for a text that is empty or was cut within a character. */
function decoded(encoded: string): string | null {
  try {
    return decodeURIComponent(encoded) || null;
  } catch {
    return null;
  }
}
