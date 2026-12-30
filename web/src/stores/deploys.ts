/* What the page knows of the deploys, and what the user has open there. */

import { signal } from "@preact/signals";

import type { DeploysReply, DeploysSummary } from "../payloads.ts";

/* What the last answer of the board says of the deploys, null while it says nothing. */
export const summary = signal<DeploysSummary | null>(null);

/* Whether the deploys are what the page shows. No session is selected then. */
export const chosen = signal(false);

/* The entry whose sheet is open. */
export const opened = signal<string | null>(null);

/* The last queue that was read, which stays when a later read fails. */
export const answer = signal<DeploysReply | null>(null);

/* Why the last read failed, or "". */
export const readFailed = signal("");

/* The note of an entry while the user edits it, by the entry's id. */
export const noteDrafts = signal<Record<string, string>>({});

/* The press that is to be confirmed, by its key. */
export const confirming = signal<string | null>(null);

/* The keys of the presses whose outcome the queue does not show yet. */
export const pressing = signal<Record<string, true>>({});

/* Why a press was refused, by the entry's id, the offer's address or HUB. */
export const refusals = signal<Record<string, string>>({});

export const HUB = "hub";

/* Whether the end of the deployed entries is unfolded, and whether all of them are listed. */
export const deployedOpen = signal(false);
export const deployedWhole = signal(false);
