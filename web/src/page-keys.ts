/* The keys of the page. One handler offers a key to the parts of the page in turn, and the first
   that takes it is the last. */

import { closePhonePanel } from "./components/open-on-phone.tsx";
import { takeOverviewKey } from "./cursor.ts";
import { openSession } from "./open-session.ts";
import {
  closeSessionMenu,
  closeSessionsPage,
  closeSettings,
  closeStartForm,
  isInStartForm,
} from "./page.tsx";
import { scrollPaneByKey } from "./pane-scroll.ts";
import { tabbedSessions } from "./sessions.ts";
import * as AddressStore from "./stores/addresses.ts";
import * as BoardStore from "./stores/board.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";

export function followKeys(): void {
  document.addEventListener("keydown", offerKey);
}

function offerKey(event: KeyboardEvent): void {
  const target = event.target instanceof Element ? event.target : null;
  const escape = event.key === "Escape";
  if (escape && event.defaultPrevented) return;
  if (LayoutStore.menuOpen.value) {
    if (escape) take(event, closeSessionMenu);
    /* The other keys are for the menu's own controls. */
    return;
  }
  if (LayoutStore.settingsOpen.value) {
    if (escape) take(event, leaveSettings);
    /* The other keys are for the settings' own controls. */
    return;
  }
  if (LayoutStore.pageOpen.value) {
    if (escape) take(event, closeSessionsPage);
    /* The other keys act on what the sessions page covers. */
    return;
  }
  if (target?.closest("#control")) return;
  if (escape && StartFormStore.start.value.form === "shown")
    return take(event, closeStartForm);
  if (isInStartForm(target)) return;
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (BoardStore.phase.value === "ready" && takeBoardKey(event)) return;
  scrollPaneByKey(event);
}

/* Offers a key to what the board holds, and says whether it is done with. */
function takeBoardKey(event: KeyboardEvent): boolean {
  if (takeOverviewKey(event)) return true;
  if (event.key === "h" || event.key === "ArrowLeft")
    take(event, () => stepSession(-1));
  else if (event.key === "l" || event.key === "ArrowRight")
    take(event, () => stepSession(1));
  else return false;
  return true;
}

/* One step out of the settings, for Escape and for a browser that asks to close them without a key. */
export function leaveSettings(): void {
  if (AddressStore.phoneOpen.value) closePhonePanel();
  else closeSettings();
}

function take(event: KeyboardEvent, act: () => void): void {
  event.preventDefault();
  act();
}

/* Goes round at either end of the list. */
function stepSession(delta: 1 | -1): void {
  const ids = tabbedSessions().map((session) => session.id);
  if (ids.length < 2) return;
  const at =
    SelectionStore.sid.value === null
      ? -1
      : ids.indexOf(SelectionStore.sid.value);
  const next = ids[(at + delta + ids.length) % ids.length];
  if (next !== undefined) openSession(next);
}
