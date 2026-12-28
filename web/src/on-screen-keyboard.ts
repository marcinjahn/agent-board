/* The on-screen keyboard: whether it is open, and what the page gives it. */

import { messageField } from "./components/message-box.tsx";
import { searchInput } from "./components/items-frame.tsx";
import { applyControlParts, rescaleTerminalSoon } from "./control-view.ts";
import { isInOverview } from "./cursor.ts";
import { writeCompactView, writeKeyboardUse } from "./frame.ts";
import { finePointer } from "./layout.ts";
import {
  drawParts,
  drawTogether,
  isInStartForm,
  measureBar,
  revealNewCurrentTab,
  showSessionMenu,
  standControlBar,
} from "./page.tsx";
import * as PageLayout from "./rules/page-layout.ts";
import * as LayoutStore from "./stores/layout.ts";
import * as TerminalStore from "./stores/terminal.ts";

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
    element === messageField() ||
    element === TerminalStore.terminal.value?.term.textarea
  );
}

/* The hidden field that a copy goes through does not count. */
function isTextEntry(element: Element): boolean {
  return (
    element === searchInput() ||
    isSessionField(element) ||
    (isTextField(element) && (isInOverview(element) || isInStartForm(element)))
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

/* Only on a touch screen, where a keyboard takes half the view. */
function followField(field: Element | null): void {
  const follows =
    !!field &&
    isTextEntry(field) &&
    !isSessionField(field) &&
    matchMedia("(pointer: coarse)").matches;
  followed = follows ? field : null;
}

function leaveField(): void {
  followed = null;
}

function showFollowedField(): void {
  if (!followed || followed !== document.activeElement) return;
  if (window.visualViewport && window.visualViewport.scale > 1) return;
  followed.scrollIntoView({ block: "center" });
}

function writeProperty(name: string, pixels: number | null | undefined): void {
  const root = document.documentElement.style;
  if (pixels === null || pixels === undefined) root.removeProperty(name);
  else root.setProperty(name, pixels + "px");
}

/* Without a place of their own the style sheet gives the page frame and the compact Control view
   the whole window. */
function writePlaces(inUse: boolean): void {
  const { visualViewport, innerWidth, innerHeight } = window;
  const frame = PageLayout.framePlace(inUse, visualViewport, innerHeight);
  writeProperty("--frame-top", frame?.top);
  writeProperty("--frame-height", frame?.height);
  const compact = PageLayout.compactPlace(inUse, visualViewport, innerHeight);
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

/* The one way in which the page takes up what the browser says of the visible viewport and the
   focus. iOS changes the measures late, without an event or not at all, so they are read again
   after a wait: when they are new, when the caller expects them to be late (`again`), and once the
   focus has left the last field. The readings end with one that finds nothing new. `waited` is for
   the reading at the end of that wait. The first measures count as settled. */
function readViewport({ again = false, waited = false } = {}): void {
  const seen = LayoutStore.viewportSeen.value;
  const measures: LayoutStore.ViewportMeasures = {
    width: window.innerWidth,
    height: visibleHeight(),
    top: window.visualViewport?.offsetTop ?? 0,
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
  if (
    changed ||
    again ||
    (leaving && LayoutStore.viewportRereading.value === null)
  )
    readAgainLater();

  writePlaces(inUse);
  updateKeyboard(measures);
  if (changed) showFollowedField();
  /* Coming to rest, or into use again, moves the page only where the visible viewport is not the
     whole window. */
  const moved =
    inUse !== wasInUse &&
    (measures.top !== 0 || measures.height !== window.innerHeight);
  if (changed || moved) rescaleTerminalSoon();
}

/* Works out again whether the on-screen keyboard is open and what for. When it opens or closes for
   the session, the compact view takes the parts it shows with or without the keyboard, and the
   session is resized to the room left once that has settled. The same goes for a keyboard that
   leaves too little for the bar or for more than the part being typed in, and for which part that
   is. A keyboard that is open for another field changes none of this. */
function updateKeyboard({ width, height }: LayoutStore.ViewportMeasures): void {
  const field = document.activeElement;
  const inMessage = field === messageField();
  const wasOpen = LayoutStore.keyboardUse.value === "session";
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
  const open = use === "session";
  const room = { keyboardOpen: open, visibleHeight: height };
  const low = PageLayout.lowWithKeyboard(room);
  const squeezed = PageLayout.squeezed(room);
  LayoutStore.keyboard.value = keyboard;
  LayoutStore.keyboardUse.value = use;
  writeKeyboardUse(use);
  LayoutStore.low.value = low;
  LayoutStore.squeezed.value = squeezed;
  LayoutStore.messageFocused.value = inMessage;
  if (
    open === wasOpen &&
    low === wasLow &&
    squeezed === wasSqueezed &&
    !(low && inMessage !== hadMessageFocus)
  )
    return;
  drawTogether(() => {
    showSessionMenu(false);
    applyControlParts(drawParts());
  });
  standControlBar();
  measureBar();
  revealNewCurrentTab();
  rescaleTerminalSoon();
}

/* A keyboard may come in several steps, so each of them brings the field into sight again, once the
   frame has its new height. */
function followSize(): void {
  readViewport({ again: true });
  showFollowedField();
}

function readNowAndLater(): void {
  readViewport({ again: true });
}

/* Follows the window, the visible viewport and the focus from here on, and first works out where
   the page stands. */
export function followKeyboard(): void {
  document.addEventListener("focusin", ({ relatedTarget }) => {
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
    if (target instanceof Element && target === document.activeElement)
      followField(target);
  });
  const byReader = { capture: true, passive: true };
  document.addEventListener("touchmove", leaveField, byReader);
  document.addEventListener("wheel", leaveField, byReader);
  finePointer.addEventListener("change", () => readViewport());
  window.addEventListener("resize", followSize);
  window.visualViewport?.addEventListener("resize", followSize);
  window.visualViewport?.addEventListener("scroll", readNowAndLater);
  window.addEventListener("pageshow", readNowAndLater);
  window.addEventListener("orientationchange", readNowAndLater);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) readNowAndLater();
  });
  readViewport();
}
