/* A panel that opens over the page and holds the keyboard and the focus until it is closed. It knows
   nothing of what it shows. */

import type { ComponentChildren } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

type SheetProps = {
  id: string;
  label: string;
  open: boolean;
  /** Takes the whole screen of a window as small as a phone's. */
  fillsNarrow: boolean;
  /** The browser asks to close the sheet, as it does for Escape. */
  onEscape: () => void;
  /** The user presses "Close" or the page beside the sheet. */
  onClose: () => void;
  /** The sheet is closed, by the page or by the browser itself. */
  onClosed: () => void;
  children?: ComponentChildren;
};

export function Sheet({
  id,
  label,
  open,
  fillsNarrow,
  onEscape,
  onClose,
  onClosed,
  children,
}: SheetProps) {
  const dialog = useRef<HTMLDialogElement>(null);
  /* Whether the press going on has been beside the sheet at every end of it seen so far. */
  const pressedBeside = useRef(false);
  const title = `${id}-title`;

  useLayoutEffect(() => {
    const element = dialog.current;
    if (!element || element.open === open) return;
    if (open) element.showModal();
    else element.close();
  }, [open]);

  return (
    <dialog
      ref={dialog}
      id={id}
      class={fillsNarrow ? "sheet fills-narrow" : "sheet"}
      aria-labelledby={title}
      onCancel={(event) => {
        event.preventDefault();
        onEscape();
      }}
      onClose={onClosed}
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
          <h2 id={title}>{label}</h2>
          <button type="button" class="btn quiet small" onClick={onClose}>
            Close
          </button>
        </div>
        <div class="pane-body">{open && children}</div>
      </div>
    </dialog>
  );
}

/* The box within fills the dialog, so only the dimmed page has the dialog itself as its target. */
function isBeside({
  target,
  currentTarget,
}: Pick<Event, "target" | "currentTarget">): boolean {
  return target === currentTarget;
}
