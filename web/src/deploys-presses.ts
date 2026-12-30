/* What the user does with the deploys: each press sends one request, and stays under way until the
   queue was read again. */

import { refresh } from "./board-reading.ts";
import { readDeploys } from "./deploys-reading.ts";
import type { DeployEntry, DeployOffer } from "./payloads.ts";
import { noteSent } from "./rules/deploys.ts";
import type { EntryPress } from "./rules/deploys.ts";
import { str } from "./rules/notification-rules.ts";
import { sendForReply } from "./server.ts";
import * as DeploysStore from "./stores/deploys.ts";
import { drop, put } from "./stores/keyed.ts";

/* Under which a press on an entry is known to `confirming` and `pressing`. */
export function pressKey(id: string, press: EntryPress | "note"): string {
  return id + "/" + press;
}

/* `about` is what a refusal is shown with. Says whether the server did it. */
async function send(
  key: string,
  about: string,
  path: string,
  body: object,
): Promise<boolean> {
  if (DeploysStore.pressing.value[key]) return false;
  put(DeploysStore.pressing, key, true);
  drop(DeploysStore.refusals, about);
  const refusal = await refusalOf(path, body);
  if (refusal) put(DeploysStore.refusals, about, refusal);
  await Promise.all([readDeploys(), refresh().catch(() => {})]);
  drop(DeploysStore.pressing, key);
  return !refusal;
}

async function refusalOf(path: string, body: object): Promise<string> {
  try {
    const { ok, status, body: reply } = await sendForReply(path, body);
    if (ok) return "";
    const error = str((reply as { error?: unknown } | null)?.error);
    return error || "The board server refused it: HTTP " + status;
  } catch {
    return "The board server did not answer.";
  }
}

/* ---------- an entry ---------- */

/* What each press on an entry asks of the server. */
function requestOf(
  { id, url, note }: DeployEntry,
  press: EntryPress,
): { path: string; body: object } {
  const entry = "deploys/" + encodeURIComponent(id) + "/";
  switch (press) {
    case "go_on":
      return { path: entry + "go-on", body: {} };
    case "without_note":
      return { path: entry + "note", body: { note: null } };
    case "deploy_again":
      return {
        path: "deploy-requests",
        body: { url, ...(note && { note: note.text }) },
      };
    case "call_off":
    case "give_up":
      return { path: entry + "call-off", body: {} };
    case "resend":
      return { path: entry + "resend", body: {} };
  }
}

export function pressEntry(entry: DeployEntry, press: EntryPress): void {
  DeploysStore.confirming.value = null;
  const { path, body } = requestOf(entry, press);
  void send(pressKey(entry.id, press), entry.id, path, body);
}

/* A press that ends the entry is asked about once. Null takes the question back. */
export function askEntry(entry: DeployEntry, press: EntryPress | null): void {
  DeploysStore.confirming.value = press && pressKey(entry.id, press);
}

/* ---------- its note ---------- */

export function editNote({ id, note }: DeployEntry): void {
  put(DeploysStore.noteDrafts, id, note?.text ?? "");
}

export function changeNoteDraft(id: string, text: string): void {
  put(DeploysStore.noteDrafts, id, text);
}

export function dropNoteDraft(id: string): void {
  drop(DeploysStore.noteDrafts, id);
}

/* What is typed stays in the field when the note was not saved. */
export async function saveNote(id: string): Promise<void> {
  const text = DeploysStore.noteDrafts.value[id];
  if (text === undefined) return;
  const path = "deploys/" + encodeURIComponent(id) + "/note";
  const saved = await send(pressKey(id, "note"), id, path, {
    note: noteSent(text),
  });
  if (saved && DeploysStore.noteDrafts.value[id] === text) dropNoteDraft(id);
}

/* ---------- offers and the hub ---------- */

export function deployOffer({ url }: DeployOffer): void {
  void send(url, url, "deploy-requests", { url });
}

export function startHub(): void {
  void send(DeploysStore.HUB, DeploysStore.HUB, "deploys/hub/start", {});
}

export function acceptHub(sid: string): void {
  void send(DeploysStore.HUB, DeploysStore.HUB, "deploys/hub/accept", { sid });
}
