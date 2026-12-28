/* The menu of the session on screen with its button: the end of the session and, on a phone, what the
   terminal says. Both follow `LayoutStore.menuOpen` by themselves, so that opening the menu draws
   nothing else of the page. */

import { createRef } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { focusIfSeen } from "../focus.ts";
import * as LayoutStore from "../stores/layout.ts";
import { EndControl, focusEndControl } from "./end-control.tsx";
import type { EndSnapshot } from "./end-control.tsx";
import { Icon } from "./marks.tsx";
import { Sheet } from "./sheet.tsx";

export type MenuSnapshot = {
  /** The session the menu is of. */
  sid: string;
  /** The menu of a session that is not live holds nothing. */
  usable: boolean;
  end: EndSnapshot | null;
};

type MenuActions = { onToggle: () => void; onClose: () => void };

const MENU_ID = "session-menu";
const SHEET_WIDTH = 360;

const button = createRef<HTMLButtonElement>();

export function SessionMenuButton({
  usable,
  onToggle,
}: Pick<MenuSnapshot, "usable"> & Pick<MenuActions, "onToggle">) {
  return (
    <button
      ref={button}
      type="button"
      class="btn quiet"
      id="control-menu"
      aria-label="Session menu"
      aria-haspopup="dialog"
      aria-expanded={LayoutStore.menuOpen.value ? "true" : "false"}
      aria-controls={MENU_ID}
      aria-disabled={!usable}
      onClick={usable ? onToggle : undefined}
    >
      <Icon name="more" />
    </button>
  );
}

/* The button with the menu as a panel under it. */
export function SessionMenu({
  menu,
  onToggle,
  onClose,
}: { menu: MenuSnapshot } & MenuActions) {
  const open = LayoutStore.menuOpen.value;
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    if (!open) return;
    focusEndControl();
    const closeBeside = ({ target }: PointerEvent) => {
      if (target instanceof Node && !box.current?.contains(target)) onClose();
    };
    document.addEventListener("pointerdown", closeBeside, true);
    return () => document.removeEventListener("pointerdown", closeBeside, true);
  }, [open, onClose]);
  /* What was pressed beside the menu, or reached with Tab, keeps the focus. */
  useOnceClosed(open, () => {
    if (document.activeElement === document.body) focusMenuButton();
  });
  return (
    <div class="session-menu" ref={box}>
      <SessionMenuButton usable={menu.usable} onToggle={onToggle} />
      {open && (
        <div
          class="session-menu-panel"
          id={MENU_ID}
          role="dialog"
          aria-label="Session menu"
        >
          <EndControl end={menu.end} />
        </div>
      )}
    </div>
  );
}

/* The menu as a sheet, whose button stands elsewhere. */
export function SessionMenuSheet({
  menu,
  terminalState,
  onClose,
}: {
  menu: MenuSnapshot | null;
  /** What the terminal says in full, or "". */
  terminalState: string;
} & Pick<MenuActions, "onClose">) {
  const open = LayoutStore.menuOpen.value;
  /* The browser would give it to what had it before, which a tap on iOS does not make the button. */
  useOnceClosed(open, focusMenuButton);
  return (
    <Sheet
      id={MENU_ID}
      label="Session menu"
      open={open}
      width={SHEET_WIDTH}
      onClose={onClose}
    >
      {terminalState && (
        <p class="menu-state" role="status">
          {terminalState}
        </p>
      )}
      <EndControl end={menu && menu.end} />
    </Sheet>
  );
}

function useOnceClosed(open: boolean, act: () => void): void {
  const wasOpen = useRef(false);
  useLayoutEffect(() => {
    if (wasOpen.current && !open) act();
    wasOpen.current = open;
  }, [open]);
}

function focusMenuButton(): void {
  focusIfSeen(button.current, { preventScroll: true });
}
