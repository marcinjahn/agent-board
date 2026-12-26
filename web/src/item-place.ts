/* Where the item of a row is on the board now. While a redraw is held back, the session selected may
   no longer be the one whose rows are on screen, so this goes by what the row was drawn from. */

import * as ItemRules from "./rules/item-rules.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import type { ItemPlace } from "./rules/session-follow.ts";
import type { Item } from "./payloads.ts";
import * as BoardStore from "./stores/board.ts";

/* The session a row was drawn from and the id of its item. */
export type ItemRef = {
  sid: string;
  id: string;
  /** The key of the row that shows the item, where that may be another than the item's own. */
  shownIn?: string;
};

/* The key of the item in the records of the rows' store, and as the keyboard cursor. */
export function keyOf({ sid, id }: ItemRef): string {
  return SessionFollow.itemKey(sid, id);
}

export function rowKeyOf(of: ItemRef): string {
  return of.shownIn ?? keyOf(of);
}

export function placeOf({ sid, id }: ItemRef): ItemPlace<Item> {
  return SessionFollow.itemPlace({
    sid,
    itemId: id,
    sessions: BoardStore.sessions.value,
    itemsBy: BoardStore.itemsBy.value,
  });
}

/* The item as the board has it now, or null. A row's handlers ask when they are used, so none acts
   on the item its row was drawn from. */
export function itemAt(ref: ItemRef): Item | null {
  return placeOf(ref).item;
}

export function safeUrl(value: unknown): string | null {
  return typeof value === "string" && value.startsWith("https://") ? value : null;
}

/* The control that copies the item as a task for an agent. */
export function agentControlOf(sid: string, item: Item) {
  return ItemRules.agentControl(item, {
    link: safeUrl(item.url),
    doneCommand: ItemRules.doneCommand(BoardStore.command.value, sid, item.id),
  });
}

/* The id of the element of an item's row, and back: the item of the row that `element` is in. */
export function rowId(id: string): string {
  return "it-" + id;
}

export function rowOf(element: Element): HTMLElement | null {
  return element.closest<HTMLElement>("[data-item]");
}

export function refOf(row: HTMLElement): ItemRef {
  return {
    sid: row.getAttribute("data-session") ?? "",
    id: row.getAttribute("data-item") ?? "",
  };
}
