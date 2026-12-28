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

/* The page frame of a phone and the compact Control view stand on the visible viewport. */
function followVisibleViewport(): void {
  const root = document.documentElement.style;
  root.setProperty(
    "--visible-top",
    (window.visualViewport?.offsetTop ?? 0) + "px",
  );
  root.setProperty("--visible-height", visibleHeight() + "px");
  const frame = PageLayout.framePlace(
    window.visualViewport,
    window.innerHeight,
  );
  root.setProperty("--frame-top", frame.top + "px");
  if (frame.height === null) root.removeProperty("--frame-height");
  else root.setProperty("--frame-height", frame.height + "px");
  LayoutStore.shortUpright.value = PageLayout.shortUpright({
    width: window.innerWidth,
    height: visibleHeight(),
  });
  writeCompactView();
}

/* Starts the settle time afresh when the window's width or the visible viewport's height is not
   what it was. No event says that they have stopped changing, so the timer's end works out the
   keyboard again. The first measures count as settled. */
function followViewportSize(width: number, height: number): void {
  const seen = LayoutStore.viewportSeen.value;
  LayoutStore.viewportSeen.value = { width, height };
  if (!seen || (seen.width === width && seen.height === height)) return;
  clearTimeout(LayoutStore.viewportSettling.value ?? undefined);
  LayoutStore.viewportSettling.value = window.setTimeout(() => {
    LayoutStore.viewportSettling.value = null;
    updateKeyboard();
  }, PageLayout.KEYBOARD_SETTLE_MS);
}

/* Works out again whether the on-screen keyboard is open and what for. When it opens or closes for
   the session, the compact view takes the parts it shows with or without the keyboard, and the
   session is resized to the room left once that has settled. The same goes for a keyboard that
   leaves too little for the bar or for more than the part being typed in, and for which part that
   is. A keyboard that is open for another field changes none of this. */
function updateKeyboard(): void {
  const width = window.innerWidth;
  const height = visibleHeight();
  followViewportSize(width, height);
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
  followVisibleViewport();
  updateKeyboard();
  showFollowedField();
}

/* Follows the window, the visible viewport and the focus from here on, and first works out where
   the page stands. */
export function followKeyboard(): void {
  document.addEventListener("focusin", ({ relatedTarget }) => {
    updateKeyboard();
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
  document.addEventListener("focusout", () => setTimeout(updateKeyboard, 0));
  /* A press on the field that has the focus can open the keyboard again without a focusin. */
  document.addEventListener("pointerdown", ({ target }) => {
    if (target instanceof Element && target === document.activeElement)
      followField(target);
  });
  const byReader = { capture: true, passive: true };
  document.addEventListener("touchmove", leaveField, byReader);
  document.addEventListener("wheel", leaveField, byReader);
  finePointer.addEventListener("change", updateKeyboard);
  window.addEventListener("resize", followSize);
  window.visualViewport?.addEventListener("resize", followSize);
  window.visualViewport?.addEventListener("scroll", followVisibleViewport);
  followVisibleViewport();
  updateKeyboard();
}
