/* The page's address, whose hash names the session on screen and its place. */

import { addressMeant, tellHistory } from "./page-history.ts";
import type { Address, SessionAddress } from "./rules/fragment.ts";

/* Null for the sessions list. */
export function hashTarget(): Address | null {
  return addressMeant();
}

/* What the address names if that is an item, which it then names no longer: reading the address
   again, also after a reload, finds the session alone. */
export function takeAddressedItem(): SessionAddress | null {
  const target = hashTarget();
  if (!target || target.sid === null || target.item === null) return null;
  tellHistory({ what: "corrected", address: { ...target, item: null } });
  return target;
}
