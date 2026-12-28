/* Going to a session: from the list, a notice, a key, or right after it was started. */

import { showFragment } from "./address.ts";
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
import type { View } from "./rules/page-layout.ts";
import { placeOnEntering, viewOf } from "./rules/places.ts";
import {
  followStarting,
  rememberView,
  rememberedView,
  selectSession,
} from "./selected-session.ts";
import { STARTING, startingName } from "./server.ts";
import { listInSight } from "./sessions.ts";
import { put } from "./stores/keyed.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";
import * as TapStore from "./stores/tap.ts";

/* Without a view the one remembered for the session applies. */
export function openSession(sid: string, view?: View): void {
  const entered = listInSight();
  if (view) rememberView(sid, view);
  goTo(sid, view || rememberedView(sid));
  /* The row or the button that was pressed is off the page now. */
  if (entered) focusBackButton({ preventScroll: true });
}

/* From the row of the session. With one pane in sight that enters it at the same place each time;
   beside the list the remembered view applies. */
export function openFromList(sid: string): void {
  const starting = startingName(sid) !== null;
  openSession(
    sid,
    listInSight() ? viewOf(placeOnEntering({ starting })) : undefined,
  );
}

/* Leaves the session on screen for the sessions list, the level above it. */
export function leaveSession(): void {
  const left = SelectionStore.sid.value;
  goTo(null, "overview");
  focusSessionList(left);
}

/* Null goes to the sessions list. */
function goTo(sid: string | null, view: View): void {
  TapStore.awaited.value = null;
  hideStartForm();
  showFragment(sid, view);
  selectSession(sid, view);
  /* Another session or view leaves the session menu and a pending confirmation behind. */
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
        selectSession(null, "overview");
        redraw();
      }
      put(StartFormStore.startsMade, id, { asked: started.asked });
      openSession(id);
      followStarting(null);
    });
}
