/* Opens an entry of the deploys in a sheet, and closes it. The open entry is part of the address. */

import { hashTarget } from "./address.ts";
import { isTypedInEntry, focusEntrySheet } from "./components/deploy-entry.tsx";
import { tellHistory } from "./page-history.ts";
import type { DeploysReply } from "./payloads.ts";
import * as DeploysStore from "./stores/deploys.ts";

/* To be called within the handler of the user's press. */
export function openEntry(id: string): void {
  tellHistory({
    what: "opened",
    over: "opened",
    address: { sid: null, entry: id },
  });
  DeploysStore.opened.value = id;
}

export function closeEntry(): void {
  const closed = DeploysStore.opened.value;
  if (closed === null) return;
  dropEntry();
  const target = hashTarget();
  /* An address that names something else by now is where the user went. */
  const named = target?.sid === null && target.entry === closed;
  tellHistory({
    what: "closed",
    over: "opened",
    ...(named && { address: { sid: null, entry: null } }),
  });
}

/* Closes the entry without a word to the history, for a new address that is about to be shown. It
   may name the same entry. */
export function dropEntry(): void {
  DeploysStore.opened.value = null;
  DeploysStore.confirming.value = null;
}

/* One step out of the sheet: out of the field of the note first. */
export function leaveEntry(): void {
  if (isTypedInEntry(document.activeElement)) focusEntrySheet();
  else closeEntry();
}

/* The queue just read may have the open entry no more. */
export function closeLostEntry({ entries }: DeploysReply): void {
  const id = DeploysStore.opened.value;
  if (id !== null && !entries.some((entry) => entry.id === id)) closeEntry();
}
