/* The keys of the page. One handler offers a key to the parts of the page in turn, and the first
   that takes it is the last. */

import { leaveEntry } from "./components/deploy-entry.tsx";
import { closePhonePanel } from "./components/open-on-phone.tsx";
import { focusBesideTerminal } from "./control-opening.ts";
import { takeOverviewKey } from "./cursor.ts";
import { closeDeployForm } from "./deploy-form.ts";
import { isTypedIn } from "./focus.ts";
import { closeControlView, closeSessions } from "./layout.ts";
import { closeMessageBox, openedBox } from "./message-opening.ts";
import { openSession } from "./open-session.ts";
import { leaveOpenedRow } from "./opened-row.ts";
import {
  closeSessionMenu,
  closeSettings,
  closeShortcuts,
  closeStartForm,
  closeUsage,
  isInStartForm,
  openShortcuts,
  showStartForm,
} from "./page.tsx";
import { closePairing } from "./pairing-screen.ts";
import { scrollPaneByKey } from "./pane-scroll.ts";
import { closeResumeSheet } from "./session-pausing.ts";
import { endChord } from "./rules/page-layout.ts";
import { placeOfKey } from "./rules/places.ts";
import { placeFacts } from "./session-places.ts";
import { hasBesideTerminal, listInSight, sessionRows } from "./sessions.ts";
import * as AddressStore from "./stores/addresses.ts";
import * as BoardStore from "./stores/board.ts";
import * as DeploysStore from "./stores/deploys.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as OpenedStore from "./stores/opened.ts";
import * as PairingStore from "./stores/pairing.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as ControlsStore from "./stores/session-controls.ts";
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
  if (ControlsStore.resumeSheet.value !== null) {
    if (escape) take(event, closeResumeSheet);
    return;
  }
  if (DeploysStore.asking.value) {
    if (escape) take(event, closeDeployForm);
    return;
  }
  if (PairingStore.pairingScreen.value) {
    if (escape) take(event, closePairing);
    return;
  }
  if (LayoutStore.settingsOpen.value) {
    if (escape) take(event, leaveSettings);
    /* The other keys are for the settings' own controls. */
    return;
  }
  if (LayoutStore.usageOpen.value) {
    if (escape) take(event, closeUsage);
    return;
  }
  if (LayoutStore.shortcutsOpen.value) {
    if (escape) take(event, closeShortcuts);
    return;
  }
  const entryOpen = DeploysStore.opened.value !== null;
  if (OpenedStore.opened.value || entryOpen) {
    if (escape) take(event, entryOpen ? leaveEntry : leaveOpenedRow);
    /* The Space that opened the sheet, held on, must not press what has the focus there. */
    if (event.key === " " && event.repeat && !isTypedIn(target))
      event.preventDefault();
    /* The other keys are for the sheet's own controls. */
    return;
  }
  /* An Escape that ends the composing of a character is the keyboard's own. */
  if (escape && !event.isComposing && target && openedBox()?.contains(target))
    return take(event, () => closeMessageBox("button"));
  if (target?.closest("#control")) return offerControlKey(event, target);
  if (escape && StartFormStore.start.value.form === "shown")
    return take(event, closeStartForm);
  if (isInStartForm(target)) return;
  if (event.ctrlKey || event.metaKey || event.altKey) {
    if (endChord(event)) scrollPaneByKey(event);
    return;
  }
  if (BoardStore.phase.value !== "loading") {
    if (!listInSight() && takeBoardKey(event)) return;
    if (!isTypedIn(target) && takePageKey(event)) return;
  }
  scrollPaneByKey(event);
}

/* The Control view keeps every key but those of the panes: its button that closes or opens a pane
   leaves the focus in it, and the key then undoes the press. The terminal takes its keys in a
   textarea of its own, so it counts as a field. */
function offerControlKey(event: KeyboardEvent, target: Element): void {
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (isTypedIn(target)) return;
  if (BoardStore.phase.value !== "loading") takePaneKey(event);
}

/* Offers a key to what is on screen of a session, if one is, and to the way to the next one. Says
   whether it is done with. */
function takeBoardKey(event: KeyboardEvent): boolean {
  if (!DeploysStore.chosen.value && takeOverviewKey(event)) return true;
  if (event.key === "h" || event.key === "ArrowLeft")
    take(event, () => stepSession(-1));
  else if (event.key === "l" || event.key === "ArrowRight")
    take(event, () => stepSession(1));
  else return false;
  return true;
}

/* Offers a key to what the page has whether or not a session is on screen, and to the places of the
   one that is. Says whether it is done with. */
function takePageKey(event: KeyboardEvent): boolean {
  if (event.key === "n") take(event, showStartForm);
  else if (event.key === "?" && LayoutStore.arrangement.value !== "phone")
    take(event, openShortcuts);
  else return takePaneKey(event) || takePlaceKey(event);
  return true;
}

/* The keys that close and open the two panes at the sides of the Overview. */
function takePaneKey(event: KeyboardEvent): boolean {
  if (LayoutStore.arrangement.value !== "desk") return false;
  const { control, controlRail, sessionsRail } = LayoutStore.shown.value;
  if (event.key === "[") take(event, () => closeSessions(!sessionsRail));
  else if (event.key === "]" && (control || controlRail))
    take(event, () => closeControlView(!controlRail));
  else return false;
  return true;
}

function takePlaceKey(event: KeyboardEvent): boolean {
  const sid = SelectionStore.sid.value;
  const place = sid === null ? null : placeOfKey(event.key, placeFacts(sid));
  if (sid === null || place === null) return false;
  take(event, () => {
    /* Beside the Overview the terminal is in view already, so its key goes there. */
    if (place === "control" && hasBesideTerminal()) focusBesideTerminal();
    else openSession(sid, place);
  });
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

/* Goes round at either end of the list. The deploys stand before the first session. */
function stepSession(delta: 1 | -1): void {
  const ids = sessionRows().map(({ session }) => session.id);
  const deploys = DeploysStore.chosen.value;
  if (ids.length < (deploys ? 1 : 2)) return;
  const at =
    SelectionStore.sid.value === null
      ? deploys && delta < 0
        ? 0
        : -1
      : ids.indexOf(SelectionStore.sid.value);
  const next = ids[(at + delta + ids.length) % ids.length];
  if (next !== undefined) openSession(next);
}
