/* The browser's history, which no other module changes or goes back in. `rules/page-history.ts`
   decides what is done with it. */

import { readFragment, writeFragment } from "./rules/fragment.ts";
import type { Address } from "./rules/fragment.ts";
import {
  decide,
  entryState,
  isKnownState,
  readEntry,
  whileGoingBack,
} from "./rules/page-history.ts";
import type { Entry, Happening, Overlay } from "./rules/page-history.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as StartFormStore from "./stores/start-form.ts";

/* The page's own way back while the browser has not arrived. */
type Return = {
  from: Entry;
  to: Entry;
  /** To be decided on after the arrival. */
  waiting: Happening | null;
  /** What the address is to name in the end. */
  address: Address | null;
};

let returning: Return | null = null;

/* The entry that the page on screen goes with. */
let shown: Entry = [];

/* Tells the history what happened on the page. Something that opens is told before it is open, and
   something that closes after it is closed. */
export function tellHistory(happening: Happening): void {
  settleReturn();
  if (returning) {
    returning.waiting = whileGoingBack(returning.waiting, happening);
    returning.address = addressAfter(happening);
    return;
  }
  const entry = currentEntry();
  const step = decide({
    arrangement: LayoutStore.arrangement.value,
    entry,
    sight: { address: readFragment(location.hash), over: overlaysOpen() },
    happening,
  });
  if (step.do === "push") addEntry(step.entry, step.address);
  else if (step.do === "replace") replaceEntry(step.entry, step.address);
  else if (step.do === "back") {
    returning = {
      from: entry,
      to: entry.slice(0, -step.by),
      waiting: step.then,
      address: addressAfter(happening),
    };
    history.go(-step.by);
  }
}

/* Puts the list beneath a session that a phone was opened at, and marks the entry as known. An entry
   of something that lay over the page before a reload counts as the page beneath it. */
export function openHistory(): void {
  const address = readFragment(location.hash);
  const alone =
    LayoutStore.arrangement.value === "phone" &&
    address !== null &&
    !currentEntry().length;
  if (alone) {
    replaceEntry([], null);
    addEntry(["session"], address);
  } else if (!isKnownState(history.state)) markEntry();
  shown = currentEntry();
}

/* What the address names, or is about to name while the page is going back. */
export function addressMeant(): Address | null {
  return returning ? returning.address : readFragment(location.hash);
}

/* ---------- arriving at an entry ---------- */

export function isReturning(): boolean {
  return returning !== null;
}

/* Whether the user or the system gave the page an address, instead of going back or forward. Says so
   once for each. */
export function takeNewEntry(): boolean {
  if (isKnownState(history.state)) return false;
  returning = null;
  markEntry();
  shown = [];
  return true;
}

/* Ends the page's own way back if the browser has arrived. The entry says so, because an event may
   be missing. */
export function settleReturn(): void {
  if (!returning) return;
  const entry = currentEntry();
  if (isSame(entry, returning.from)) return;
  const { to, waiting, address } = returning;
  returning = null;
  /* The user went on to somewhere else meanwhile, and the page follows. */
  if (!isKnownState(history.state) || !isSame(entry, to)) return;
  shown = entry;
  if (waiting) tellHistory(waiting);
  /* The entry beneath has the address of the time when it was left. */
  if (address) tellHistory({ what: "corrected", address });
  else if (addressMeant()) tellHistory({ what: "left" });
  tellHistory({ what: "arranged" });
}

/* What lay over the page and has no entry any more, after the user went back or forward. */
export function takeOverlaysLeft(): Overlay[] {
  /* A new address, which takeNewEntry() is still to be asked about. */
  if (!isKnownState(history.state)) return [];
  const entry = currentEntry();
  const left = shown.filter(
    (kind) => kind !== "session" && !entry.includes(kind),
  ) as Overlay[];
  shown = entry;
  return left;
}

function overlaysOpen(): Overlay[] {
  const open: Overlay[] = [];
  if (StartFormStore.start.value.form === "shown") open.push("form");
  if (LayoutStore.settingsOpen.value) open.push("settings");
  /* The menu is a sheet on a phone only, else a small panel without an entry. */
  const menu =
    LayoutStore.menuOpen.value && LayoutStore.arrangement.value === "phone";
  if (menu || LayoutStore.shortcutsOpen.value) open.push("sheet");
  return open;
}

function addressAfter(happening: Happening): Address | null {
  if ("address" in happening) return happening.address;
  return happening.what === "left" ? null : addressMeant();
}

/* ---------- the browser ---------- */

function currentEntry(): Entry {
  return readEntry(history.state);
}

function isSame(one: Entry, other: Entry): boolean {
  return one.join() === other.join();
}

function addEntry(entry: Entry, address: Address | null): void {
  write(() => history.pushState(entryState(entry), "", urlOf(address)));
}

function replaceEntry(entry: Entry, address: Address | null): void {
  write(() => history.replaceState(entryState(entry), "", urlOf(address)));
}

function markEntry(): void {
  write(() => history.replaceState(entryState([]), ""));
}

/* A browser refuses entries that come too fast. */
function write(change: () => void): void {
  try {
    change();
  } catch (e) {}
  shown = currentEntry();
}

/* An empty address would leave the fragment that stands there. */
function urlOf(address: Address | null): string {
  return address
    ? "#" + writeFragment(address)
    : location.pathname + location.search;
}
