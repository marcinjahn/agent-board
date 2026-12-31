/* The browser's history, which no other module changes or goes back in. `rules/page-history.ts`
   decides what is done with it. */

import { readFragment, writeFragment } from "./rules/fragment.ts";
import type { Address } from "./rules/fragment.ts";
import {
  decide,
  entryState,
  isBack,
  isKnownState,
  readEntry,
  readPosition,
  whileGoingBack,
} from "./rules/page-history.ts";
import type { Entry, Happening, Overlay } from "./rules/page-history.ts";
import { codeInFragment } from "./rules/pairing.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as OpenedStore from "./stores/opened.ts";
import * as PairingStore from "./stores/pairing.ts";
import * as ControlsStore from "./stores/session-controls.ts";
import * as StartFormStore from "./stores/start-form.ts";

/* An entry and where it lies. The position tells it from another one made for the same. */
type Spot = { entry: Entry; position: number | null };

/* The page's own way to another entry while the browser has not arrived. */
type Return = {
  from: Spot;
  to: Spot;
  /** To be decided on after the arrival. */
  waiting: Happening | null;
  /** What the address is to name in the end. */
  address: Address | null;
};

let returning: Return | null = null;

/* The entry that the page on screen goes with. */
let shown: Entry = [];
let shownPosition: number | null = null;

/* Whether the reader came back to that entry and takeArrival() has not told of it. */
let cameBack = false;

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
      from: { entry, position: currentPosition() },
      to: { entry: entry.slice(0, -step.by), position: positionAt(-step.by) },
      waiting: step.then,
      address: addressAfter(happening),
    };
    history.go(-step.by);
  } else if (step.do === "forward") {
    returning = {
      from: { entry, position: currentPosition() },
      to: { entry: step.entry, position: positionAt(1) },
      waiting: null,
      address: addressAfter(happening),
    };
    history.go(1);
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
  if (!isKnownState(history.state)) markEntry(0);
  if (alone) {
    replaceEntry([], null);
    addEntry(["session"], address);
  }
  takeCurrent();
}

/* The code of a pairing link that is the page's address, else null. The address does not keep it, and
   the entry stays as new or as known as it was. */
export function takePairingCode(): string | null {
  const code = codeInFragment(location.hash);
  if (code === null) return null;
  try {
    history.replaceState(history.state, "", urlOf(null));
  } catch (e) {}
  return code;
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
  markEntry(after(shownPosition));
  return true;
}

/* What to tell the history of the arrival once the page shows the entry. Says only once that the
   reader came back. */
export function takeArrival(): Happening {
  const back = cameBack;
  cameBack = false;
  return back
    ? { what: "cameBack", at: readFragment(location.hash) }
    : { what: "arranged" };
}

/* Ends the page's own way to another entry if the browser has arrived. The entry says so, because
   an event may be missing. */
export function settleReturn(): void {
  if (!returning || isAt(returning.from)) return;
  const { to, waiting, address } = returning;
  returning = null;
  /* The user went on to somewhere else meanwhile, and the page follows. */
  if (!isKnownState(history.state) || !isAt(to)) return;
  takeCurrent();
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
  const position = currentPosition();
  /* The second event of one arrival changes nothing of the first. */
  const back =
    position === shownPosition ? cameBack : isBack(shownPosition, position);
  takeCurrent();
  cameBack = back;
  return left;
}

function overlaysOpen(): Overlay[] {
  const open: Overlay[] = [];
  if (StartFormStore.start.value.form === "shown") open.push("form");
  if (OpenedStore.opened.value || DeploysStore.opened.value !== null)
    open.push("opened");
  if (LayoutStore.settingsOpen.value) open.push("settings");
  /* The menu is a sheet on a phone only, else a small panel without an entry. */
  const menu =
    LayoutStore.menuOpen.value && LayoutStore.arrangement.value === "phone";
  const form =
    ControlsStore.resumeSheet.value !== null ||
    DeploysStore.asking.value !== null;
  const view =
    LayoutStore.shortcutsOpen.value ||
    LayoutStore.usageOpen.value ||
    PairingStore.pairingScreen.value !== null;
  if (menu || form || view) open.push("sheet");
  return open;
}

function addressAfter(happening: Happening): Address | null {
  if ("address" in happening && happening.address !== undefined)
    return happening.address;
  return happening.what === "left" ? null : addressMeant();
}

/* ---------- the browser ---------- */

function currentEntry(): Entry {
  return readEntry(history.state);
}

function currentPosition(): number | null {
  return readPosition(history.state);
}

function after(position: number | null): number {
  return (position ?? 0) + 1;
}

/* The page on screen goes with the current entry from here on. */
function takeCurrent(): void {
  shown = currentEntry();
  shownPosition = currentPosition();
  cameBack = false;
}

/* The position of the entry `by` away among those that the page added one after the other. */
function positionAt(by: number): number | null {
  const position = currentPosition();
  return position === null ? null : position + by;
}

/* Without a position on either side the kind of the entry has to do. */
function isAt({ entry, position }: Spot): boolean {
  const current = currentPosition();
  return (
    currentEntry().join() === entry.join() &&
    (current === null || position === null || current === position)
  );
}

function addEntry(entry: Entry, address: Address | null): void {
  const state = entryState(entry, after(currentPosition()));
  write(() => history.pushState(state, "", urlOf(address)));
}

function replaceEntry(entry: Entry, address: Address | null): void {
  const state = entryState(entry, currentPosition());
  write(() => history.replaceState(state, "", urlOf(address)));
}

function markEntry(position: number): void {
  write(() => history.replaceState(entryState([], position), ""));
}

/* A browser refuses entries that come too fast. */
function write(change: () => void): void {
  try {
    change();
  } catch (e) {}
  takeCurrent();
}

/* An empty address would leave the fragment that stands there. */
function urlOf(address: Address | null): string {
  return address
    ? "#" + writeFragment(address)
    : location.pathname + location.search;
}
