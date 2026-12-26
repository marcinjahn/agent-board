/* The page's frame: its root component in `.wrap`, and what `board.js` may ask of it. */

import { render } from "preact";

import { foldKeyHints } from "./components/key-hints.tsx";
import { Page, observeStartBar } from "./components/page.tsx";
import type { PageProps } from "./components/page.tsx";
import * as PhoneBar from "./components/phone-bar.tsx";
import * as SessionsList from "./components/sessions-list.tsx";
import type { MoreBelow } from "./components/sessions-list.tsx";
import { focusStartButton, startButtonHasFocus } from "./components/start-button.tsx";
import { readRail } from "./components/terminal-rail.tsx";
import { isInControlBar, markMenuOpen, placeControlBar } from "./control-bar.ts";
import { barStands, writeArrangement, writeBarHeight, writeSessionsOpen } from "./frame.ts";
import { chooseParts, closeControlView, handleValues } from "./layout.ts";
import { pageScript } from "./page-script.ts";
import { hasBesideTerminal } from "./sessions.ts";
import type { Arrangement, ControlParts, ShownViews } from "./rules/page-layout.ts";
import * as BoardStore from "./stores/board.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as StartFormStore from "./stores/start-form.ts";

export { cutAdjustment, cutStrandedAdjustment } from "./components/handle.tsx";
export { closePhonePanel } from "./components/open-on-phone.tsx";
export { mainScroll } from "./components/page.tsx";
export { mountPageState, readPageState, unmountPageState } from "./components/page-states.tsx";
export { barBottom, barHasFocus, barHeight, focusBarTitle } from "./components/phone-bar.tsx";
export { listScroll, revealNewCurrentTab } from "./components/sessions-list.tsx";
export { focusStartButton } from "./components/start-button.tsx";
export { focusRailButton } from "./components/terminal-rail.tsx";

let drawn: PageProps = {
  snapshot: null,
  bar: { views: null, menuUsable: false, title: null },
  barShown: false,
  menuOpen: false,
  startFormShown: false,
  timeLabels: 0,
  moreBelow: { overflows: false, below: null },
  note: "",
  handleValues: {},
  onListScroll: showRowsBelow,
  onListResize: fitSessionList,
  onBarTitle: toggleSessionsPage,
  onMenuButton: () => showSessionMenu(!LayoutStore.menuOpen.value),
  onOpenTerminal: openTerminal,
};

export function mountPage(): void {
  draw({});
  /* What sits above the terminal moves it, and its place in the page changes its room. */
  const aboveTerminal = new ResizeObserver(() => {
    measureBar();
    pageScript().placeStartForm();
    pageScript().rescaleTerminalSoon();
  });
  aboveTerminal.observe(PhoneBar.barElement());
  observeStartBar(aboveTerminal);
  /* A tap anywhere but on the session menu or its button closes it. */
  document.addEventListener("pointerdown", closeMenuBeside, true);
  document.addEventListener("keydown", closeMenuByKey);
}

/* Brings the frame up to date before it returns. */
export function drawPage(chosen: { arrangement: Arrangement; shown: ShownViews }): void {
  /* First, because the rows are laid out by it. */
  writeArrangement(chosen.arrangement, chosen.shown);
  writeSessionsOpen(LayoutStore.pageOpen.value);
  draw({
    snapshot: {
      ...chosen,
      ready: BoardStore.phase.value === "ready",
      sessions: SessionsList.readSessions(chosen.arrangement),
      besideTerminal: hasBesideTerminal(),
      pageOpen: LayoutStore.pageOpen.value,
      rail: chosen.shown.rail ? readRail() : null,
    },
  });
}

/* Has the note say what it now is to say; the caller keeps the place in the lists. */
export function drawNote(): void {
  draw({ note: BoardStore.note.value });
}

/* Shows the bar where the parts around the terminal include it, and puts the Control bar into its
   place. Gives those parts. */
export function drawParts(): ControlParts {
  const parts = chooseParts();
  draw({ barShown: parts.bar });
  if (!parts.bar) showSessionMenu(false);
  placeControlBar(barStands() ? PhoneBar.barElement() : null);
  return parts;
}

/* After the terminal of the session is there or gone, because the bar says what it does. */
export function drawBar(): void {
  draw({ bar: PhoneBar.readBar() });
}

/* Has the bar say anew what it says of the session, its terminal and the other sessions. */
export function drawBarTitle(): void {
  if (barStands()) draw({ bar: { ...drawn.bar, title: PhoneBar.readBarTitle() } });
}

export function measureBar(): void {
  writeBarHeight(PhoneBar.barHeight());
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

/* ---------- the sessions page, the session menu and the closed terminal ---------- */

function toggleSessionsPage(): void {
  if (LayoutStore.pageOpen.value) closeSessionsPage();
  else openSessionsPage();
}

function openSessionsPage(): void {
  showSessionMenu(false);
  LayoutStore.pageOpen.value = true;
  pageScript().redraw();
  focusSessionList();
}

export function closeSessionsPage(): void {
  if (!LayoutStore.pageOpen.value) return;
  LayoutStore.pageOpen.value = false;
  pageScript().redraw();
  PhoneBar.focusBarTitle({ preventScroll: true });
}

/* The session menu holds the Control bar: the terminal's state and the End session control. */
export function showSessionMenu(open: boolean): void {
  LayoutStore.menuOpen.value = open;
  markMenuOpen(open);
  draw({ menuOpen: open });
}

function closeMenuBeside({ target }: PointerEvent): void {
  if (!LayoutStore.menuOpen.value) return;
  if (target instanceof Node && (isInControlBar(target) || PhoneBar.isInMenuButton(target))) return;
  showSessionMenu(false);
}

function closeMenuByKey(event: KeyboardEvent): void {
  if (event.key !== "Escape" || !LayoutStore.menuOpen.value || event.defaultPrevented) return;
  event.preventDefault();
  showSessionMenu(false);
  PhoneBar.focusMenuButton();
}

function openTerminal(): void {
  closeControlView(false);
  pageScript().focusTerminalClose();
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
  foldKeyHints();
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
