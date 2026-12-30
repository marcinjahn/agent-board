/* Which places the sessions have now. */

import type { Counted } from "./marks.ts";
import * as InitiativeSection from "./rules/initiative-section.ts";
import { placesOf } from "./rules/places.ts";
import type { Place, PlaceFacts } from "./rules/places.ts";
import { startingName } from "./server.ts";
import {
  controlState,
  listedCount,
  sessionOf,
  sessionShown,
  silenceShown,
} from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import * as SelectionStore from "./stores/selection.ts";
import { isInitiative, viewsOf } from "./view-frames.ts";
import type { ViewModule, ViewSession } from "./views.ts";

export function placeFacts(sid: string): PlaceFacts {
  const session = sessionOf(sid);
  const readable = session && !session.unreadable ? session : null;
  return {
    starting: startingName(sid) !== null,
    hasInitiative: !!readable && initiativeView(readable) !== null,
    hasTerminal: !!readable && controlState(readable) === "live",
  };
}

export function sessionPlaces(sid: string): Place[] {
  return placesOf(placeFacts(sid));
}

export type PlacesOnScreen = {
  sid: string;
  places: Place[];
  /** The place the reader is at. */
  current: Place;
  /** What waits for the user among the items. */
  waiting: Counted;
  /** How many phases of the initiative wait for the user. */
  waitingPhases: number;
};

/* What leads to the places of `session`, which is the one on screen. */
export function placesOnScreen(session: ListedSession): PlacesOnScreen {
  return {
    sid: session.id,
    places: sessionPlaces(session.id),
    current: SelectionStore.place.value,
    waiting: session.unreadable
      ? { count: 0, toRead: 0 }
      : {
          ...sessionShown(session),
          ...listedCount(session),
          ...(silenceShown(session) && { silenced: true as const }),
        },
    waitingPhases: waitingPhasesOf(session),
  };
}

/* 0 also where the number is not to be relied on: an earlier server sends no groups, and a plan with
   a problem was not read whole. */
function waitingPhasesOf({ initiative }: ListedSession): number {
  if (!InitiativeSection.isSummary(initiative) || initiative.problem) return 0;
  return initiative.groups?.waiting ?? 0;
}

/* The view with the initiative of `session`, null where it has none. */
export function initiativeView(session: ViewSession): ViewModule | null {
  const view = viewsOf(session).find(isInitiative);
  return view && view.summary(session) !== null ? view : null;
}

/* The views that stand among the items of `session`, from top to bottom. */
export function itemViewsOf(session: ViewSession): ViewModule[] {
  return viewsOf(session).filter((view) => !isInitiative(view));
}
