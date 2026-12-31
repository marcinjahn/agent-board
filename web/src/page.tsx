/* The page's frame: its root component in `.wrap`, and what other modules may ask of it. */

import { effect, untracked } from "@preact/signals";
import { render } from "preact";

import {
  focusTerminalClose,
  observeControlBar,
} from "./components/control-bar.tsx";
import { controlHasFocus } from "./components/control-view.tsx";
import type { ControlSnapshot } from "./components/control-view.tsx";
import type { OverviewSnapshot } from "./components/overview.tsx";
import {
  Page,
  observeStartBar,
  sessionsColumnHasFocus,
} from "./components/page.tsx";
import type { PageProps } from "./components/page.tsx";
import { pauseAllHasFocus } from "./components/pause-all.tsx";
import * as PhoneBar from "./components/phone-bar.tsx";
import { placesRowHasFocus } from "./components/places-bar.tsx";
import { readRowValues } from "./components/row-values.ts";
import { withNothingAsked } from "./components/session-menu.tsx";
import type { MenuSnapshot } from "./components/session-menu.tsx";
import * as SessionsList from "./components/sessions-list.tsx";
import type { MoreBelow } from "./components/sessions-list.tsx";
import {
  focusSessionsClose,
  focusSessionsOpen,
} from "./components/sessions-rail.tsx";
import {
  focusSettingsButton,
  settingsButtonHasFocus,
} from "./components/settings-button.tsx";
import {
  focusStartButton,
  startButtonHasFocus,
} from "./components/start-button.tsx";
import { focusStartForm, isInStartForm } from "./components/start-form.tsx";
import {
  focusRailButton,
  terminalRailHasFocus,
} from "./components/terminal-rail.tsx";
import { usageLineHasFocus } from "./components/usage-line.tsx";
import {
  observeUsageStrip,
  usageStripHasFocus,
} from "./components/usage-strip.tsx";
import { rescaleTerminalSoon } from "./control-view.ts";
import { closeDeployForm } from "./deploy-form.ts";
import { focusIfSeen, isFocusLost } from "./focus.ts";
import { barStands, writeArrangement, writeBarHeight } from "./frame.ts";
import {
  chooseParts,
  closeControlView,
  closeSessions,
  handleValues,
  leaveControlView,
} from "./layout.ts";
import { closeMessageBox, closeUnfitBox } from "./message-opening.ts";
import { leaveSession } from "./open-session.ts";
import { closeEntry } from "./opened-deploy.ts";
import { closeOpenedRow, leaveOpenedRow } from "./opened-row.ts";
import { readOverviewMessage } from "./overview-message.ts";
import { tellHistory } from "./page-history.ts";
import { closePairing, openPairing } from "./pairing-screen.ts";
import { leaveSettings } from "./page-keys.ts";
import {
  scrollOverviewByWheel,
  scrollPaneByWheel,
  scrollPaneToTop,
} from "./pane-scroll.ts";
import { readPauseAll } from "./pause-all.ts";
import { giveBackFootRoom, keepPlace, measureFoot } from "./place.ts";
import { currentSession, hasBesideTerminal, listInSight } from "./sessions.ts";
import type {
  Arrangement,
  ControlParts,
  ShownViews,
} from "./rules/page-layout.ts";
import type { Overlay } from "./rules/page-history.ts";
import { sessionsRail } from "./rules/sessions-rail.ts";
import { takeOver } from "./rules/unchanged.ts";
import { standingParts } from "./rules/usage-strip.ts";
import { closeResumeSheet } from "./session-pausing.ts";
import { placesOnScreen } from "./session-places.ts";
import type { PlacesOnScreen } from "./session-places.ts";
import * as StartForm from "./start-form.ts";
import type { StartRequest } from "./start-form.ts";
import * as AddressStore from "./stores/addresses.ts";
import * as BoardStore from "./stores/board.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as MachineStore from "./stores/machine.ts";
import * as SelectionStore from "./stores/selection.ts";
import * as StartFormStore from "./stores/start-form.ts";
import * as UsageStore from "./stores/usage.ts";

export { cutAdjustment, cutStrandedAdjustment } from "./components/handle.tsx";
export { mainScroll, pagePane } from "./components/page.tsx";
export {
  barBottom,
  barHeight,
  focusBackButton,
} from "./components/phone-bar.tsx";
export {
  overviewFootHeight,
  overviewFootRoom,
} from "./components/overview-foot.tsx";
export { placesBarRoom } from "./components/places-bar.tsx";
export {
  listScroll,
  revealNewCurrentTab,
} from "./components/sessions-list.tsx";
export { isInStartForm } from "./components/start-form.tsx";
export { focusRailButton } from "./components/terminal-rail.tsx";

/* Before the first redraw. */
const NO_CONTROL: ControlSnapshot = {
  shown: false,
  hint: "",
  attachName: "",
  live: false,
  state: { text: "", mark: null },
  keys: null,
  ending: false,
  beside: false,
  messageBox: true,
  messageSid: null,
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
  overview: null,
  rowValues: readRowValues(),
  control: NO_CONTROL,
  barTitle: null,
  barShown: false,
  menu: null,
  compact: false,
  settingsOpen: false,
  shortcutsOpen: false,
  usageOpen: false,
  startFormShown: false,
  keyboardOpen: false,
  resourcesStand: true,
  timeLabels: 0,
  moreBelow: { overflows: false, below: null },
  note: "",
  handleValues: {},
  onListScroll: showRowsBelow,
  onListResize: showRowsBelow,
  onFootResize: () => measureFoot(),
  onFootWheel: (event) => scrollOverviewByWheel(event),
  onOverviewScroll: () => giveBackFootRoom(),
  onBack: () => leaveSession(),
  onBarName: () => scrollPaneToTop(),
  onBarWheel: (event) => scrollPaneByWheel(event),
  onToggleMenu: toggleSessionMenu,
  onCloseMenu: closeSessionMenu,
  onSettingsEscape: () => leaveSettings(),
  onCloseSettings: closeSettings,
  onCloseShortcuts: closeShortcuts,
  onCloseOpenedRow: () => closeOpenedRow(),
  onOpenedRowEscape: () => leaveOpenedRow(),
  onShortcutsFromSettings: openShortcutsFromSettings,
  onPairFromSettings: openPairingFromSettings,
  onOpenSettings: openSettings,
  onOpenUsage: openUsage,
  onCloseUsage: closeUsage,
  onOpenTerminal: openTerminal,
  onOpenSessions: openSessions,
  onCloseSessions: closeSessionsPane,
  onStartButton: pressStartButton,
  onCloseStartForm: closeStartForm,
  onStart: startSession,
};

export function mountPage(): void {
  draw({});
  /* What sits above the terminal moves it, and its place in the page changes its room. */
  const aboveTerminal = new ResizeObserver(() => {
    measureBar();
    rescaleTerminalSoon();
  });
  aboveTerminal.observe(PhoneBar.barElement());
  observeUsageStrip(aboveTerminal);
  observeStartBar(aboveTerminal);
  observeControlBar(aboveTerminal);
  followResources();
}

/* The strip and the line go only once the server is known to tell nothing of either part, and come
   back when it does. The view they open goes with them. */
function followResources(): void {
  effect(() => {
    const { usage, machine } = standingParts(
      UsageStore.usage.value,
      MachineStore.machine.value,
    );
    const resourcesStand = usage || machine;
    if (resourcesStand === drawn.resourcesStand) return;
    untracked(() => {
      keepPlace(() => draw({ resourcesStand }));
      /* After the redraw: the focus must not go back to what has just left the page. */
      if (!resourcesStand) closeUsage();
    });
  });
}

/* Brings the frame up to date before it returns. */
export function drawPage(chosen: {
  arrangement: Arrangement;
  shown: ShownViews;
}): void {
  /* First, because the rows are laid out by it. */
  writeArrangement(chosen.arrangement, chosen.shown);
  /* Another arrangement has the session's menu in another form and place. */
  if (chosen.arrangement !== drawn.snapshot?.arrangement) closeSessionMenu();
  const sessions = SessionsList.readSessions(chosen.arrangement);
  draw({
    snapshot: {
      ...chosen,
      ready: BoardStore.phase.value !== "loading",
      sessions,
      besideTerminal: hasBesideTerminal(),
      listInSight: listInSight(),
      sessionsRail: chosen.shown.sessionsRail
        ? sessionsRail(sessions.tabs)
        : null,
      pauseAll: readPauseAll(),
      places: readPlaces(),
      message: readOverviewMessage(chosen.shown),
    },
  });
}

function readPlaces(): PlacesOnScreen | null {
  const session =
    BoardStore.phase.value !== "loading" ? currentSession() : undefined;
  return session ? placesOnScreen(session) : null;
}

/* The header with the custom views and the items, or what stands in their place. */
export function drawOverview(overview: OverviewSnapshot): void {
  draw({ overview });
}

/* Another header or other lists in place of those on screen, with all else as it is. */
export function changeOverview(
  change: Partial<Pick<OverviewSnapshot, "header" | "lists">>,
): void {
  if (drawn.overview) draw({ overview: { ...drawn.overview, ...change } });
}

/* What the rows show of the user's doing: what is copied, typed or was not saved. */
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

/* Shows the bar where the parts around the terminal include it, and the usage strip while no
   on-screen keyboard takes its room, and gives those parts. */
export function drawParts(): ControlParts {
  const parts = chooseParts();
  draw({
    barShown: parts.bar,
    compact: LayoutStore.compact.value,
    keyboardOpen: LayoutStore.keyboardUse.value !== null,
  });
  return parts;
}

/* Changes what the session's menu holds, and says whether anything of it is new. The menu of
   another session, or of one that is live no more, does not stay open. */
export function drawMenu(menu: MenuSnapshot | null): boolean {
  const stays =
    !!menu?.usable &&
    menu.sid === drawn.menu?.sid &&
    (menu.live || !drawn.menu.live);
  if (!stays && LayoutStore.menuOpen.value) {
    closeSessionMenu();
    /* It was read while the menu was open. */
    menu = menu && withNothingAsked(menu);
  }
  const changed = JSON.stringify(menu) !== JSON.stringify(drawn.menu);
  if (changed) draw({ menu });
  return changed;
}

/* Has the bar say anew what it says of the session, its terminal and the other sessions. */
export function drawBar(): void {
  const barTitle = PhoneBar.readBarTitle();
  if (JSON.stringify(barTitle) !== JSON.stringify(drawn.barTitle))
    draw({ barTitle });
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
  closeUnfitBox(drawn.snapshot, drawn.control);
  render(<Page {...drawn} />, wrap);
}

/* To be called when the message box was opened or closed: it stands so once this returns. */
export function drawMessageBox(): void {
  draw({});
}

/* Whether the state of a session with a row is another than when the page was last drawn. */
export function sessionStatesChanged(): boolean {
  return SessionsList.tabStates() !== drawn.snapshot?.sessions.states;
}

/* ---------- the session's menu and the closed terminal ---------- */

/* The menu follows the store by itself, so that opening it draws nothing else. */
function toggleSessionMenu(): void {
  if (LayoutStore.menuOpen.value) return closeSessionMenu();
  if (LayoutStore.arrangement.value === "phone") {
    closeMessageBox("nowhere");
    tellHistory({ what: "opened", over: "sheet" });
  }
  LayoutStore.menuOpen.value = true;
}

export function closeSessionMenu(): void {
  if (!LayoutStore.menuOpen.value) return;
  putSessionMenuAway();
  tellHistory({ what: "closed", over: "sheet" });
}

/* Closes the menu, which forgets what it asked and said, and leaves its history entry as it is. */
function putSessionMenuAway(): void {
  LayoutStore.menuOpen.value = false;
  SelectionStore.confirmArchive.value = null;
  SelectionStore.archiveFailed.value = null;
  SelectionStore.tagFailed.value = null;
  SelectionStore.windowSaid.value = null;
  const menu = drawn.menu && withNothingAsked(drawn.menu);
  if (menu !== drawn.menu) draw({ menu });
}

function openTerminal(): void {
  closeControlView(false);
  focusTerminalClose();
}

/* ---------- the panes that close ---------- */

/* The focus is moved by hand, because iOS gives a tapped button none that could be followed. */
function openSessions(): void {
  closeSessions(false);
  focusSessionsClose();
}

function closeSessionsPane(): void {
  closeSessions(true);
  focusSessionsOpen();
}

/* To be called before a redraw; what it returns, after. A pane that closes or opens with the focus
   in it takes the focused element off the page, so the focus goes to the button that brings the
   pane back, or closes it again. The usage goes with the layout too, and closing its view may just
   have given the focus back to it. */
export function rememberPaneFocus(): () => void {
  const before = drawn.snapshot?.shown;
  const inSessions = sessionsColumnHasFocus();
  const inControl = controlHasFocus() || terminalRailHasFocus();
  const inUsage = usageStripHasFocus() || usageLineHasFocus();
  return () => {
    if (inUsage && isFocusLost())
      focusOwnSettingsButton({ preventScroll: true });
    const now = drawn.snapshot?.shown;
    if (!before || !now) return;
    if (inSessions && now.sessionsRail !== before.sessionsRail)
      (now.sessionsRail ? focusSessionsOpen : focusSessionsClose)();
    if (inControl && now.controlRail !== before.controlRail)
      (now.controlRail ? focusRailButton : focusTerminalClose)();
  };
}

/* ---------- the board's settings ---------- */

/* What opened the settings and gets the focus back. */
let settingsOpener: HTMLElement | null = null;

/* The opener is handed in, because iOS gives a tapped button no focus. */
export function openSettings(opener: HTMLElement): void {
  settingsOpener = opener;
  /* Not closeSessionMenu(): the settings take over the entry of the menu they are opened from. */
  putSessionMenuAway();
  tellHistory({ what: "opened", over: "settings" });
  LayoutStore.settingsOpen.value = true;
  draw({ settingsOpen: true });
}

export function closeSettings(): void {
  if (!LayoutStore.settingsOpen.value) return;
  const opener = settingsOpener;
  hideSettings();
  tellHistory({ what: "closed", over: "settings" });
  const options = { preventScroll: true };
  if (!focusIfSeen(opener, options)) focusOwnSettingsButton(options);
}

/* Takes the settings off the page and leaves their history entry as it is. */
function hideSettings(): void {
  settingsOpener = null;
  /* Not closePhonePanel(), which would take the focus to that panel's button. */
  AddressStore.phoneOpen.value = false;
  LayoutStore.settingsOpen.value = false;
  draw({ settingsOpen: false });
}

function focusOwnSettingsButton(options: FocusOptions): void {
  if (focusSettingsButton(options)) return;
  if (barStands()) PhoneBar.focusBackButton(options);
}

/* ---------- the keyboard shortcuts ---------- */

/* What had the focus when they were opened and gets it back. */
let shortcutsOpener: Element | null = null;

export function openShortcuts(): void {
  shortcutsOpener = document.activeElement;
  tellHistory({ what: "opened", over: "sheet" });
  LayoutStore.shortcutsOpen.value = true;
  draw({ shortcutsOpen: true });
}

/* Not closeSettings(): the shortcuts take over the entry of the settings they are opened from. */
function openShortcutsFromSettings(): void {
  hideSettings();
  /* The row that was pressed is gone, so closing the shortcuts goes back to the settings button. */
  focusOwnSettingsButton({ preventScroll: true });
  openShortcuts();
}

/* As openShortcutsFromSettings(), for the pairing screen. */
function openPairingFromSettings(): void {
  hideSettings();
  focusOwnSettingsButton({ preventScroll: true });
  openPairing();
}

export function closeShortcuts(): void {
  if (!LayoutStore.shortcutsOpen.value) return;
  LayoutStore.shortcutsOpen.value = false;
  draw({ shortcutsOpen: false });
  tellHistory({ what: "closed", over: "sheet" });
  const opener = shortcutsOpener;
  shortcutsOpener = null;
  if (opener instanceof HTMLElement)
    focusIfSeen(opener, { preventScroll: true });
}

/* ---------- the view of all usage and of this PC ---------- */

/* What opened it and gets the focus back. */
let usageOpener: HTMLElement | null = null;

/* The opener is handed in, because iOS gives a tapped button no focus. */
export function openUsage(opener: HTMLElement): void {
  makeRoomForSheet();
  usageOpener = opener;
  LayoutStore.usageOpen.value = true;
  draw({ usageOpen: true });
}

export function closeUsage(): void {
  if (!LayoutStore.usageOpen.value) return;
  const opener = usageOpener;
  usageOpener = null;
  LayoutStore.usageOpen.value = false;
  draw({ usageOpen: false });
  tellHistory({ what: "closed", over: "sheet" });
  const options = { preventScroll: true };
  if (!focusIfSeen(opener, options)) focusOwnSettingsButton(options);
}

/* Closes whatever lies over the page, for something that is to be seen on it. */
export function closeSheets(): void {
  closeSettings();
  closeShortcuts();
  closeUsage();
  closeOpenedRow();
  closeEntry();
  closeResumeSheet();
  closeDeployForm();
  closePairing();
}

/* For a sheet that is about to open and never stands over another one. It takes over the history
   entry of the session's menu. */
export function makeRoomForSheet(): void {
  closeSheets();
  putSessionMenuAway();
  tellHistory({ what: "opened", over: "sheet" });
}

/* Closes what the user went back from. */
export function closeOverlays(overlays: readonly Overlay[]): void {
  if (overlays.includes("settings")) closeSettings();
  if (overlays.includes("sheet")) {
    closeSessionMenu();
    closeShortcuts();
    closeUsage();
    closeResumeSheet();
    closeDeployForm();
    closePairing();
  }
  if (overlays.includes("opened")) {
    closeOpenedRow();
    closeEntry();
  }
  if (overlays.includes("form") && StartFormStore.start.value.form === "shown")
    closeStartForm();
}

/* ---------- the start form ---------- */

function pressStartButton(): void {
  if (StartFormStore.start.value.form === "shown") closeStartForm();
  else showStartForm();
}

/* A form that was put aside comes back as it is; only a closed one is made anew. */
export function showStartForm(): void {
  tellHistory({ what: "opened", over: "form" });
  if (StartFormStore.start.value.form === "closed") {
    StartForm.openForm();
    drawStartForm();
  } else {
    revealStartForm();
    focusStartForm();
  }
}

function revealStartForm(): void {
  StartForm.setForm("shown");
  drawStartForm();
}

export function closeStartForm(): void {
  StartForm.closeForm();
  drawStartForm();
  tellHistory({ what: "closed", over: "form" });
  /* A form that came back over a session leaves no start button in sight. */
  if (!focusStartButton() && barStands()) PhoneBar.focusBackButton();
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
  tellHistory({ what: "formReturned" });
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

/* The row of the session `sid`, else the first one, else the start button, else the Settings
   button. */
export function focusSessionList(sid: string | null): void {
  if (!SessionsList.focusTab(sid) && !focusStartButton()) focusSettingsButton();
}

/* Whether a button of the bar or of the frame below the pane has the focus. */
export function barHasFocus(): boolean {
  return (
    PhoneBar.barHasFocus() ||
    placesRowHasFocus() ||
    (barStands() && (startButtonHasFocus() || pauseAllHasFocus()))
  );
}

/* Whether the sessions pane, as a list or as a rail, or a button that starts a session, pauses all of
   them or opens the settings has the focus. */
export function sessionListHasFocus(): boolean {
  return (
    sessionsColumnHasFocus() ||
    startButtonHasFocus() ||
    pauseAllHasFocus() ||
    settingsButtonHasFocus()
  );
}
