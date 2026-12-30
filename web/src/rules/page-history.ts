/* What the page does with the browser's history, so that going back goes up a level or closes what
   lies over the page, shows nothing twice, and leaves the page in the end. */

import { readFragment, writeFragment } from "./fragment.ts";
import type { Address } from "./fragment.ts";
import type { Arrangement } from "./page-layout.ts";

/* What can lie over the page; `opened` is the sheet of a single row of the Overview. */
export type Overlay = "settings" | "sheet" | "form" | "opened";

/* What the page made its entries for, from the first one to the current: a session entered from
   the list, then what was opened over the page. Empty for an entry that the page did not add. The
   entry below the first is always one the page was shown at. */
export type Entry = readonly ("session" | Overlay)[];

/* What is in sight. The address is null for the sessions list. */
export type Sight = { address: Address | null; over: readonly Overlay[] };

export type Happening =
  /** The user chose a session in the list. */
  | { what: "entered"; address: Address }
  /** Another session or place without the list: a key, a tapped notice, the row of tabs. */
  | { what: "switched"; address: Address }
  /** What is shown has another address: the session goes on under another id, or the place or
      session is gone. */
  | { what: "corrected"; address: Address | null }
  /** `address` is what names the opened thing, if it has an address of its own. */
  | { what: "opened"; over: Overlay; address?: Address }
  /** Closed by the page itself, not by going back. `address` is what is in sight without the closed
      thing, if that had an address of its own. */
  | { what: "closed"; over: Overlay; address?: Address }
  /** The start form is there again after a failed start. */
  | { what: "formReturned" }
  /** The start form has started a session. */
  | { what: "started"; address: Address }
  /** The arrow of the top bar. */
  | { what: "left" }
  /** The arrangement changed, or the reader arrived at an entry, which may be from another one. */
  | { what: "arranged" }
  /** The reader came back to the current entry, which named `at` on the arrival. */
  | { what: "cameBack"; at: Address | null }
  /** The page went on to the entry beneath `entry`, which named `address`. */
  | { what: "steppedOver"; entry: Entry; address: Address | null };

export type Step =
  | { do: "nothing" }
  | { do: "push" | "replace"; entry: Entry; address: Address | null }
  /** Goes back by `by` entries. Once the browser has arrived there, `then` is to be decided on with
      the entry and the sight of that moment. */
  | { do: "back"; by: number; then: Happening | null }
  /** Goes forward to `entry`, the next one. */
  | { do: "forward"; entry: Entry };

type Input = {
  arrangement: Arrangement;
  entry: Entry;
  /** As it was before what happened, except for `closed`, which has already gone. */
  sight: Sight;
  happening: Happening;
};

const NOTHING: Step = { do: "nothing" };

const OVERLAYS: readonly unknown[] = [
  "settings",
  "sheet",
  "form",
  "opened",
] satisfies Overlay[];

/* ---------- the entry in `history.state` ---------- */

const MARKER = "agent-board";

/* `position` grows from each of the page's entries to the next, so that going back can be told from
   going forward. */
export function entryState(entry: Entry, position: number | null): unknown {
  return { page: MARKER, entry: [...entry], position };
}

/* Whether the page has been at the entry with this state. An address that the user typed or tapped
   has an entry without one. */
export function isKnownState(state: unknown): boolean {
  return entryOf(state) !== null;
}

export function readEntry(state: unknown): Entry {
  return entryOf(state) ?? [];
}

/* Null for an entry that has none, such as one of an earlier version of the page. */
export function readPosition(state: unknown): number | null {
  if (!isKnownState(state)) return null;
  const { position } = state as { position?: unknown };
  return typeof position === "number" ? position : null;
}

export function isBack(from: number | null, to: number | null): boolean {
  return from !== null && to !== null && to < from;
}

function entryOf(state: unknown): Entry | null {
  if (!state || typeof state !== "object") return null;
  const { page, entry } = state as { page?: unknown; entry?: unknown };
  if (page !== MARKER || !Array.isArray(entry)) return null;
  const known = entry.every(
    (kind, at) => OVERLAYS.includes(kind) || (kind === "session" && at === 0),
  );
  return known ? (entry as Entry) : null;
}

/* What is in sight after any arrival: back, forward, a reload or a typed address. */
export function sightAt(fragment: string, state: unknown): Sight {
  return {
    address: readFragment(fragment),
    over: overlaysOf(readEntry(state)),
  };
}

/* ---------- the decision ---------- */

export function decide({ arrangement, entry, sight, happening }: Input): Step {
  /* Only where one pane is in sight is a session a level above the list. */
  const levels = arrangement === "phone" && entry[0] === "session" ? 1 : 0;
  const above = entry.length - levels;

  switch (happening.what) {
    case "entered":
    case "started":
      if (arrangement === "phone" && !sight.address) {
        /* The session takes over the entry of what lay over the list. Going back first and adding
           an entry then would add it outside the tap, and a browser may skip such an entry. */
        if (above === 1)
          return replace(["session"], happening.address, entry, sight);
        if (above) return back(above - 1, happening);
        /* A start is answered long after its tap. */
        if (happening.what === "entered")
          return {
            do: "push",
            entry: ["session"],
            address: happening.address,
          };
      }
      return switchTo(happening.address, above, entry, sight);

    case "switched":
      return switchTo(happening.address, above, entry, sight);

    case "corrected":
      /* The list is what lies below a session's entry already. */
      return happening.address
        ? replace(entry, happening.address, entry, sight)
        : leave(entry, sight);

    case "opened":
      return open(
        happening.over,
        happening.address ?? sight.address,
        entry,
        sight,
      );

    case "closed":
      if (entry.at(-1) === happening.over) return back(1, null);
      /* The page was opened at the address of what closed. */
      return happening.address
        ? replace(entry, happening.address, entry, sight)
        : NOTHING;

    case "formReturned":
      return NOTHING;

    case "left":
      return leave(entry, sight);

    case "arranged":
      return arrange(arrangement, entry, sight);

    case "cameBack":
      return isLeftOver(entry, sight)
        ? back(1, { what: "steppedOver", entry, address: happening.at })
        : arrange(arrangement, entry, sight);

    case "steppedOver":
      /* The entry beneath was given another session after the one over it was made, so going back
         to it does show something else. */
      if (happening.address?.sid !== sight.address?.sid)
        return { do: "forward", entry: happening.entry };
      return isLeftOver(entry, sight)
        ? back(1, { what: "steppedOver", entry, address: sight.address })
        : NOTHING;
  }
}

/* Whether the topmost thing that the entry was made for is not open any more: the entry beneath
   shows the same. */
function isLeftOver(entry: Entry, sight: Sight): boolean {
  const top = overlaysOf(entry).at(-1);
  return top !== undefined && !sight.over.includes(top);
}

/* A session's entry from the phone's arrangement goes, as going back from it would show the same
   session beside the list. What lies over the page is not closed for that. */
function arrange(arrangement: Arrangement, entry: Entry, sight: Sight): Step {
  return arrangement !== "phone" &&
    entry.length === 1 &&
    entry[0] === "session" &&
    sight.address
    ? back(1, { what: "switched", address: sight.address })
    : NOTHING;
}

/* What is to be decided on once the browser has arrived, when something happens while the page is
   still going back. None of it adds an entry then: what opened stays without one, and a session that
   was entered replaces the address. */
export function whileGoingBack(
  waiting: Happening | null,
  happening: Happening,
): Happening | null {
  switch (happening.what) {
    case "entered":
    case "started":
    case "switched":
      return { what: "switched", address: happening.address };
    case "corrected":
      if (!happening.address) return { what: "left" };
      if (waiting?.what === "steppedOver") return waiting;
      return waiting?.what === "switched"
        ? { what: "switched", address: happening.address }
        : happening;
    case "left":
      return happening;
    case "closed":
      return waiting && waiting.what !== "closed" ? waiting : happening;
    case "opened":
    case "formReturned":
    case "arranged":
    case "cameBack":
    case "steppedOver":
      return waiting;
  }
}

/* Without an entry of its own, once the `above` entries of what lies over the page are gone. */
function switchTo(
  address: Address,
  above: number,
  entry: Entry,
  sight: Sight,
): Step {
  return above
    ? back(above, { what: "switched", address })
    : replace(entry, address, entry, sight);
}

function open(
  over: Overlay,
  address: Address | null,
  entry: Entry,
  sight: Sight,
): Step {
  if (sight.over.includes(over)) return NOTHING;
  const top = entry.at(-1);
  /* What the current entry was made for has made room for this. */
  const replaced =
    top !== undefined && top !== "session" && !sight.over.includes(top);
  return replaced
    ? replace([...entry.slice(0, -1), over], address, entry, sight)
    : { do: "push", entry: [...entry, over], address };
}

/* To the list, over which nothing is open then. */
function leave(entry: Entry, sight: Sight): Step {
  if (entry.length)
    return back(entry.length, entry[0] === "session" ? null : { what: "left" });
  return replace([], null, entry, sight);
}

function back(by: number, then: Happening | null): Step {
  return { do: "back", by, then };
}

function replace(
  entry: Entry,
  address: Address | null,
  current: Entry,
  sight: Sight,
): Step {
  const same =
    entry.join() === current.join() &&
    writeFragment(address) === writeFragment(sight.address);
  return same ? NOTHING : { do: "replace", entry, address };
}

function overlaysOf(entry: Entry): Overlay[] {
  return entry.filter((kind) => kind !== "session");
}
