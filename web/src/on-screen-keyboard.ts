/* The on-screen keyboard: whether it is open, and what the page gives it. */

import { messageField } from "./components/message-box.tsx";
import { searchInput } from "./components/items-frame.tsx";
import { terminalFrame } from "./components/terminal-frame.tsx";
import { applyControlParts, rescaleTerminalSoon } from "./control-view.ts";
import { isInDecisions } from "./cursor.ts";
import { writeCompactView } from "./frame.ts";
import { finePointer } from "./layout.ts";
import {
  drawParts,
  drawTogether,
  isInStartForm,
  measureBar,
  placeStartForm,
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

/* The message box counts; the terminal's own textarea, also in the Control view, does not. */
function isTextEntry(element: Element): boolean {
  return (
    element === searchInput() ||
    element === messageField() ||
    (isTextField(element) && (isInDecisions(element) || isInStartForm(element)))
  );
}

/* Only on a touch screen, where a keyboard takes half the view: the page resizes after the
   field has gained focus, so the field is brought back into view on that resize as well. The
   message box is pinned above the keyboard anyway; what comes into view with it is the
   terminal it talks to. */
function keepFieldInView(): void {
  const field = document.activeElement;
  if (!field || !isTextEntry(field) || !matchMedia("(pointer: coarse)").matches)
    return;
  /* The compact view is the visible viewport already; the start form over it scrolls by itself. */
  if (LayoutStore.compact.value && !isInStartForm(field)) return;
  if (field === messageField())
    terminalFrame().scrollIntoView({ block: "start" });
  else field.scrollIntoView({ block: "center" });
}

/* A keyboard that overlays the page instead of resizing it (iOS Safari) covers the bottom of
   the layout viewport; the pinned message box and key row are lifted by what is covered. */
function liftOverKeyboard(viewport: VisualViewport): void {
  const covered =
    viewport.scale > 1
      ? 0
      : Math.max(
          0,
          Math.round(window.innerHeight - viewport.height - viewport.offsetTop),
        );
  document.documentElement.style.setProperty(
    "--keyboard-inset",
    covered + "px",
  );
}

/* The compact Control view is fixed to the visible viewport. */
function followVisibleViewport(): void {
  const root = document.documentElement.style;
  root.setProperty(
    "--visible-top",
    (window.visualViewport?.offsetTop ?? 0) + "px",
  );
  root.setProperty("--visible-height", visibleHeight() + "px");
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

/* Works out again whether the on-screen keyboard is open. When that changes, the compact view
   takes the parts it shows with or without the keyboard, and the session is resized to the
   room left once that has settled. The same goes for a keyboard that leaves too little for the bar
   or for more than the part being typed in, and for which part that is. */
function updateKeyboard(): void {
  const width = window.innerWidth;
  const height = visibleHeight();
  followViewportSize(width, height);
  const field = document.activeElement;
  const inMessage = field === messageField();
  const inTerminal =
    !!field && field === TerminalStore.terminal.value?.term.textarea;
  const wasOpen = !!LayoutStore.keyboard.value?.open;
  const wasLow = LayoutStore.low.value;
  const wasSqueezed = LayoutStore.squeezed.value;
  const hadMessageFocus = LayoutStore.messageFocused.value;
  const keyboard = PageLayout.nextKeyboard(LayoutStore.keyboard.value, {
    finePointer: finePointer.matches,
    textFocused: inMessage || inTerminal,
    width,
    visibleHeight: height,
    settled: LayoutStore.viewportSettling.value === null,
  });
  const room = { keyboardOpen: keyboard.open, visibleHeight: height };
  const low = PageLayout.lowWithKeyboard(room);
  const squeezed = PageLayout.squeezed(room);
  LayoutStore.keyboard.value = keyboard;
  LayoutStore.low.value = low;
  LayoutStore.squeezed.value = squeezed;
  LayoutStore.messageFocused.value = inMessage;
  if (
    keyboard.open === wasOpen &&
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
  placeStartForm();
  revealNewCurrentTab();
  rescaleTerminalSoon();
}

/* Follows the window, the visible viewport and the focus from here on, and first works out where
   the page stands. */
export function followKeyboard(): void {
  document.addEventListener("focusin", ({ relatedTarget }) => {
    /* The focus given back after a copy is no move of the user's. */
    if (
      relatedTarget instanceof Element &&
      relatedTarget.classList.contains("clipboard-buffer")
    )
      return;
    keepFieldInView();
  });
  document.addEventListener("focusin", updateKeyboard);
  /* During focusout the focus has not reached the next field yet. */
  document.addEventListener("focusout", () => setTimeout(updateKeyboard, 0));
  finePointer.addEventListener("change", updateKeyboard);
  window.addEventListener("resize", followVisibleViewport);
  window.addEventListener("resize", updateKeyboard);
  const viewport = window.visualViewport;
  if (viewport) {
    const lift = () => liftOverKeyboard(viewport);
    viewport.addEventListener("resize", lift);
    viewport.addEventListener("scroll", lift);
    viewport.addEventListener("resize", followVisibleViewport);
    /* After the start form over the compact view has its new height. */
    viewport.addEventListener("resize", keepFieldInView);
    viewport.addEventListener("resize", updateKeyboard);
    viewport.addEventListener("scroll", followVisibleViewport);
  }
  followVisibleViewport();
  updateKeyboard();
}
