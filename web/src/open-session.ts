/* Going to a session: from the list, a notice, a key, or right after it was started. */

import { showFragment } from "./address.ts";
import { refresh } from "./board-reading.ts";
import { confirmEnd } from "./end-session.ts";
import {
  closeSessionsPage,
  closeStartForm,
  hideStartForm,
  setNote,
  showSessionMenu,
} from "./page.tsx";
import { redraw } from "./redraw.ts";
import type { View } from "./rules/page-layout.ts";
import { followStarting, rememberView, rememberedView, selectSession } from "./selected-session.ts";
import { STARTING } from "./server.ts";
import { put } from "./stores/keyed.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";

/* Without a view the one remembered for the session applies. */
export function openSession(sid: string, view?: View): void {
  hideStartForm();
  if (view) rememberView(sid, view);
  const shown = view || rememberedView(sid);
  showFragment(sid, shown);
  selectSession(sid, shown);
  /* Another session or view leaves the session menu and a pending confirmation behind. */
  showSessionMenu(false);
  confirmEnd(null);
  redraw();
  closeSessionsPage();
}

export function toggleEnded(): void {
  SelectionStore.showEnded.value = !SelectionStore.showEnded.value;
  redraw();
}

type StartedSession = {
  name: string;
  /** The directory asked for. */
  asked: string;
  warning: string;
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
        selectSession(null, "decisions");
        redraw();
      }
      put(StartFormStore.startsMade, id, { asked: started.asked, warning: started.warning });
      openSession(id);
      if (started.warning) setNote(started.warning);
      followStarting(null);
    });
}
