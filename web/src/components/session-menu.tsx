/* The menu of the session on screen with its button: the tag, the pause and the silence, the ways to
   its terminal, its id, the archiving and the end of the session and, on a phone, before them the
   session's whole title and what the terminal says. Both follow `LayoutStore.menuOpen` by
   themselves, so that opening the menu draws nothing else of the page. */

import { createRef } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { focusIfSeen } from "../focus.ts";
import * as LayoutStore from "../stores/layout.ts";
import { ArchiveControl, focusArchiveControl } from "./archive-control.tsx";
import type { ArchiveSnapshot } from "./archive-control.tsx";
import { AttachControl, focusAttachControl } from "./attach-control.tsx";
import type { AttachSnapshot } from "./attach-control.tsx";
import { EndControl, focusEndControl } from "./end-control.tsx";
import type { EndSnapshot } from "./end-control.tsx";
import { Icon } from "./marks.tsx";
import { focusPauseControl, PauseControl } from "./pause-control.tsx";
import type { PauseSnapshot } from "./pause-control.tsx";
import {
  focusSessionIdControl,
  SessionIdControl,
} from "./session-id-control.tsx";
import { Sheet } from "./sheet.tsx";
import { focusTagControl, TagControl } from "./tag-control.tsx";
import type { TagSnapshot } from "./tag-control.tsx";

export type MenuSnapshot = {
  /** The session the menu is of. */
  sid: string;
  title: string;
  /** The menu holds something. */
  usable: boolean;
  /** The session has its terminal. */
  live: boolean;
  end: EndSnapshot | null;
  /** Null where the session cannot be archived. */
  archive: ArchiveSnapshot | null;
  /** Null where the session cannot be tagged. */
  tag: TagSnapshot | null;
  /** Null where the session can be neither paused, resumed nor silenced. */
  pause: PauseSnapshot | null;
  /** Null where no terminal can join the session. */
  attach: AttachSnapshot | null;
  /** Null for a starting session, which has no id of its own yet. */
  sessionId: string | null;
};

/* The menu with nothing asked and no failure said; the same object where that is so already. */
export function withNothingAsked(menu: MenuSnapshot): MenuSnapshot {
  const { archive, tag, attach } = menu;
  if (
    !archive?.confirming &&
    !archive?.failed &&
    !tag?.failed &&
    !attach?.failed
  )
    return menu;
  return {
    ...menu,
    archive: archive && { ...archive, confirming: false, failed: false },
    tag: tag && { ...tag, failed: false },
    attach: attach && { ...attach, failed: "" },
  };
}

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
    focusFirstEntry();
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
          <MenuEntries menu={menu} onClose={onClose} />
        </div>
      )}
    </div>
  );
}

/* The menu as a sheet, whose button stands elsewhere. The bar with that button may cut the title, so
   it is whole here. */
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
  /* After the sheet has opened, which gives the focus to its "Close". */
  useLayoutEffect(() => {
    if (open) focusFirstEntry();
  }, [open]);
  return (
    <Sheet
      id={MENU_ID}
      label="Session menu"
      open={open}
      clearOfPlaces
      width={SHEET_WIDTH}
      onClose={onClose}
    >
      {menu && <h3 class="menu-title">{menu.title}</h3>}
      {menu?.live && terminalState && (
        <p class="menu-state" role="status">
          {terminalState}
        </p>
      )}
      <MenuEntries menu={menu} onClose={onClose} />
    </Sheet>
  );
}

function MenuEntries({
  menu,
  onClose,
}: { menu: MenuSnapshot | null } & Pick<MenuActions, "onClose">) {
  return (
    <>
      <TagControl tag={menu && menu.tag} />
      <PauseControl pause={menu && menu.pause} onPressed={onClose} />
      <AttachControl attach={menu && menu.attach} />
      <SessionIdControl sessionId={menu && menu.sessionId} />
      <ArchiveControl archive={menu && menu.archive} />
      <EndControl end={menu && menu.end} />
    </>
  );
}

function focusFirstEntry(): void {
  if (
    !focusTagControl() &&
    !focusPauseControl() &&
    !focusAttachControl() &&
    !focusSessionIdControl() &&
    !focusArchiveControl()
  )
    focusEndControl();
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
