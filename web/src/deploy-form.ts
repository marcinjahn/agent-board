/* The form that asks for the deploy of a pull request: opened from an offer, an entry of the queue or
   an item, with the note for the hub. */

import { REQUEST_PATH, send } from "./deploys-presses.ts";
import { hostReached } from "./host-reached.ts";
import { tellHistory } from "./page-history.ts";
import { makeRoomForSheet } from "./page.tsx";
import type { DeployEntry } from "./payloads.ts";
import { noteFits, noteSent, withRequests } from "./rules/deploys.ts";
import type { DeployTarget, QueueShown } from "./rules/deploys.ts";
import * as DeploysStore from "./stores/deploys.ts";
import { drop, put } from "./stores/keyed.ts";

/* What had the focus when the form was opened. */
let opener: Element | null = null;

export function formOpener(): HTMLElement | null {
  return opener instanceof HTMLElement ? opener : null;
}

/* To be called within the handler of the user's press. */
export function askDeploy(target: DeployTarget): void {
  openForm(target, target.url, "");
}

/* The form starts with the note of the entry. */
export function deployAgain(entry: DeployEntry): void {
  openForm(entry, entry.id, entry.note?.text ?? "");
}

/* A text that is still in the drafts was refused, or its request is under way. Any other refusal is of
   a press before. */
function openForm(target: DeployTarget, about: string, note: string): void {
  const { url, repo, number, title } = target;
  makeRoomForSheet();
  /* The row of a sheet that made room has the focus by now. */
  opener = document.activeElement;
  if (DeploysStore.requestDrafts.value[url] === undefined) {
    put(DeploysStore.requestDrafts, url, note);
    drop(DeploysStore.refusals, about);
  }
  DeploysStore.asking.value = { target: { url, repo, number, title }, about };
}

export function changeRequestNote(text: string): void {
  const asking = DeploysStore.asking.value;
  if (asking) put(DeploysStore.requestDrafts, asking.target.url, text);
}

/* The text of a request under way stays, as the server may refuse it yet. */
export function closeDeployForm(): void {
  const asking = DeploysStore.asking.value;
  if (!asking) return;
  const { url } = asking.target;
  if (!isAsked(url)) drop(DeploysStore.requestDrafts, url);
  DeploysStore.asking.value = null;
  tellHistory({ what: "closed", over: "sheet" });
}

/* Whether a request for the pull request is under way. */
export function isAsked(url: string): boolean {
  return !!DeploysStore.pressing.value[url];
}

/* The queue shows the entry at once, and has it no more when the server refuses it. */
export async function sendDeploy(): Promise<void> {
  const asking = DeploysStore.asking.value;
  if (!asking || !hostReached()) return;
  const { target, about } = asking;
  const { url } = target;
  const text = DeploysStore.requestDrafts.value[url] ?? "";
  if (!noteFits(text) || isAsked(url)) return;
  const note = noteSent(text);
  put(DeploysStore.requests, url, {
    ...target,
    note,
    at: new Date().toISOString(),
  });
  const body = { url, ...(note !== null && { note }) };
  await send(url, about, REQUEST_PATH, body, (done) => {
    if (!done) {
      drop(DeploysStore.requests, url);
      return;
    }
    drop(DeploysStore.requestDrafts, url);
    if (DeploysStore.asking.value?.target.url === url) closeDeployForm();
  });
  drop(DeploysStore.requests, url);
}

/* The queue with the requests that it does not show yet, null before it was read. */
export function queueShown(): QueueShown | null {
  const answer = DeploysStore.answer.value;
  return answer && withRequests(answer, DeploysStore.requests.value);
}
