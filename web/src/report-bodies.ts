/* The bodies of the reports among the finished items, which the page asks for one at a time. */

import { itemAt, keyOf } from "./item-place.ts";
import type { ItemRef } from "./item-place.ts";
import { drawRowValues } from "./page.tsx";
import { keepPlace } from "./place.ts";
import { answered, heldReport, turned } from "./rules/read-reports.ts";
import type { ReadReport } from "./rules/read-reports.ts";
import { getJson, sessionPath } from "./server.ts";
import { put } from "./stores/keyed.ts";
import * as RowStore from "./stores/rows.ts";

/* Opens or closes the report. One opened without its body fetches it, also where that failed
   before. */
export function turnReport(of: ItemRef, open: boolean): void {
  const item = itemAt(of);
  if (!item) return;
  const key = keyOf(of);
  const held = RowStore.readReports.value[key];
  const next = turned(item, held, open);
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
