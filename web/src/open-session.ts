/* Going to a session, from the list, a notice, a key, or right after it was started, and to the
   deploys. */

import { refresh } from "./board-reading.ts";
import { confirmEnd } from "./end-session.ts";
import { openControlPane } from "./layout.ts";
import { closeOpenedRow } from "./opened-row.ts";
import { moveTo } from "./own-moves.ts";
import { tellHistory } from "./page-history.ts";
import {
  closeSessionMenu,
  closeStartForm,
  focusBackButton,
  focusSessionList,
  hideStartForm,
} from "./page.tsx";
import { redraw } from "./redraw.ts";
import { STARTING } from "./rules/fragment.ts";
import type { DeploysAddress } from "./rules/fragment.ts";
import { placeOnEntering } from "./rules/places.ts";
import type { Place } from "./rules/places.ts";
import {
  followStarting,
  rememberPlace,
  rememberedPlace,
  selectDeploys,
  selectNone,
  selectSession,
} from "./selected-session.ts";
import { startingName } from "./server.ts";
import { listInSight } from "./sessions.ts";
import { put } from "./stores/keyed.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";
import * as TapStore from "./stores/tap.ts";

const DEPLOYS_ADDRESS: DeploysAddress = { sid: null, entry: null };

/* Without a place the one remembered for the session applies. Going back does not return from it to
   what was on screen before. */
export function openSession(sid: string, place?: Place): void {
  goToSession("switched", sid, place);
}

/* From the row of the session. With one pane in sight that enters it at the same place each time;
   beside the list the remembered place applies. */
export function openFromList(sid: string): void {
  const starting = startingName(sid) !== null;
  goToSession(
    "entered",
    sid,
    listInSight() ? placeOnEntering({ starting }) : undefined,
  );
}

/* Leaves the session on screen for the sessions list, the level above it. */
export function leaveSession(): void {
  const left = SelectionStore.sid.value;
  goTo(null);
  /* The list is on screen by now, however long the browser takes to go back. */
  tellHistory({ what: "left" });
  focusSessionList(left);
}

function goToSession(
  what: "entered" | "switched",
  sid: string,
  place: Place = rememberedPlace(sid),
): void {
  const fromList = listInSight();
  rememberPlace(sid, place);
  tellHistory({ what, address: { sid, place, item: null } });
  goTo({ sid, place });
  /* The row or the button that was pressed is off the page now. */
  if (fromList) focusBackButton({ preventScroll: true });
}

/* From their row in the sessions list, or from the hub's own page. */
export function openDeploys(): void {
  const fromList = listInSight();
  tellHistory({ what: "entered", address: DEPLOYS_ADDRESS });
  goTo(DEPLOYS_ADDRESS);
  if (fromList) focusBackButton({ preventScroll: true });
}

/* From a notice of the deploys: with the sheet of the entry it was about, if it was about one. */
export function openNoticedDeploy(entry: string | null): void {
  const fromList = listInSight();
  const address: DeploysAddress = { sid: null, entry };
  tellHistory({ what: "switched", address });
  goTo(address);
  if (fromList) focusBackButton({ preventScroll: true });
}

/* Null goes to the sessions list. */
function goTo(
  target: { sid: string; place: Place } | DeploysAddress | null,
): void {
  moveTo(() => {
    TapStore.awaited.value = null;
    hideStartForm();
    if (!target) selectNone();
    else if (target.sid === null) selectDeploys(target.entry);
    else selectSession(target.sid, target.place);
    /* Another session or place leaves the session menu and a pending confirmation behind. */
    closeSessionMenu();
    confirmEnd(null);
    redraw();
    /* Beside the terminal the lists stay on screen, and with them the row that is open by itself. */
    closeOpenedRow();
  });
}

export function toggleEnded(): void {
  SelectionStore.showEnded.value = !SelectionStore.showEnded.value;
  redraw();
}

type StartedSession = {
  name: string;
  /** The directory asked for. */
  asked: string;
  generation: number;
};

/* Goes to the terminal of the session that the start form has just started, on screen before it
   registers, unless the form has been closed since it was open as `generation`. The board is asked
   first, as the terminal is connected only once the board lists the session. */
export function openStartingSession(started: StartedSession): void {
  refresh()
    .catch(() => {})
    .then(() => {
      if (started.generation !== StartFormStore.start.value.generation) return;
      const id = STARTING + started.name;
      /* Before the form closes, so that the session can take over the form's entry. */
      tellHistory({
        what: "started",
        address: { sid: id, place: rememberedPlace(id), item: null },
      });
      closeStartForm();
      /* An ended session of the same name may still be on screen; its terminal is not this one's. */
      if (SelectionStore.sid.value === id) {
        selectNone();
        redraw();
      }
      put(StartFormStore.startsMade, id, { asked: started.asked });
      openControlPane();
      openSession(id);
      followStarting(null);
    });
}
