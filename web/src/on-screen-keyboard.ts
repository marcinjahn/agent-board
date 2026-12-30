/* The on-screen keyboard: whether it is open, and what the page gives it. */

import {
  controlHasFocus,
  controlMessageBox,
} from "./components/control-view.tsx";
import { searchInput } from "./components/items-frame.tsx";
import {
  overviewMessageBox,
  refitOverviewField,
} from "./components/overview-foot.tsx";
import {
  isMarkedForRoom,
  markSheetRoom,
  sheetAround,
} from "./components/sheet.tsx";
import { applyControlParts, rescaleTerminalSoon } from "./control-view.ts";
import { cssValue, writeProperty } from "./css-values.ts";
import { isInOverview } from "./cursor.ts";
import { drawnAs, writeCompactView, writeKeyboardUse } from "./frame.ts";
import { arrangementNow, finePointer, updateLayout } from "./layout.ts";
import { giveOwedFocus } from "./message-opening.ts";
import {
  drawParts,
  drawTogether,
  isInStartForm,
  measureBar,
  revealNewCurrentTab,
} from "./page.tsx";
import { keepPlace, measureFoot } from "./place.ts";
import * as PageLayout from "./rules/page-layout.ts";
import type { KeyboardUse } from "./rules/page-layout.ts";
import { placeSheet } from "./sheet-place.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as TerminalStore from "./stores/terminal.ts";

function isPinched(): boolean {
  return (window.visualViewport?.scale ?? 1) > 1;
}

/* What is seen of the page, which an on-screen keyboard over it takes from. */
export function visibleHeight(): number {
  return window.visualViewport
    ? window.visualViewport.height
    : window.innerHeight;
}

function isTextField(element: Element): boolean {
  return (
    element instanceof HTMLTextAreaElement ||
    (element instanceof HTMLInputElement && element.type === "text")
  );
}

/* The message box and the terminal's own textarea, which stand above the keyboard by themselves. */
function isSessionField(element: Element): boolean {
  return (
    element === controlMessageBox()?.field ||
    element === TerminalStore.terminal.value?.term.textarea
  );
}

/* The message box at the foot of the Overview. The keyboard is open for the page there, and no
   terminal is resized for it. */
function isFootField(element: Element): boolean {
  return element === overviewMessageBox()?.field;
}

/* The hidden field that a copy goes through does not count. */
function isTextEntry(element: Element): boolean {
  return (
    element === searchInput() ||
    isSessionField(element) ||
    isFootField(element) ||
    (isTextField(element) &&
      (isInOverview(element) || isInStartForm(element))) ||
    (opensKeyboard(element) && sheetAround(element) !== null)
  );
}

const TYPED_INPUTS = [
  "text",
  "search",
  "email",
  "url",
  "tel",
  "number",
  "password",
];

/* Any field a phone opens its keyboard for, wherever it stands. The hidden field that a copy goes
   through does not count. */
function opensKeyboard(element: EventTarget | null): boolean {
  if (element instanceof HTMLTextAreaElement)
    return !element.classList.contains("clipboard-buffer");
  if (element instanceof HTMLInputElement)
    return TYPED_INPUTS.includes(element.type);
  return element instanceof HTMLElement && element.isContentEditable;
}

/* The focused field that is brought back into sight whenever the keyboard changes what is seen.
   Null once the reader has scrolled, as their place then counts. */
let followed: Element | null = null;

/* The sheet whose field is typed in, from the focus until the page frame is at rest again, and what
   the browser and the page scroll to show the field, as it was before. `pane` is what scrolls in the
   sheet. */
type TypedSheet = {
  sheet: HTMLDialogElement;
  field: Element;
  pane: Element | null;
  paneTop: number;
  documentTop: number;
};

let typedSheet: TypedSheet | null = null;

/* The next reading of a sheet that follows the visible viewport, null once it rests, and when it is
   to rest. */
let nextFollowing: number | null = null;
let followsUntil = 0;

/* Only on a touch screen, where a keyboard takes half the view. The foot of the Overview stands on
   the frame's lower edge, so its field is in sight without being scrolled to. */
function isFollowed(field: Element | null): field is Element {
  return (
    !!field &&
    isTextEntry(field) &&
    !isSessionField(field) &&
    !isFootField(field) &&
    matchMedia("(pointer: coarse)").matches
  );
}

function followField(field: Element | null): void {
  followed = isFollowed(field) ? field : null;
}

/* The touches while a keyboard slides in are not the reader's way to another place. */
function leaveField(): void {
  if (nextFollowing === null) followed = null;
}

/* To be called at the focus, before anything is scrolled for it. The next field of the sheet keeps
   what was there before the first, as long as the keyboard stays. */
function typeInSheet(field: Element | null): void {
  const sheet = isFollowed(field) ? sheetAround(field) : null;
  if (!field || !sheet) {
    if (typedSheet && opensKeyboard(field)) {
      undoDocumentScroll(typedSheet);
      markSheetRoom(typedSheet.sheet, null);
      typedSheet = null;
    }
    return;
  }
  if (typedSheet && typedSheet.sheet !== sheet)
    markSheetRoom(typedSheet.sheet, null);
  if (typedSheet?.sheet === sheet && LayoutStore.keyboardUse.value !== null) {
    typedSheet.field = field;
  } else {
    const pane = scrollBoxAround(field);
    typedSheet = {
      sheet,
      field,
      pane,
      paneTop: pane?.scrollTop ?? 0,
      documentTop:
        typedSheet?.documentTop ?? document.documentElement.scrollTop,
    };
  }
  followViewport();
}

/* iOS scrolls the document for a focused field, whatever its `overflow`, and the page behind the
   sheet with it. */
function undoDocumentScroll({ documentTop }: TypedSheet): void {
  const root = document.documentElement;
  if (root.scrollTop !== documentTop)
    root.scrollTo({ top: documentTop, behavior: "instant" });
}

/* A sheet that has closed meanwhile starts anew when it opens again. */
function putBack(typed: TypedSheet): void {
  undoDocumentScroll(typed);
  if (typed.sheet.open && typed.pane) typed.pane.scrollTop = typed.paneTop;
  followed = null;
}

/* Gives the sheet typed in what it does about little height, and says whether that is new. Once the
   field has lost the focus, only a sheet that was marked stays so while the keyboard goes, which
   keeps its button under the finger that presses it. */
function markRoom(
  { sheet }: TypedSheet,
  { height, scale }: LayoutStore.ViewportMeasures,
  fieldFocused: boolean,
): boolean {
  const keyboardUp =
    LayoutStore.keyboardUse.value !== null ||
    (!fieldFocused && isMarkedForRoom(sheet));
  return markSheetRoom(
    sheet,
    keyboardUp && scale <= 1 ? PageLayout.sheetRoom(height) : null,
  );
}

/* Reads on each frame for a while, see KEYBOARD_FOLLOW_MS. */
function followViewport(): void {
  if (!typedSheet) return;
  followsUntil = performance.now() + PageLayout.KEYBOARD_FOLLOW_MS;
  nextFollowing ??= requestAnimationFrame(readOnFrame);
}

function readOnFrame(): void {
  nextFollowing = null;
  if (!typedSheet || performance.now() >= followsUntil) return;
  readViewport();
  nextFollowing = requestAnimationFrame(readOnFrame);
}

function showFollowedField(): void {
  if (!followed || followed !== document.activeElement) return;
  if (isPinched()) return;
  if (sheetAround(followed)) showInPane(followed);
  else if (drawnAs("desk")) centreInPane(followed);
  else followed.scrollIntoView({ block: "center" });
}

function showInPane(field: Element): void {
  const pane = scrollBoxAround(field);
  if (!pane) return;
  const label =
    field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement
      ? field.labels?.[0]
      : null;
  const distance = PageLayout.scrollToField(
    pane.getBoundingClientRect(),
    field.getBoundingClientRect(),
    label?.getBoundingClientRect() ?? null,
  );
  if (distance) pane.scrollBy({ top: distance, behavior: "instant" });
}

/* Scrolls what holds the field and nothing around it, so that the other panes stay as they are. */
function centreInPane(field: Element): void {
  const pane = scrollBoxAround(field);
  if (!pane) return;
  const inner = field.getBoundingClientRect();
  const outer = pane.getBoundingClientRect();
  pane.scrollBy({
    top: (inner.top + inner.bottom - outer.top - outer.bottom) / 2,
    behavior: "instant",
  });
}

function scrollBoxAround(element: Element): Element | null {
  let box = element.parentElement;
  while (box && !["auto", "scroll"].includes(getComputedStyle(box).overflowY))
    box = box.parentElement;
  return box;
}

/* By the window as it now is: the layout store takes up a new width only after this. */
function arrangementAndPointer() {
  return {
    arrangement: arrangementNow(),
    finePointer: finePointer.matches,
  };
}

/* What the safe areas take of the window's width. */
function sideInsets(): number {
  return ["--inset-left", "--inset-right"].reduce(
    (sum, name) => sum + (parseFloat(cssValue(name)) || 0),
    0,
  );
}

/* Without a place of their own the style sheet gives the page frame and the compact Control view
   the whole window. */
function writePlaces(
  inUse: boolean,
  { height, top, scale }: LayoutStore.ViewportMeasures,
): void {
  const { innerWidth, innerHeight } = window;
  const viewport = window.visualViewport && { height, offsetTop: top, scale };
  const follows = inUse && PageLayout.frameFollows(arrangementAndPointer());
  const frame = PageLayout.framePlace(follows, viewport, innerHeight);
  writeProperty("--frame-top", frame?.top);
  writeProperty("--frame-height", frame?.height);
  const compact = PageLayout.compactPlace(follows, viewport, innerHeight);
  writeProperty("--visible-top", compact?.top);
  writeProperty("--visible-height", compact?.height);
  LayoutStore.shortUpright.value = PageLayout.shortUpright({
    width: innerWidth,
    height: compact?.height ?? innerHeight,
  });
  writeCompactView();
}

/* No event says that the width and the height have stopped changing, so the timer's end reads them
   again. */
function startSettling(): void {
  clearTimeout(LayoutStore.viewportSettling.value ?? undefined);
  LayoutStore.viewportSettling.value = window.setTimeout(() => {
    LayoutStore.viewportSettling.value = null;
    readViewport();
  }, PageLayout.KEYBOARD_SETTLE_MS);
}

function readAgainLater(): void {
  clearTimeout(LayoutStore.viewportRereading.value ?? undefined);
  LayoutStore.viewportRereading.value = window.setTimeout(() => {
    LayoutStore.viewportRereading.value = null;
    readViewport({ waited: true });
  }, PageLayout.KEYBOARD_SETTLE_MS);
}

function viewportTop(): number {
  const { visualViewport } = window;
  const { scrollTop, clientHeight } = document.documentElement;
  if (!visualViewport) return 0;
  const { offsetTop, pageTop, height, scale } = visualViewport;
  if (!typedSheet || scale > 1) return offsetTop;
  return PageLayout.viewportTop({
    offsetTop,
    pageTop,
    scrollY: scrollTop,
    height,
    windowHeight: clientHeight,
  });
}

/* The one way in which the page takes up what the browser says of the visible viewport and the
   focus. iOS changes the measures late, without an event or not at all, so they are read again
   after a wait: when they are new, when the caller expects them to be late (`again`), and once the
   focus has left the last field. The readings end with one that finds nothing new. `waited` is for
   the reading at the end of that wait. The first measures count as settled.
   Whether the Control pane of a touch screen has the focus counts only at that last reading: its
   key row then comes and goes together with the keyboard, and the session is resized once for
   both. */
function readViewport({ again = false, waited = false } = {}): void {
  if (typedSheet && !isPinched()) undoDocumentScroll(typedSheet);
  const seen = LayoutStore.viewportSeen.value;
  const measures: LayoutStore.ViewportMeasures = {
    width: window.innerWidth,
    insets: sideInsets(),
    height: visibleHeight(),
    top: viewportTop(),
    scale: window.visualViewport?.scale ?? 1,
  };
  const resized =
    !!seen &&
    (seen.width !== measures.width || seen.height !== measures.height);
  const changed =
    resized ||
    (!!seen && (seen.top !== measures.top || seen.scale !== measures.scale));
  LayoutStore.viewportSeen.value = measures;
  if (resized) startSettling();

  const wasInUse = LayoutStore.frameInUse.value;
  const fieldFocused = opensKeyboard(document.activeElement);
  const inUse = PageLayout.frameInUse(wasInUse, {
    fieldFocused,
    waitOver: waited && !changed,
  });
  LayoutStore.frameInUse.value = inUse;
  const leaving = inUse && !fieldFocused;
  const refocused =
    PageLayout.touchPanes(arrangementAndPointer()) &&
    controlHasFocus() !== LayoutStore.controlFocused.value;
  const atRest = waited && !changed;
  if (
    changed ||
    again ||
    ((leaving || (refocused && !atRest)) &&
      LayoutStore.viewportRereading.value === null)
  )
    readAgainLater();
  const takesFocusUp = refocused && atRest;
  if (takesFocusUp) LayoutStore.controlFocused.value = controlHasFocus();

  const hadKeyboard = LayoutStore.keyboardUse.value !== null;
  writePlaces(inUse, measures);
  updateKeyboard(measures, takesFocusUp);
  const remarked = !!typedSheet && markRoom(typedSheet, measures, fieldFocused);
  placeSheet();
  if (changed || remarked) showFollowedField();
  /* After a blur only once the frame is at rest: until then the sheet stays under the finger that
     presses its button. */
  const dismissed =
    hadKeyboard && fieldFocused && LayoutStore.keyboardUse.value === null;
  if (typedSheet && !inUse) {
    /* The mark goes first: under it the pane may be no scroll box, and would ignore its place. */
    markSheetRoom(typedSheet.sheet, null);
    putBack(typedSheet);
    typedSheet = null;
  } else if (typedSheet && dismissed) putBack(typedSheet);
  /* Coming to rest, or into use again, moves the page only where the visible viewport is not the
     whole window. */
  const moved =
    inUse !== wasInUse &&
    (measures.top !== 0 || measures.height !== window.innerHeight);
  if (changed || moved) rescaleTerminalSoon();
  /* The safe areas may change after the window's own event, and the arrangement and the panes'
     widths go by them. */
  if (seen && seen.insets !== measures.insets) updateLayout();
  /* Last, because a focus that moves has all of this read once more. */
  giveOwedFocus();
}

/* Works out again whether the on-screen keyboard is open and what for. When it opens or closes for
   the session, the compact view takes the parts it shows with or without the keyboard, and the
   session is resized to the room left once that has settled. The same goes for a keyboard that
   leaves too little for the bar or for more than the part being typed in, and for which part that
   is. A keyboard that is open for another field changes none of this.
   On a touch screen with panes it does, whatever field it is open for, and so does the Control pane
   getting or losing the focus (`refocused`). The bars of the panes then go and come above what is
   read in the Overview, which stays in place. */
function updateKeyboard(
  { width, height }: LayoutStore.ViewportMeasures,
  refocused: boolean,
): void {
  const field = document.activeElement;
  const inMessage = !!field && field === controlMessageBox()?.field;
  const panes = PageLayout.touchPanes(arrangementAndPointer());
  const counts = (use: KeyboardUse | null) =>
    panes ? use !== null : use === "session";
  const wasOpen = counts(LayoutStore.keyboardUse.value);
  const wasLow = LayoutStore.low.value;
  const wasSqueezed = LayoutStore.squeezed.value;
  const hadMessageFocus = LayoutStore.messageFocused.value;
  const keyboard = PageLayout.nextKeyboard(LayoutStore.keyboard.value, {
    finePointer: finePointer.matches,
    textFocused: !!field && isTextEntry(field),
    width,
    visibleHeight: height,
    settled: LayoutStore.viewportSettling.value === null,
  });
  const use = PageLayout.keyboardUse({
    open: keyboard.open,
    sessionFocused: !!field && isSessionField(field),
  });
  const open = counts(use);
  const room = { keyboardOpen: open, visibleHeight: height };
  const low = PageLayout.lowWithKeyboard(room);
  const squeezed = PageLayout.squeezed(room);
  LayoutStore.keyboard.value = keyboard;
  LayoutStore.keyboardUse.value = use;
  writeKeyboardUse(use);
  /* The frame's height and what has the focus say how high the foot of the Overview is. */
  refitOverviewField();
  measureFoot();
  LayoutStore.low.value = low;
  LayoutStore.squeezed.value = squeezed;
  LayoutStore.messageFocused.value = inMessage;
  if (
    open === wasOpen &&
    low === wasLow &&
    squeezed === wasSqueezed &&
    !refocused &&
    !(low && inMessage !== hadMessageFocus)
  )
    return;
  const drawAnew = () => drawTogether(() => applyControlParts(drawParts()));
  if (panes) keepPlace(drawAnew);
  else drawAnew();
  measureBar();
  revealNewCurrentTab();
  rescaleTerminalSoon();
}

/* A keyboard may come in several steps, so each of them brings the field into sight again, once the
   frame has its new height. */
function followSize(): void {
  if (typedSheet) followField(typedSheet.field);
  followViewport();
  readViewport({ again: true });
  showFollowedField();
}

function readNowAndLater(): void {
  readViewport({ again: true });
}

function followOffset(): void {
  followViewport();
  readNowAndLater();
}

/* Follows the window, the visible viewport and the focus from here on, and first works out where
   the page stands. */
export function followKeyboard(): void {
  document.addEventListener("focusin", ({ relatedTarget }) => {
    typeInSheet(document.activeElement);
    readViewport();
    /* The focus given back after a copy is no move of the user's. */
    if (
      relatedTarget instanceof Element &&
      relatedTarget.classList.contains("clipboard-buffer")
    )
      return;
    followField(document.activeElement);
    showFollowedField();
  });
  /* During focusout the focus has not reached the next field yet. */
  document.addEventListener("focusout", ({ target }) => {
    const again = opensKeyboard(target);
    setTimeout(() => readViewport({ again }), 0);
  });
  /* A press on the field that has the focus can open the keyboard again without a focusin. */
  document.addEventListener("pointerdown", ({ target }) => {
    if (target instanceof Element && target === document.activeElement) {
      typeInSheet(target);
      followField(target);
    }
  });
  const byReader = { capture: true, passive: true };
  document.addEventListener("touchmove", leaveField, byReader);
  document.addEventListener("wheel", leaveField, byReader);
  finePointer.addEventListener("change", () => readViewport());
  window.addEventListener("resize", followSize);
  window.visualViewport?.addEventListener("resize", followSize);
  window.visualViewport?.addEventListener("scroll", followOffset);
  /* Only the document's own scroll comes here. */
  window.addEventListener("scroll", () => {
    if (typedSheet) readViewport();
  });
  window.addEventListener("pageshow", readNowAndLater);
  window.addEventListener("orientationchange", readNowAndLater);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) readNowAndLater();
  });
  readViewport();
}
