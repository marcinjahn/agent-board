/* The keyboard in the Overview: the cursor on its rows, the search field and what a key does
   there. */

import { tickAction } from "./board-changes.ts";
import { searchInput } from "./components/items-frame.tsx";
import {
  focusBesideTerminal,
  focusMessageBox,
  openControlOf,
} from "./control-opening.ts";
import { isTypedIn } from "./focus.ts";
import { changeFold } from "./folds.ts";
import { keyOf, refOf, rowOf } from "./item-place.ts";
import { openRow } from "./opened-row.ts";
import { isStored, itemEntryOf } from "./overview-lists.ts";
import { areaSeen, openRows } from "./place.ts";
import { redraw } from "./redraw.ts";
import { isStepRow } from "./rules/initiative-section.ts";
import * as ItemRules from "./rules/item-rules.ts";
import { isOpen } from "./rules/notification-rules.ts";
import * as DrawingStore from "./stores/drawing.ts";
import * as SelectionStore from "./stores/selection.ts";

export function isInOverview(element: Element | null): boolean {
  return !!element?.closest("#app");
}

function allRows(): HTMLElement[] {
  return [
    ...document.querySelectorAll<HTMLElement>(
      /* Not the copy of a row that is fading out. */
      "#app :is([data-item], [data-step]):not(.leaving *)",
    ),
  ];
}

/* The rows of items, phases and tasks that are not folded away, from top to bottom. */
export function rowsInSight(): HTMLElement[] {
  return openRows()
    .map(({ element }) => element)
    .filter(({ dataset }) => (dataset.item ?? dataset.step) !== undefined);
}

/* The row that `element` is in or belongs to: the button that unfolds a phase stands beside its
   row. */
function cursorRowOf(element: Element): HTMLElement | null {
  return (
    rowOf(element) ??
    element.parentElement?.querySelector<HTMLElement>(":scope > [data-step]") ??
    null
  );
}

function cursorKeyOf(row: HTMLElement): string {
  return row.dataset.step ?? keyOf(refOf(row));
}

export function followCursor(): void {
  document.addEventListener("focusin", ({ target }) => {
    const row = target instanceof Element ? cursorRowOf(target) : null;
    if (!row || !isInOverview(row)) return;
    SelectionStore.cursor.value = cursorKeyOf(row);
    markCursor();
  });
}

/* Exactly one row is in the tab order: the cursor, or the first row before there is one. */
export function markCursor(): void {
  const rows = rowsInSight();
  const stop =
    rows.find((row) => cursorKeyOf(row) === SelectionStore.cursor.value) ??
    rows[0];
  for (const row of allRows()) {
    const tabIndex = row === stop ? 0 : -1;
    if (row.tabIndex !== tabIndex) row.tabIndex = tabIndex;
  }
}

/* The browser centres a row that is out of view, which puts the title of one taller than the window
   above its edge. */
function focusRow(row: HTMLElement): void {
  row.focus();
  if (row.getBoundingClientRect().top < areaSeen().top)
    row.scrollIntoView({ block: "start" });
}

/* Says whether there is a row to focus. */
export function focusCursor(): boolean {
  const rows = rowsInSight();
  const target = rows.find((row) => row.tabIndex === 0) ?? rows[0];
  if (target) focusRow(target);
  return !!target;
}

/* Says whether there are rows to move among. */
function moveCursor(delta: 1 | -1, from: HTMLElement | null): boolean {
  if (!from) return focusCursor();
  const rows = rowsInSight();
  const next = rows[rows.indexOf(from) + delta];
  if (next) focusRow(next);
  return true;
}

/* What Enter presses on a row of a custom view. A row of the page's own is a button, which the
   browser presses. */
function linkOf(row: HTMLElement): HTMLElement | null {
  return row.querySelector<HTMLElement>("a[href]");
}

/* What Space does on a row of the page's own before the browser presses it: it goes straight to what
   the item asks for, and shows or hides the tasks of a phase. Says whether the key is done with. */
function actOn(row: HTMLElement): boolean {
  const lists = DrawingStore.lists.value;
  if (row.dataset.step !== undefined) {
    foldTasks(row, row.dataset.step);
    return true;
  }
  const of = refOf(row);
  const key = keyOf(of);
  const entry = lists && itemEntryOf(lists, key);
  if (!entry) return false;
  if (!isStored(entry)) {
    if (!entry.openable) return false;
    openControlOf(of.sid);
    return true;
  }
  const { item } = entry;
  if (!isOpen(item) || ItemRules.handedBack(item)) return false;
  if (item.kind === "action") {
    tickAction(of, true);
    return true;
  }
  if (item.kind !== "decision") return false;
  const first = ItemRules.options(item).length
    ? `opt-${of.id}-0`
    : `ans-${of.id}`;
  return openRow(
    { sid: of.sid, kind: "item", key },
    { by: "press", focus: first },
  );
}

/* Nothing where the step has no tasks. */
function foldTasks(element: HTMLElement, key: string): void {
  const lists = DrawingStore.lists.value;
  const step = lists?.initiative?.rows.find((entry) => entry.key === key)?.row;
  if (!lists?.initiative || !step || !isStepRow(step) || !step.foldable) return;
  const { view } = lists.initiative;
  changeFold(lists.sid, view, step.key, !step.open, element);
}

/* ---------- search ---------- */

export function setQuery(text: string): void {
  SelectionStore.query.value = text;
  redraw();
}

export function searchFocused(): void {
  SelectionStore.searchFocused.value = true;
}

/* A window that loses the focus leaves the field the page's focused element. The field may go once
   the focus has reached what takes it, which is when a redraw that waits is made up for. */
export function searchBlurred(field: HTMLInputElement): void {
  if (document.activeElement === field) return;
  SelectionStore.searchFocused.value = false;
  DrawingStore.renderDeferred.value = true;
}

/* The field heads the items, and the initiative has none. */
function searchFor(): void {
  const lists = DrawingStore.lists.value;
  if (lists?.place !== "items" || !lists.search) return;
  const field = searchInput();
  field?.focus();
  field?.select();
}

function takeSearchKey(event: KeyboardEvent): void {
  if (event.key === "Escape") {
    event.preventDefault();
    if (SelectionStore.query.value) setQuery("");
    focusCursor();
    /* There may be no row to go to. */
    if (document.activeElement === searchInput()) searchInput()?.blur();
  } else if (event.key === "ArrowDown" || event.key === "Enter") {
    event.preventDefault();
    const first = rowsInSight()[0];
    if (first) focusRow(first);
  }
}

/* ---------- keys ---------- */

/* Offers a key of the page to the Overview, and says whether it is done with: the view acted
   on it or leaves it to the field or command block it was pressed in. */
export function takeOverviewKey(event: KeyboardEvent): boolean {
  const target = event.target instanceof Element ? event.target : null;
  const row = target && cursorRowOf(target);

  if (isTypedIn(target)) {
    if (target === searchInput()) takeSearchKey(event);
    else if (event.key === "Escape") {
      if (row) row.focus();
      else target.blur();
    }
    return true;
  }

  /* In a command block the arrow keys scroll it. */
  if (
    target?.matches(".cmd pre, [data-scrolls]") &&
    event.key.startsWith("Arrow")
  )
    return true;

  switch (event.key) {
    case "/":
      event.preventDefault();
      searchFor();
      return true;
    case "j":
    case "ArrowDown":
      if (!moveCursor(1, row)) return false;
      event.preventDefault();
      return true;
    case "k":
    case "ArrowUp":
      if (!moveCursor(-1, row)) return false;
      event.preventDefault();
      return true;
    case "i":
      if (!focusBesideTerminal()) return false;
      event.preventDefault();
      return true;
    case "m":
      if (!focusMessageBox()) return false;
      event.preventDefault();
      return true;
    case "Enter": {
      const pressed = row && target === row ? linkOf(row) : null;
      pressed?.click();
      return !!pressed;
    }
    case " ":
      if (!(row instanceof HTMLButtonElement) || target !== row) return false;
      /* A key that is held must not go on to the row that took this one's place. */
      if (!event.repeat && !actOn(row)) return false;
      event.preventDefault();
      return true;
    case "Escape":
      if (row && target !== row) row.focus();
      else if (SelectionStore.query.value) setQuery("");
      else return false;
      return true;
  }
  return false;
}
