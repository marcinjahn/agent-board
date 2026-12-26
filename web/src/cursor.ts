/* The keyboard in the Decisions view: the cursor on its rows, the search field and what a key does
   there. */

import { save } from "./board-changes.ts";
import { searchInput } from "./components/items-frame.tsx";
import { focusBesideTerminal } from "./control-opening.ts";
import { openItems, setFold } from "./folds.ts";
import { keyOf, placeOf, refOf, rowOf } from "./item-place.ts";
import { areaSeen, isInSight } from "./place.ts";
import { redraw } from "./redraw.ts";
import * as NotificationRules from "./rules/notification-rules.ts";
import * as SelectionStore from "./stores/selection.ts";

export function isInDecisions(element: Element | null): boolean {
  return !!element?.closest("#app");
}

function allRows(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>("#app [data-item]")];
}

export function rowsInSight(): HTMLElement[] {
  return allRows().filter(isInSight);
}

export function followCursor(): void {
  document.addEventListener("focusin", ({ target }) => {
    const row = target instanceof Element ? rowOf(target) : null;
    if (!row || !isInDecisions(row)) return;
    SelectionStore.cursor.value = keyOf(refOf(row));
    markCursor();
  });
}

/* Exactly one row is in the tab order: the cursor, or the first row before there is one. */
export function markCursor(): void {
  const rows = rowsInSight();
  const stop = rows.find((row) => keyOf(refOf(row)) === SelectionStore.cursor.value) ?? rows[0];
  for (const row of allRows()) {
    const tabIndex = row === stop ? 0 : -1;
    if (row.tabIndex !== tabIndex) row.tabIndex = tabIndex;
  }
}

/* The rows to step onto from elsewhere. Folded items are opened when there is no other. */
function reachableRows(): HTMLElement[] {
  if (!rowsInSight().length) openItems();
  return rowsInSight();
}

/* The browser centres a row that is out of view, which puts the title of one taller than the window
   above its edge. */
function focusRow(row: HTMLElement): void {
  row.focus();
  if (row.getBoundingClientRect().top < areaSeen().top) row.scrollIntoView({ block: "start" });
}

export function focusCursor(): void {
  const rows = reachableRows();
  const target = rows.find((row) => row.tabIndex === 0) ?? rows[0];
  if (target) focusRow(target);
}

function moveCursor(delta: 1 | -1, from: HTMLElement | null): void {
  if (!from) return focusCursor();
  const rows = rowsInSight();
  const next = rows[rows.indexOf(from) + delta];
  if (next) focusRow(next);
}

/* Space on a row: tick an action, step into a decision's choices, or open the Control view from a
   mirrored item. */
function activate(row: HTMLElement): boolean {
  const control = row.querySelector<HTMLElement>("[data-open-control]");
  if (control) {
    control.click();
    return true;
  }
  const of = refOf(row);
  const { item } = placeOf(of);
  if (!item || !NotificationRules.isOpen(item)) return false;
  if (item.kind === "action") {
    const given = item.user && typeof item.user === "object" ? item.user : {};
    save(of, { done: !("done" in given && given.done) });
    return true;
  }
  if (item.kind === "decision") {
    setFold(of, true);
    row.querySelector<HTMLElement>("[data-choice]:not(:disabled)")?.focus();
    return true;
  }
  return false;
}

/* ---------- search ---------- */

export function setQuery(text: string): void {
  SelectionStore.query.value = text;
  redraw();
}

function searchFor(): void {
  openItems();
  searchInput()?.focus();
  searchInput()?.select();
}

function takeSearchKey(event: KeyboardEvent): void {
  if (event.key === "Escape") {
    event.preventDefault();
    if (SelectionStore.query.value) setQuery("");
    focusCursor();
  } else if (event.key === "ArrowDown" || event.key === "Enter") {
    event.preventDefault();
    const first = reachableRows()[0];
    if (first) focusRow(first);
  }
}

/* ---------- keys ---------- */

/* Offers a key of the page to the Decisions view, and says whether it is done with: the view acted
   on it or leaves it to the field or command block it was pressed in. */
export function takeDecisionsKey(event: KeyboardEvent): boolean {
  const target = event.target instanceof Element ? event.target : null;
  const row = target && rowOf(target);

  if (target instanceof HTMLInputElement && target.type !== "checkbox") {
    if (target === searchInput()) takeSearchKey(event);
    else if (event.key === "Escape" && row) row.focus();
    return true;
  }

  /* In a command block the arrow keys scroll it. */
  if (target?.matches(".cmd pre") && event.key.startsWith("Arrow")) return true;

  switch (event.key) {
    case "/":
      event.preventDefault();
      searchFor();
      return true;
    case "j":
    case "ArrowDown":
      event.preventDefault();
      moveCursor(1, row);
      return true;
    case "k":
    case "ArrowUp":
      event.preventDefault();
      moveCursor(-1, row);
      return true;
    case " ":
      if (!row || target !== row || !activate(row)) return false;
      event.preventDefault();
      return true;
    case "i":
      if (!focusBesideTerminal()) return false;
      event.preventDefault();
      return true;
    case "Enter": {
      const link = row && target === row ? row.querySelector<HTMLElement>("a[href]") : null;
      link?.click();
      return !!link;
    }
    case "Escape":
      if (row && target !== row) row.focus();
      else if (SelectionStore.query.value) setQuery("");
      else return false;
      return true;
  }
  return false;
}
