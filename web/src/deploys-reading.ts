/* Reading the queue of the deploys from the server while the deploys are on screen. */

import { closeLostEntry } from "./opened-deploy.ts";
import type { DeploysReply } from "./payloads.ts";
import { keepPlace } from "./place.ts";
import { str } from "./rules/notification-rules.ts";
import { getForReply } from "./server.ts";
import * as DeploysStore from "./stores/deploys.ts";

/* Counts the reads begun and names the last one that was shown, so that an answer overtaken by that
   of a later read changes nothing. */
let begun = 0;
let shown = 0;
let underWay = 0;

/* The answer as it came, to tell whether a later one is another. */
let shownText = "";

/* For what comes round again and again: one read at a time. */
export function followDeploys(): void {
  if (DeploysStore.chosen.value && !underWay) void readDeploys();
}

/* Settles once the queue was read and is on screen, or could not be read. */
export async function readDeploys(): Promise<void> {
  const read = ++begun;
  underWay++;
  const { answer, failed } = await ask();
  underWay--;
  if (read < shown) return;
  shown = read;
  const text = answer ? JSON.stringify(answer) : shownText;
  if (text === shownText && failed === DeploysStore.readFailed.value) return;
  shownText = text;
  keepPlace(() => {
    DeploysStore.readFailed.value = failed;
    if (answer) DeploysStore.answer.value = answer;
  });
  if (answer) closeLostEntry(answer);
}

async function ask(): Promise<{ answer: DeploysReply | null; failed: string }> {
  try {
    const { ok, status, body } = await getForReply("deploys");
    if (ok && isQueue(body)) return { answer: body, failed: "" };
    const error = str((body as { error?: unknown } | null)?.error);
    return { answer: null, failed: error || "HTTP " + status };
  } catch {
    return { answer: null, failed: "the board server did not answer" };
  }
}

function isQueue(body: unknown): body is DeploysReply {
  const { hub, entries, offers } = (body ?? {}) as Partial<DeploysReply>;
  return !!hub && Array.isArray(entries) && Array.isArray(offers);
}
