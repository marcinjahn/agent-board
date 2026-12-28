/* What the user folds and unfolds in the Overview. */

import { focusRow, rowElement } from "./components/tracked-row.ts";
import { keyOf, rowKeyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import type { ItemEntry } from "./overview-lists.ts";
import { drawRowValues } from "./page.tsx";
import { keepPlace } from "./place.ts";
import { redraw } from "./redraw.ts";
import type { FinishedKey } from "./rules/item-groups.ts";
import { searching } from "./search.ts";
import { sessionOf } from "./sessions.ts";
import * as DrawingStore from "./stores/drawing.ts";
import { drop, put } from "./stores/keyed.ts";
import * as Remembered from "./stores/remembered.ts";
import * as RowStore from "./stores/rows.ts";
import * as SelectionStore from "./stores/selection.ts";
import { framedView, termsFor } from "./view-frames.ts";
import * as Views from "./views.ts";
import type { ViewModule } from "./views.ts";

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

/* The finished end of the items, at a press of `header`. It lasts until another session is selected.
   A search has it open and remembers nothing. */
export function changeFinishedFold(open: boolean, header: Element): void {
  if (!searching()) SelectionStore.doneOpen.value = open;
  redraw({ keep: header });
}

/* The older rows of a section of the finished end. They come where the pressed button was, so nothing
   above them moves and there is no place to keep; the first of them takes the focus from it. */
export function showWholeSection(key: FinishedKey): void {
  const before = finishedRows(key).length;
  const whole = SelectionStore.finishedWhole;
  if (!whole.value.includes(key)) whole.value = [...whole.value, key];
  redraw({ keep: false });
  const first = finishedRows(key)[before];
  if (first) focusRow(first.key);
}

function finishedRows(key: FinishedKey): ItemEntry[] {
  const sections = DrawingStore.lists.value?.parts.flatMap((part) =>
    part.kind === "finished" ? part.sections : [],
  );
  return sections?.find((section) => section.key === key)?.rows ?? [];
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
