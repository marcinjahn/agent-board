/* What the user folds and unfolds in the Overview. */

import type { Signal } from "@preact/signals";

import { rowElement } from "./components/tracked-row.ts";
import { keyOf, rowKeyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import { drawRowValues } from "./page.tsx";
import { keepPlace } from "./place.ts";
import { redraw, requestRedraw } from "./redraw.ts";
import { searching } from "./search.ts";
import { sessionOf } from "./sessions.ts";
import * as DrawingStore from "./stores/drawing.ts";
import { drop, put } from "./stores/keyed.ts";
import * as Remembered from "./stores/remembered.ts";
import * as RowStore from "./stores/rows.ts";
import { framedView, termsFor } from "./view-frames.ts";
import * as Views from "./views.ts";
import type { ViewModule } from "./views.ts";

/* An item, to its title line. It is kept in memory only. */
export function setFold(of: ItemRef, open: boolean): void {
  keepPlace(() => {
    if (open) drop(RowStore.folded, keyOf(of));
    else put(RowStore.folded, keyOf(of), true);
    drawRowValues();
  });
}

/* The frame of the items. It lasts as long as the page. `header` is the one the user pressed; where
   the page opens the frame itself, there is none and the place is not kept. */
export function changeItemsFold(open: boolean, header?: Element): void {
  if (!searching()) RowStore.itemsFolded.value = !open;
  redraw({ keep: header ?? false });
}

/* The frame of the unread reports, in the same way. */
export function changeReportsFold(open: boolean, header: Element): void {
  if (!searching()) RowStore.reportsFolded.value = !open;
  redraw({ keep: header });
}

/* An unread report, to its full length or to its first lines. */
export function showWholeReport(of: ItemRef, whole: boolean): void {
  keepPlace(() => {
    if (whole) put(RowStore.wholeReports, keyOf(of), true);
    else drop(RowStore.wholeReports, keyOf(of));
    drawRowValues();
  });
  /* The end of a long report, where the button is, can be far below its start. */
  if (!whole) rowElement(rowKeyOf(of))?.scrollIntoView({ block: "nearest" });
}

/* A group of finished items, by the signal that keeps it, at a press of its header. */
export function changeFinishedFold(
  group: Signal<boolean>,
  open: boolean,
  header: Element,
): void {
  if (!searching()) group.value = open;
  redraw({ keep: header });
}

/* The same where the browser has opened the section by itself, as its search in the page does. The
   redraw is for the search field, which an open group brings. A section that a redraw opened or
   closed is told of here too, with nothing to change. */
export function rememberFinished(group: Signal<boolean>, open: boolean): void {
  if (group.value === open) return;
  group.value = open;
  requestRedraw();
}

export function openItems(): void {
  if (DrawingStore.lists.value && RowStore.itemsFolded.value)
    changeItemsFold(true);
}

/* A part of a custom view. `sid` is the session the row was drawn from, which may no longer be the
   selected one, `open` the opposite of what `header`, the pressed button, showed. A search has every
   fold open and remembers nothing. */
export function changeFold(
  sid: string,
  view: ViewModule,
  key: string,
  open: boolean,
  header: Element,
): void {
  const session = sessionOf(sid);
  const searched = termsFor(view).length > 0;
  const frame = session && !searched ? framedView(session, view) : null;
  const row = frame?.rows.find((candidate) => candidate.key === key);
  if (frame && row && "open" in row && row.open !== open) {
    put(
      Remembered.folds,
      view.name,
      Views.toggled(
        memoryOf(view),
        frame.scope,
        key,
        !!row.defaultOpen,
        "keepsChoice" in row && row.keepsChoice === true,
      ),
    );
    storeFolds(view, frame.scope);
  }
  redraw({ keep: header });
}

function memoryOf(view: ViewModule): Views.FoldMemory {
  return Remembered.folds.value[view.name] ?? [];
}

export function readStoredFolds(): void {
  for (const view of Views.registered())
    if (view.folds)
      put(
        Remembered.folds,
        view.name,
        Views.readFolds(Remembered.storedValue(view.folds)),
      );
}

/* Another tab may have stored folds of other scopes since this one read them. */
function storeFolds(view: ViewModule, scope: string): void {
  if (!view.folds) return;
  const stored = Remembered.storedValue(view.folds);
  if (stored !== null)
    put(
      Remembered.folds,
      view.name,
      Views.mergedFolds(Views.readFolds(stored), memoryOf(view), scope),
    );
  Remembered.storeValue(view.folds, Views.foldsText(memoryOf(view)));
}
