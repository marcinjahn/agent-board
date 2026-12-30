/* The bodies of the read reports, which the page asks for one at a time. */

import { keyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import { isStored } from "./overview-lists.ts";
import type { ListsSnapshot } from "./overview-lists.ts";
import { drawRowValues } from "./page.tsx";
import type { Item } from "./payloads.ts";
import { keepPlace } from "./place.ts";
import { isOpen } from "./rules/notification-rules.ts";
import { answered, heldReport, turned } from "./rules/read-reports.ts";
import type { ReadReport } from "./rules/read-reports.ts";
import { getJson, sessionPath } from "./server.ts";
import * as BoardStore from "./stores/board.ts";
import { put } from "./stores/keyed.ts";
import * as RowStore from "./stores/rows.ts";

/* Asks for the text of the read report that is open by itself, where the page has none of its
   present version. To be called with the lists once they are drawn, whenever they change. A text
   that failed to load is asked for again only with `again`. */
export function followOpenedReport(
  lists: ListsSnapshot | null,
  { again = false }: { again?: boolean } = {},
): void {
  const opened = lists?.opened;
  if (!lists || opened?.kind !== "item" || !isStored(opened.entry)) return;
  const { item } = opened.entry;
  /* The board has the text of an unread one. */
  if (item.kind !== "report" || isOpen(item)) return;
  const of = { sid: lists.sid, id: item.id };
  if (again || !heldReport(item, RowStore.readReports.value[keyOf(of)]))
    loadReport(of, item);
}

/* Fetches the body of the report where it is not there, also where that failed before. `item` is
   the one on screen: while a redraw waits, the board may have a later version already. On the kept
   board nothing is fetched; followOpenedReport() asks after the first read. */
export function loadReport(of: ItemRef, item: Item): void {
  if (BoardStore.phase.value === "kept") return;
  const key = keyOf(of);
  const held = RowStore.readReports.value[key];
  const next = turned(item, held, true);
  showReport(key, next);
  if (next.asked && !heldReport(item, held)?.asked) fetchBody(of, next.version);
}

function fetchBody(of: ItemRef, version: string): void {
  const key = keyOf(of);
  getJson(sessionPath(of.sid) + "/items/" + encodeURIComponent(of.id))
    .then(bodyIn)
    .catch(() => null)
    .then((body) => {
      const report = answered(RowStore.readReports.value[key], version, body);
      if (report) showReport(key, report);
    });
}

function showReport(key: string, report: ReadReport): void {
  keepPlace(() => {
    put(RowStore.readReports, key, report);
    drawRowValues();
  });
}

function bodyIn(reply: unknown): string {
  const { body } = (reply ?? {}) as { body?: unknown };
  if (typeof body !== "string") throw new Error("not a report");
  return body;
}
