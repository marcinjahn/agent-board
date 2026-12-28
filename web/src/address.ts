/* The page's address, whose hash names the session on screen and its place. */

import { readFragment, writeFragment } from "./rules/fragment.ts";
import type { Address } from "./rules/fragment.ts";
import type { Place } from "./rules/places.ts";

/* Null for the sessions list. */
export function hashTarget(): Address | null {
  return readFragment(location.hash);
}

/* What the address names if that is an item, which it then names no longer: reading the address
   again, also after a reload, finds the session alone. */
export function takeAddressedItem(): Address | null {
  const target = hashTarget();
  if (!target || target.item === null) return null;
  showFragment(target.sid, target.place);
  return target;
}

/* Names a place of a session in the address, without an entry in the history. */
export function showFragment(sid: string, place: Place): void {
  replaceAddress("#" + writeFragment({ sid, place, item: null }));
}

/* An empty address would leave the fragment that stands there. */
export function showListAddress(): void {
  replaceAddress(location.pathname + location.search);
}

function replaceAddress(address: string): void {
  try {
    history.replaceState(null, "", address);
  } catch (e) {}
}
