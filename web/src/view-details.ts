/* The details of the custom views, which the page asks for apart from the board. */

import { currentSession, sessionOf } from "./sessions.ts";
import type { ListedSession } from "./sessions.ts";
import { requestRedraw } from "./redraw.ts";
import { getJson } from "./server.ts";
import * as BoardStore from "./stores/board.ts";
import * as DrawingStore from "./stores/drawing.ts";
import { drop, put } from "./stores/keyed.ts";
import * as SelectionStore from "./stores/selection.ts";
import {
  awaitsReader,
  framedView,
  termsFor,
  viewKey,
  viewsOf,
  withItems,
} from "./view-frames.ts";
import type { ViewModule } from "./views.ts";

/* The stamp of the detail that the board speaks of for a view of session `sid`, or null where there
   is none to ask for. */
function detailStamp(sid: string, view: ViewModule): string | null {
  const session = sessionOf(sid);
  if (!session || !view.detail || !viewsOf(session).includes(view)) return null;
  const summary = view.summary(withItems(session));
  return summary === null ? null : view.detail.stamp(summary);
}

/* Whether the view is unfolded for the reader and not by a search, and the detail held is not the
   one the board speaks of. */
function lacksDetail(session: ListedSession, view: ViewModule): boolean {
  if (termsFor(view).length || awaitsReader(view)) return false;
  const key = viewKey(session.id, view);
  const stamp = detailStamp(session.id, view);
  if (stamp === null || BoardStore.detailsFailed.value[key]) return false;
  const held = BoardStore.details.value[key];
  if (held && (held.detail.stamp === stamp || held.askedFor === stamp))
    return false;
  return !!framedView(session, view)?.rows[0].open;
}

/* Asks for the detail that a view on screen lacks. One request is on its way at a time, and after a
   failed one the next poll asks again. The kept board asks for none. */
export function askForDetails(): void {
  const session = currentSession();
  if (
    BoardStore.phase.value === "kept" ||
    BoardStore.detailRequest.value ||
    !session ||
    !DrawingStore.lists.value ||
    document.hidden
  )
    return;
  const view = viewsOf(session).find((candidate) =>
    lacksDetail(session, candidate),
  );
  if (!view?.detail) return;
  const key = viewKey(session.id, view);
  const asked = {
    sid: session.id,
    view,
    askedFor: detailStamp(session.id, view),
  };
  const failedBefore = BoardStore.detailFailures.value[key];
  BoardStore.detailRequest.value = asked;
  getJson(view.detail.url(session))
    .then((detail) => {
      if (!isDetail(detail)) throw new Error("the reply is not a detail");
      /* Not `asked`: reviewDetails() may have replaced it since. */
      const request = BoardStore.detailRequest.value ?? asked;
      put(BoardStore.details, key, { ...request, detail });
      drop(BoardStore.detailFailures, key);
    })
    .catch((error: unknown) => {
      put(BoardStore.detailsFailed, key, true);
      put(BoardStore.detailFailures, key, reasonOf(error));
    })
    .then(() => {
      BoardStore.detailRequest.value = null;
      const failure = BoardStore.detailFailures.value[key];
      const news = !failure || failure !== failedBefore;
      if (asked.sid === SelectionStore.sid.value && news) requestRedraw();
      askForDetails();
    });
}

function reasonOf(error: unknown): string {
  return error instanceof Error && error.message
    ? error.message
    : "the board gave no reason";
}

function isDetail(reply: unknown): reply is { stamp: string } {
  return !!reply && typeof (reply as { stamp?: unknown }).stamp === "string";
}

/* A detail can be newer than the summary it was asked for. It then counts as the summary's until
   that changes: `askedFor` is the stamp of the summary while it does, else null. */
export function reviewDetails(): void {
  for (const [key, held] of Object.entries(BoardStore.details.value)) {
    if (detailStamp(held.sid, held.view) === null)
      drop(BoardStore.details, key);
    else if (outdated(held))
      put(BoardStore.details, key, { ...held, askedFor: null });
  }
  const request = BoardStore.detailRequest.value;
  if (request && outdated(request))
    BoardStore.detailRequest.value = { ...request, askedFor: null };
}

function outdated(asked: {
  sid: string;
  view: ViewModule;
  askedFor: string | null;
}): boolean {
  return (
    asked.askedFor !== null &&
    detailStamp(asked.sid, asked.view) !== asked.askedFor
  );
}
