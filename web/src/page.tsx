/* The page's frame: its root component in `.wrap`, and what other modules may ask of it. */

import { render } from "preact";

import { focusTerminalClose } from "./components/control-bar.tsx";
import type { ControlSnapshot } from "./components/control-view.tsx";
import type { DecisionsSnapshot } from "./components/decisions-view.tsx";
import { Page, observeStartBar } from "./components/page.tsx";
import type { PageProps } from "./components/page.tsx";
import * as PhoneBar from "./components/phone-bar.tsx";
import { readRowValues } from "./components/row-values.ts";
import * as SessionsList from "./components/sessions-list.tsx";
import type { MoreBelow } from "./components/sessions-list.tsx";
import {
  focusSettingsButton,
  settingsButtonHasFocus,
} from "./components/settings-button.tsx";
import {
  focusStartButton,
  startButtonHasFocus,
} from "./components/start-button.tsx";
import {
  focusStartForm,
  isInStartForm,
  placeStartForm,
} from "./components/start-form.tsx";
import { readRail } from "./components/terminal-rail.tsx";
import {
  isInControlBar,
  markMenuOpen,
  placeControlBar,
} from "./control-bar.ts";
import { rescaleTerminalSoon } from "./control-view.ts";
import { focusIfSeen } from "./focus.ts";
import {
  barStands,
  writeArrangement,
  writeBarHeight,
  writeSessionsOpen,
} from "./frame.ts";
import {
  chooseParts,
  closeControlView,
  handleValues,
  leaveControlView,
} from "./layout.ts";
import { leaveSettings } from "./page-keys.ts";
import { keepPlace } from "./place.ts";
import { redraw } from "./redraw.ts";
import { hasBesideTerminal } from "./sessions.ts";
import type {
  Arrangement,
  ControlParts,
  ShownViews,
} from "./rules/page-layout.ts";
import { takeOver } from "./rules/unchanged.ts";
import * as StartForm from "./start-form.ts";
import type { StartRequest } from "./start-form.ts";
import * as AddressStore from "./stores/addresses.ts";
import * as BoardStore from "./stores/board.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as StartFormStore from "./stores/start-form.ts";

export { cutAdjustment, cutStrandedAdjustment } from "./components/handle.tsx";
export { mainScroll } from "./components/page.tsx";
export { barBottom, barHasFocus, barHeight } from "./components/phone-bar.tsx";
export {
  listScroll,
  revealNewCurrentTab,
} from "./components/sessions-list.tsx";
export { isInStartForm, placeStartForm } from "./components/start-form.tsx";
export { focusRailButton } from "./components/terminal-rail.tsx";

/* Before the first redraw. */
const NO_CONTROL: ControlSnapshot = {
  shown: false,
  hint: "",
  live: false,
  state: { text: "", mark: null },
  keys: null,
  end: null,
  beside: false,
  messageBox: true,
  keyRow: true,
  messageDrop: false,
  inputs: { connected: false, sending: false, preparing: false },
  takesImages: false,
  accept: "",
  status: { sentence: "", underWay: false, offersTextAlone: false },
  statusScrolls: false,
  pending: [],
  pendingRow: { hidden: true, over: false },
};

let drawn: PageProps = {
  snapshot: null,
  decisions: null,
  rowValues: readRowValues(),
  control: NO_CONTROL,
  bar: { views: null, menuUsable: false, title: null },
  barShown: false,
  menuOpen: false,
  settingsOpen: false,
  startFormShown: false,
  timeLabels: 0,
  moreBelow: { overflows: false, below: null },
  note: "",
  handleValues: {},
  onListScroll: showRowsBelow,
  onListResize: showRowsBelow,
  onBarTitle: toggleSessionsPage,
  onMenuButton: () => showSessionMenu(!LayoutStore.menuOpen.value),
  onSettingsEscape: () => leaveSettings(),
  onCloseSettings: closeSettings,
  onOpenSettings: openSettings,
  onOpenTerminal: openTerminal,
  onStartButton: pressStartButton,
  onCloseStartForm: closeStartForm,
  onStart: startSession,
};

export function mountPage(): void {
  draw({});
  /* What sits above the terminal moves it, and its place in the page changes its room. */
  const aboveTerminal = new ResizeObserver(() => {
    measureBar();
    placeStartForm();
    rescaleTerminalSoon();
  });
  aboveTerminal.observe(PhoneBar.barElement());
  observeStartBar(aboveTerminal);
  /* A tap anywhere but on the session menu or its button closes it. */
  document.addEventListener("pointerdown", closeMenuBeside, true);
}

/* Brings the frame up to date before it returns. */
export function drawPage(chosen: {
  arrangement: Arrangement;
  shown: ShownViews;
}): void {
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

/* The header with the custom views and the items, or what stands in their place. */
export function drawDecisions(decisions: DecisionsSnapshot): void {
  draw({ decisions });
}

/* Another header or other lists in place of those on screen, with all else as it is. */
export function changeDecisions(
  change: Partial<Pick<DecisionsSnapshot, "header" | "lists">>,
): void {
  if (drawn.decisions) draw({ decisions: { ...drawn.decisions, ...change } });
}

/* What the rows show of the user's doing: what is copied, folded, typed or was not saved. */
export function drawRowValues(): void {
  draw({});
}

/* Changes what the Control view shows, before it returns, and says whether anything of it is new. */
export function drawControl(change: Partial<ControlSnapshot>): boolean {
  const control = { ...drawn.control, ...change };
  const changed = (Object.keys(change) as (keyof ControlSnapshot)[]).some(
    (key) =>
      JSON.stringify(control[key]) !== JSON.stringify(drawn.control[key]),
  );
  if (changed) draw({ control });
  return changed;
}

/* What the Control view shows now. */
export function drawnControl(): ControlSnapshot {
  return drawn.control;
}

/* What the page says above the lists; "" for nothing. */
export function setNote(text: string): void {
  if (BoardStore.note.value === text) return;
  keepPlace(() => {
    BoardStore.note.value = text;
    draw({ note: text });
  });
}

/* Shows the bar where the parts around the terminal include it, and gives those parts. */
export function drawParts(): ControlParts {
  const parts = chooseParts();
  draw({ barShown: parts.bar });
  if (!parts.bar) showSessionMenu(false);
  return parts;
}

/* Puts the Control bar where the arrangement has it, once the bar is drawn. */
export function standControlBar(): void {
  placeControlBar(barStands() ? PhoneBar.barElement() : null);
}

/* Has the bar say anew what it says, a part of which is what the terminal does. */
export function drawBar(): void {
  changeBar(PhoneBar.readBar());
}

/* The same only for the session, its terminal and the other sessions. */
export function drawBarTitle(): void {
  if (barStands()) changeBar({ ...drawn.bar, title: PhoneBar.readBarTitle() });
}

function changeBar(bar: PhoneBar.BarSnapshot): void {
  if (JSON.stringify(bar) !== JSON.stringify(drawn.bar)) draw({ bar });
}

export function measureBar(): void {
  writeBarHeight(PhoneBar.barHeight());
}

/* Shows or hides the start form before it returns, and has the start button say so. */
function drawStartForm(): void {
  draw({ startFormShown: StartFormStore.start.value.form === "shown" });
}

/* Has all that shows a time say anew how long ago it was. */
export function drawTimeLabels(): void {
  draw({ timeLabels: drawn.timeLabels + 1 });
}

/* Tells assistive technology the values and limits of the handles on screen; one that is not keeps
   its last ones. */
export function drawHandleValues(): void {
  const before = drawn.handleValues;
  const values = {
    "sessions-handle":
      handleValues("sessions-handle") ?? before["sessions-handle"],
    divider: handleValues("divider") ?? before.divider,
  };
  if (JSON.stringify(values) !== JSON.stringify(before))
    draw({ handleValues: values });
}

let gathering = false;

/* Draws all that `gather` changes in one render, before it returns. Until then the page is as it
   was, so `gather` neither measures it nor asks what it holds. */
export function drawTogether<Result>(gather: () => Result): Result {
  if (gathering) return gather();
  gathering = true;
  let result: Result;
  try {
    result = gather();
  } finally {
    gathering = false;
  }
  renderPage();
  return result;
}

function draw(change: Partial<PageProps>): void {
  drawn = { ...drawn, ...change };
  if (!gathering) renderPage();
}

function renderPage(): void {
  const wrap = document.querySelector(".wrap");
  if (!wrap) throw new Error("index.html has no .wrap to mount the page in");
  drawn = { ...drawn, rowValues: takeOver(drawn.rowValues, readRowValues()) };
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
  redraw();
  focusSessionList();
}

export function closeSessionsPage(): void {
  if (!LayoutStore.pageOpen.value) return;
  LayoutStore.pageOpen.value = false;
  redraw();
  PhoneBar.focusBarTitle({ preventScroll: true });
}

/* The session menu holds the Control bar: the terminal's state and the End session control. */
export function showSessionMenu(open: boolean): void {
  LayoutStore.menuOpen.value = open;
  markMenuOpen(open);
  if (drawn.menuOpen !== open) draw({ menuOpen: open });
}

function closeMenuBeside({ target }: PointerEvent): void {
  if (!LayoutStore.menuOpen.value) return;
  if (
    target instanceof Node &&
    (isInControlBar(target) || PhoneBar.isInMenuButton(target))
  )
    return;
  showSessionMenu(false);
}

/* Closes the session menu for one who is at the keyboard. */
export function leaveSessionMenu(): void {
  showSessionMenu(false);
  PhoneBar.focusMenuButton();
}

function openTerminal(): void {
  closeControlView(false);
  focusTerminalClose();
}

/* ---------- the board's settings ---------- */

/* What opened the settings and gets the focus back. */
let settingsOpener: HTMLElement | null = null;

/* The opener is handed in, because iOS gives a tapped button no focus. */
export function openSettings(opener: HTMLElement): void {
  settingsOpener = opener;
  LayoutStore.settingsOpen.value = true;
  drawTogether(() => {
    showSessionMenu(false);
    draw({ settingsOpen: true });
  });
}

export function closeSettings(): void {
  if (!LayoutStore.settingsOpen.value) return;
  /* Not closePhonePanel(), which would take the focus to that panel's button. */
  AddressStore.phoneOpen.value = false;
  LayoutStore.settingsOpen.value = false;
  draw({ settingsOpen: false });
  const opener = settingsOpener;
  settingsOpener = null;
  const options = { preventScroll: true };
  if (focusIfSeen(opener, options) || focusSettingsButton(options)) return;
  if (barStands()) PhoneBar.focusBarTitle(options);
}

/* ---------- the start form ---------- */

/* On the sessions page the button leaves that page for the form. */
function pressStartButton(): void {
  const shown = StartFormStore.start.value.form === "shown";
  if (LayoutStore.pageOpen.value) {
    closeSessionsPage();
    if (!shown) showStartForm();
  } else if (shown) closeStartForm();
  else showStartForm();
}

/* A form that was put aside comes back as it is; only a closed one is made anew. */
function showStartForm(): void {
  if (StartFormStore.start.value.form === "closed") {
    StartForm.openForm();
    drawStartForm();
    placeStartForm();
  } else {
    revealStartForm();
    focusStartForm();
  }
}

function revealStartForm(): void {
  StartForm.setForm("shown");
  drawStartForm();
  placeStartForm();
}

export function closeStartForm(): void {
  StartForm.closeForm();
  drawStartForm();
  if (barStands()) PhoneBar.focusBarTitle();
  else focusStartButton();
}

/* Under the bar the form covers what a view or a session is chosen for, so a choice puts it
   aside. The focus is not left in it, where it would hold the on-screen keyboard open. */
export function hideStartForm(): void {
  if (StartFormStore.start.value.form !== "shown" || !barStands()) return;
  const focused = document.activeElement;
  if (focused instanceof HTMLElement && isInStartForm(focused)) focused.blur();
  StartForm.setForm("hidden");
  drawStartForm();
}

/* A form that was put aside comes back by itself when its start fails, over whatever the user went
   on to, which must not go on taking what is typed from under it. */
async function startSession(request: StartRequest): Promise<void> {
  const failed = await StartForm.submitStart(request);
  if (!failed || StartFormStore.start.value.form !== "hidden") return;
  revealStartForm();
  if (LayoutStore.parts.value?.form === "over") leaveControlView();
}

/* ---------- the list of sessions after a draw ---------- */

/* Puts the list back to `top`, brings the line at its lower edge up to date and shows the row of a
   newly selected session. */
export function settleSessionList(top: number): void {
  SessionsList.scrollListTo(top);
  showRowsBelow();
  SessionsList.revealNewCurrentTab();
}

function showRowsBelow(): void {
  SessionsList.showRowsBelow(drawMoreBelow);
}

function drawMoreBelow(change: Partial<MoreBelow>): void {
  const moreBelow = { ...drawn.moreBelow, ...change };
  if (JSON.stringify(moreBelow) !== JSON.stringify(drawn.moreBelow))
    draw({ moreBelow });
}

/* ---------- the focus in the list and on its buttons ---------- */

/* The selected session's row, else the first one, else the start button, else the Settings
   button. */
function focusSessionList(): void {
  if (!SessionsList.focusCurrentTab() && !focusStartButton())
    focusSettingsButton();
}

export function sessionListHasFocus(): boolean {
  return (
    SessionsList.listHasFocus() ||
    startButtonHasFocus() ||
    settingsButtonHasFocus()
  );
}
