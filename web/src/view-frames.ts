/* The custom views of a session as they are framed now. */

import { searchTerms } from "./search.ts";
import { itemsShown } from "./sessions.ts";
import * as BoardStore from "./stores/board.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as Views from "./views.ts";
import type { Frame, ViewModule, ViewSession } from "./views.ts";

/* The view that is a place of its own; every other one stands among the items. */
const INITIATIVE = "initiative";

/* The view modules that the Overview of `session` draws, from top to bottom. */
export function viewsOf(session: ViewSession): ViewModule[] {
  return Views.compose(session, Views.registered());
}

export function isInitiative({ name }: ViewModule): boolean {
  return name === INITIATIVE;
}

export function viewKey(sid: string, view: ViewModule): string {
  return sid + "/view/" + view.name;
}

/* The session as a view module reads it. */
export function withItems(session: ViewSession): ViewSession {
  return { ...session, items: itemsShown(session.id) };
}

/* What of the search applies to the view: it is one of the items' place. */
export function termsFor(view: ViewModule): string[] {
  return isInitiative(view) ? [] : searchTerms();
}

/* The initiative opens unfolded where it is the one pane in sight. Undefined for a view that starts
   as its module says. */
function startsOpen(view: ViewModule): boolean | undefined {
  return isInitiative(view)
    ? LayoutStore.arrangement.value === "phone"
    : undefined;
}

/* Whether the reader has yet to go to the place of a view that opens by itself. That such a view is
   unfolded does not say that anyone wants to read it. */
export function awaitsReader(view: ViewModule): boolean {
  return !!startsOpen(view) && SelectionStore.place.value !== INITIATIVE;
}

/* The view as it is to be drawn now, or null where it is not, see Views.framed(). */
export function framedView(
  session: ViewSession,
  view: ViewModule,
): Frame | null {
  return Views.framed(view, {
    session: withItems(session),
    detail: detailOf(session, view),
    memory: Remembered.folds.value[view.name] ?? [],
    terms: termsFor(view),
    startsOpen: startsOpen(view),
  });
}

/* Whether a search could find a row of the view, folded or not. */
export function canBeSearched(session: ViewSession, view: ViewModule): boolean {
  return Views.canBeSearched(view, withItems(session), detailOf(session, view));
}

function detailOf(session: ViewSession, view: ViewModule): unknown {
  return BoardStore.details.value[viewKey(session.id, view)]?.detail ?? null;
}
