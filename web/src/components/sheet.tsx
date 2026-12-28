/* A panel that opens over the page and holds the keyboard and the focus until it is closed. It knows
   nothing of what it shows. In a wide window it stands in the middle. */

import type { ComponentChildren } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { Icon } from "./marks.tsx";

type SheetProps = {
  id: string;
  label: string;
  open: boolean;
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

export function Sheet({
  id,
  label,
  open,
  fillsNarrow = false,
  back,
  width,
  onClose,
  onEscape = onClose,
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
      style={{ "--sheet-width": `${width}px` }}
      aria-labelledby={title}
      onCancel={(event) => {
        event.preventDefault();
        onEscape();
      }}
      /* It also follows a close by the page, which knows of that one. */
      onClose={() => {
        if (open) onClose();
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
          <h2 id={title}>{label}</h2>
          <button
            type="button"
            class="btn quiet small sheet-close"
            onClick={onClose}
          >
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
