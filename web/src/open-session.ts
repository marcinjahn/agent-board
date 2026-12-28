/* Going to a session: from the list, a notice, a key, or right after it was started. */

import { showFragment, showListAddress } from "./address.ts";
import { refresh } from "./board-reading.ts";
import { confirmEnd } from "./end-session.ts";
import {
  closeSessionMenu,
  closeStartForm,
  focusBackButton,
  focusSessionList,
  hideStartForm,
} from "./page.tsx";
import { redraw } from "./redraw.ts";
import { STARTING } from "./rules/fragment.ts";
import { placeOnEntering } from "./rules/places.ts";
import type { Place } from "./rules/places.ts";
import {
  followStarting,
  rememberPlace,
  rememberedPlace,
  selectNone,
  selectSession,
} from "./selected-session.ts";
import { startingName } from "./server.ts";
import { listInSight } from "./sessions.ts";
import { put } from "./stores/keyed.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";
import * as TapStore from "./stores/tap.ts";

/* Without a place the one remembered for the session applies. */
export function openSession(sid: string, place?: Place): void {
  const entered = listInSight();
  if (place) rememberPlace(sid, place);
  goTo({ sid, place: place ?? rememberedPlace(sid) });
  /* The row or the button that was pressed is off the page now. */
  if (entered) focusBackButton({ preventScroll: true });
}

/* From the row of the session. With one pane in sight that enters it at the same place each time;
   beside the list the remembered place applies. */
export function openFromList(sid: string): void {
  const starting = startingName(sid) !== null;
  openSession(sid, listInSight() ? placeOnEntering({ starting }) : undefined);
}

/* Leaves the session on screen for the sessions list, the level above it. */
export function leaveSession(): void {
  const left = SelectionStore.sid.value;
  goTo(null);
  focusSessionList(left);
}

/* Null goes to the sessions list. */
function goTo(target: { sid: string; place: Place } | null): void {
  TapStore.awaited.value = null;
  hideStartForm();
  if (target) {
    showFragment(target.sid, target.place);
    selectSession(target.sid, target.place);
  } else {
    showListAddress();
    selectNone();
  }
  /* Another session or place leaves the session menu and a pending confirmation behind. */
  closeSessionMenu();
  confirmEnd(null);
  redraw();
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
      closeStartForm();
      /* An ended session of the same name may still be on screen; its terminal is not this one's. */
      if (SelectionStore.sid.value === id) {
        selectNone();
        redraw();
      }
      put(StartFormStore.startsMade, id, { asked: started.asked });
      openSession(id);
      followStarting(null);
    });
}
