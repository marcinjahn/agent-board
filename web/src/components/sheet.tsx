/* A panel that opens over the page and holds the keyboard and the focus until it is closed. It knows
   nothing of what it shows. In a wide window it stands in the middle. */

import type { ComponentChildren, RefObject } from "preact";
import { useLayoutEffect, useRef, useState } from "preact/hooks";

import { noteModalOpened } from "../modal-stack.ts";
import type { SheetRoom } from "../rules/page-layout.ts";
import { Icon } from "./marks.tsx";

type SheetProps = {
  id: string;
  /** The title, or only the accessible name where the sheet has a head of its own. */
  label: string;
  open: boolean;
  /** Stands beside "Close" in place of the title, in one row at every width. */
  head?: ComponentChildren;
  /** Stays in sight below what scrolls. */
  foot?: ComponentChildren;
  /** What the sheet belongs to. Over a pane it takes its place, its height and how far down it
      covers the page from `placeSheet()`. */
  over?: "page" | "pane";
  /** For a sheet over the page that opens where the bar of the places stands: in a wide window it
      takes its box from `placeSheet()` too, which ends above the bar. */
  clearOfPlaces?: boolean;
  /** For a sheet over the page: in a wide window it hangs below the head of the page, as high as what
      it holds. */
  underHead?: boolean;
  dialogRef?: RefObject<HTMLDialogElement | null>;
  /** What scrolls. With this it can have the focus, so that the keys scroll it. */
  bodyRef?: RefObject<HTMLDivElement | null>;
  /** In a window as narrow as a phone's it takes the whole screen; without this it rises there from
      the lower edge, as high as what it holds. */
  fillsNarrow?: boolean;
  /** Names what lies under a sheet that takes the whole screen: a way back to it stands there in
      place of "Close". */
  back?: string;
  /** In a wide window, in CSS pixels. */
  width: number;
  /** Whatever closes the sheet: "Close", a press beside it, Escape or the browser itself. */
  onClose: () => void;
  /** Escape goes one step back within what the sheet shows, or closes it. */
  onEscape?: () => void;
  children?: ComponentChildren;
};

export function Sheet(props: SheetProps) {
  const { open } = props;
  /* What the sheet showed while it was last open, kept while a closed one is on its way out. */
  const leaving = useRef<SheetProps | null>(null);
  const [, setGone] = useState(0);
  if (open) leaving.current = closesWithMotion() ? props : null;
  const shown = (!open && leaving.current) || props;
  const {
    id,
    label,
    head,
    foot,
    over = "page",
    clearOfPlaces = false,
    underHead = false,
    fillsNarrow = false,
    back,
    width,
    children,
  } = shown;
  const { dialogRef, bodyRef, onClose, onEscape = onClose } = props;
  const ownDialog = useRef<HTMLDialogElement>(null);
  const dialog = dialogRef ?? ownDialog;
  const ownBody = useRef<HTMLDivElement>(null);
  const body = bodyRef ?? ownBody;
  /* Whether the press going on has been beside the sheet at every end of it seen so far. */
  const pressedBeside = useRef(false);
  const title = `${id}-title`;

  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element) return;
    if (!open) {
      if (element.open) element.close();
      /* The browser may have closed it already, so what is kept of it is dropped either way. */
      if (!leaving.current) return;
      element.inert = true;
      const going = element.getAnimations().map(({ finished }) => finished);
      void Promise.allSettled(going).then(() => {
        if (element.open) return;
        leaving.current = null;
        setGone((times) => times + 1);
      });
      return;
    }
    if (element.open) return;
    element.inert = false;
    element.showModal();
    noteModalOpened(element);
    /* The body outlives a close, and the browser gives it back where it was scrolled to. It can be
       scrolled only once it is shown. */
    if (body.current) body.current.scrollTop = 0;
  }, [open]);

  return (
    <dialog
      ref={dialog}
      id={id}
      class={
        "sheet" +
        (fillsNarrow ? " fills-narrow" : "") +
        (over === "pane" ? " over-pane" : "") +
        (clearOfPlaces ? " clear-of-places" : "") +
        (underHead ? " under-head" : "")
      }
      style={{ "--sheet-width": `${width}px` }}
      aria-label={head ? label : undefined}
      aria-labelledby={head ? undefined : title}
      onCancel={(event) => {
        event.preventDefault();
        onEscape();
      }}
      /* It also follows a close by the page, which knows of that one. The browser sends it some time
         after the close, when the page may have opened the sheet again. */
      onClose={(event) => {
        if (open && !event.currentTarget.open) onClose();
      }}
      onPointerDown={(event) => {
        pressedBeside.current = isBeside(event);
        /* A touch is captured by what it began on, which would hide where it ends. */
        if (event.currentTarget.hasPointerCapture(event.pointerId))
          event.currentTarget.releasePointerCapture(event.pointerId);
      }}
      onPointerUp={(event) => {
        pressedBeside.current &&= isBeside(event);
      }}
      /* Not at the pointerup: the click of a touch comes after it, and would go to what the closed
         sheet uncovers. */
      onClick={(event) => {
        if (pressedBeside.current && isBeside(event)) onClose();
      }}
    >
      <div class="sheet-box">
        <div class="pane-head">
          {back && (
            <button
              type="button"
              class="btn quiet sheet-back"
              onClick={onClose}
            >
              <Icon name="back" />
              {back}
            </button>
          )}
          {head ? (
            <div class="sheet-head">{head}</div>
          ) : (
            <h2 id={title}>{label}</h2>
          )}
          <button
            type="button"
            class="btn quiet small sheet-close"
            onClick={onClose}
          >
            Close
          </button>
        </div>
        <div class="sheet-content">
          <div ref={body} class="pane-body" tabIndex={bodyRef ? -1 : undefined}>
            {(open || shown !== props) && children}
          </div>
          {foot && <div class="pane-foot">{foot}</div>}
        </div>
      </div>
    </dialog>
  );
}

/* Whether the style sheet moves a sheet that closes. */
function closesWithMotion(): boolean {
  return (
    matchMedia("(prefers-reduced-motion: no-preference)").matches &&
    CSS.supports("overlay", "auto") &&
    CSS.supports("transition-behavior", "allow-discrete")
  );
}

/* The sheet that holds the element, whichever it is. */
export function sheetAround(element: Element): HTMLDialogElement | null {
  return element.closest<HTMLDialogElement>("dialog.sheet");
}

/* Marks what the sheet does about the little height left to it, for the style sheet. Says whether
   that is new. */
export function markSheetRoom(
  sheet: HTMLDialogElement,
  room: SheetRoom | null,
): boolean {
  if ((sheet.dataset.room ?? null) === room) return false;
  if (room) sheet.dataset.room = room;
  else {
    delete sheet.dataset.room;
    /* The browser may give it back its place when it scrolls again. */
    const content = sheet.querySelector(".sheet-content");
    if (content) content.scrollTop = 0;
  }
  return true;
}

export function isMarkedForRoom(sheet: HTMLDialogElement): boolean {
  return sheet.dataset.room !== undefined;
}

/* The box within fills the dialog, so only the dimmed page has the dialog itself as its target. */
function isBeside({
  target,
  currentTarget,
}: Pick<Event, "target" | "currentTarget">): boolean {
  return target === currentTarget;
}
