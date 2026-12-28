/* What the page does with the browser's history, so that going back goes up a level or closes what
   lies over the page, shows nothing twice, and leaves the page in the end. */

import { readFragment, writeFragment } from "./fragment.ts";
import type { Address } from "./fragment.ts";
import type { Arrangement } from "./page-layout.ts";

/* What can lie over the page. */
export type Overlay = "settings" | "sheet" | "form";

/* What the page made its entries for, from the first one to the current: a session entered from
   the list, then what was opened over the page. Empty for an entry that is not the page's own. The
   entry below the first is always one the page was shown at. */
export type Entry = readonly ("session" | Overlay)[];

/* What is in sight. The address is null for the sessions list. */
export type Sight = { address: Address | null; over: readonly Overlay[] };

export type Happening =
  /** The user chose a session in the list. */
  | { what: "entered"; address: Address }
  /** Another session or place without the list: a key, a tapped notice, the switch of places. */
  | { what: "switched"; address: Address }
  /** What is shown has another address: the session goes on under another id, or the place or
      session is gone. */
  | { what: "corrected"; address: Address | null }
  | { what: "opened"; over: Overlay }
  /** Closed by the page itself, not by going back. */
  | { what: "closed"; over: Overlay }
  /** The start form is there again after a failed start. */
  | { what: "formReturned" }
  /** The start form has started a session. */
  | { what: "started"; address: Address }
  /** The arrow of the top bar. */
  | { what: "left" }
  /** The arrangement changed, or the reader arrived at an entry, which may be from another one. */
  | { what: "arranged" };

export type Step =
  | { do: "nothing" }
  | { do: "push" | "replace"; entry: Entry; address: Address | null }
  /** Goes back by `by` entries. Once the browser has arrived there, `then` is to be decided on with
      the entry and the sight of that moment. */
  | { do: "back"; by: number; then: Happening | null };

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
] satisfies Overlay[];

/* ---------- the entry in `history.state` ---------- */

const MARKER = "agent-board";

export function entryState(entry: Entry): unknown {
  return entry.length ? { page: MARKER, entry: [...entry] } : null;
}

export function readEntry(state: unknown): Entry {
  if (!state || typeof state !== "object") return [];
  const { page, entry } = state as { page?: unknown; entry?: unknown };
  if (page !== MARKER || !Array.isArray(entry)) return [];
  const known = entry.every(
    (kind, at) => OVERLAYS.includes(kind) || (kind === "session" && at === 0),
  );
  return known ? (entry as Entry) : [];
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
      if (above) return back(above, happening);
      return arrangement === "phone" && !sight.address
        ? { do: "push", entry: ["session"], address: happening.address }
        : replace(entry, happening.address, entry, sight);

    case "switched":
      return above
        ? back(above, happening)
        : replace(entry, happening.address, entry, sight);

    case "corrected":
      /* The list is what lies below a session's entry already. */
      return happening.address
        ? replace(entry, happening.address, entry, sight)
        : leave(entry, sight);

    case "opened":
      return open(happening.over, entry, sight);

    case "closed":
      return entry.at(-1) === happening.over ? back(1, null) : NOTHING;

    case "formReturned":
      return NOTHING;

    case "started":
      if (
        arrangement === "phone" &&
        !sight.address &&
        entry.length === 1 &&
        entry[0] === "form"
      )
        return replace(["session"], happening.address, entry, sight);
      return decide({
        arrangement,
        entry,
        sight,
        happening: { what: "entered", address: happening.address },
      });

    case "left":
      return leave(entry, sight);

    case "arranged":
      /* A session's entry from the phone's arrangement goes, as going back from it would show the
         same session beside the list. What lies over the page is not closed for that. */
      return arrangement !== "phone" &&
        entry.length === 1 &&
        entry[0] === "session" &&
        sight.address
        ? back(1, { what: "switched", address: sight.address })
        : NOTHING;
  }
}

function open(over: Overlay, entry: Entry, sight: Sight): Step {
  if (sight.over.includes(over)) return NOTHING;
  const top = entry.at(-1);
  /* What the current entry was made for has made room for this. */
  const replaced =
    top !== undefined && top !== "session" && !sight.over.includes(top);
  return replaced
    ? replace([...entry.slice(0, -1), over], sight.address, entry, sight)
    : { do: "push", entry: [...entry, over], address: sight.address };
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
