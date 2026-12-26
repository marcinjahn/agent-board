/* The page's frame: its root component in `.wrap`, and what `board.js` may ask of it. */

import { render } from "preact";

import { Page } from "./components/page.tsx";
import type { PageProps } from "./components/page.tsx";
import * as SessionsList from "./components/sessions-list.tsx";
import type { MoreBelow } from "./components/sessions-list.tsx";
import { focusStartButton, startButtonHasFocus } from "./components/start-button.tsx";
import { writeArrangement } from "./frame.ts";
import { handleValues } from "./layout.ts";
import { pageScript } from "./page-script.ts";
import type { Arrangement, ShownViews } from "./rules/page-layout.ts";
import * as BoardStore from "./stores/board.ts";
import * as StartFormStore from "./stores/start-form.ts";

export { cutAdjustment, cutStrandedAdjustment } from "./components/handle.tsx";
export { observeStartBar } from "./components/page.tsx";
export { listOverflows, listScroll, revealNewCurrentTab } from "./components/sessions-list.tsx";
export { focusStartButton } from "./components/start-button.tsx";

let drawn: PageProps = {
  snapshot: null,
  startFormShown: false,
  timeLabels: 0,
  moreBelow: { overflows: false, below: null },
  handleValues: {},
  onListScroll: showRowsBelow,
  onListResize: fitSessionList,
};

export function mountPage(): void {
  draw({});
}

/* Brings the frame up to date before it returns. */
export function drawPage(chosen: { arrangement: Arrangement; shown: ShownViews }): void {
  /* First, because the rows are laid out by it. */
  writeArrangement(chosen.arrangement, chosen.shown);
  draw({
    snapshot: {
      ...chosen,
      ready: BoardStore.phase.value === "ready",
      sessions: SessionsList.readSessions(chosen.arrangement),
    },
  });
}

/* Has the start button say whether the start form is shown. */
export function drawStartButton(): void {
  draw({ startFormShown: StartFormStore.start.value.form === "shown" });
}

/* Has the rows say anew how long ago their state began. */
export function drawTimeLabels(): void {
  draw({ timeLabels: drawn.timeLabels + 1 });
}

/* Tells assistive technology the values and limits of the handles on screen; one that is not keeps
   its last ones. */
export function drawHandleValues(): void {
  const before = drawn.handleValues;
  const values = {
    "sessions-handle": handleValues("sessions-handle") ?? before["sessions-handle"],
    divider: handleValues("divider") ?? before.divider,
  };
  if (JSON.stringify(values) !== JSON.stringify(before)) draw({ handleValues: values });
}

function draw(change: Partial<PageProps>): void {
  const wrap = document.querySelector(".wrap");
  if (!wrap) throw new Error("index.html has no .wrap to mount the page in");
  drawn = { ...drawn, ...change };
  render(<Page {...drawn} />, wrap);
}

/* Whether the state of a session with a row is another than when the page was last drawn. */
export function sessionStatesChanged(): boolean {
  return SessionsList.tabStates() !== drawn.snapshot?.sessions.states;
}

/* ---------- the list of sessions after a draw ---------- */

/* Puts the list back to `top`, fits it into its room and shows the row of a newly selected
   session. */
export function settleSessionList(top: number): void {
  SessionsList.scrollListTo(top);
  fitSessionList();
  SessionsList.revealNewCurrentTab();
}

function fitSessionList(): void {
  pageScript().foldKeyHints();
  showRowsBelow();
}

function showRowsBelow(): void {
  SessionsList.showRowsBelow(drawMoreBelow);
}

function drawMoreBelow(change: Partial<MoreBelow>): void {
  const moreBelow = { ...drawn.moreBelow, ...change };
  if (JSON.stringify(moreBelow) !== JSON.stringify(drawn.moreBelow)) draw({ moreBelow });
}

/* ---------- the focus in the list and on the start button ---------- */

/* The selected session's row, else the first one, else the start button. */
export function focusSessionList(): void {
  if (!SessionsList.focusCurrentTab()) focusStartButton();
}

export function sessionListHasFocus(): boolean {
  return SessionsList.listHasFocus() || startButtonHasFocus();
}
