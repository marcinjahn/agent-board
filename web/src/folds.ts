/* What the user folds and unfolds in the Overview. */

import { focusRow } from "./components/tracked-row.ts";
import type { ItemEntry } from "./overview-lists.ts";
import { redraw } from "./redraw.ts";
import type { FinishedKey } from "./rules/item-groups.ts";
import { searching } from "./search.ts";
import { sessionOf } from "./sessions.ts";
import * as DrawingStore from "./stores/drawing.ts";
import { put } from "./stores/keyed.ts";
import * as Remembered from "./stores/remembered.ts";
import * as SelectionStore from "./stores/selection.ts";
import { framedView, termsFor } from "./view-frames.ts";
import * as Views from "./views.ts";
import type { ViewModule } from "./views.ts";
import * as DeploysStore from "./stores/deploys.ts";

/* One fold of finished things, at a press of `header`. It lasts until another session is selected.
   A search has it open and remembers nothing. */
export function changeFinishedFold(
  key: FinishedKey,
  open: boolean,
  header: Element,
): void {
  if (!searching()) {
    const opened = SelectionStore.finishedOpen;
    const others = opened.value.filter((other) => other !== key);
    opened.value = open ? [...others, key] : others;
  }
  redraw({ keep: header });
}

/* The fold of what has been deployed, at a press of `header`. */
export function changeDeployedFold(open: boolean, header: Element): void {
  DeploysStore.deployedOpen.value = open;
  redraw({ keep: header });
}

/* The older rows of a fold of finished things. They come where the pressed button was, so nothing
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
  const part = DrawingStore.lists.value?.parts.find(
    (other) => other.key === key,
  );
  return part?.kind === "finished" ? part.rows : [];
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
      Views.toggled(memoryOf(view), frame.scope, key, !!row.defaultOpen),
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
