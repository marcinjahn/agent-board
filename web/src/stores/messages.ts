/* What the user writes to the sessions: the draft of each session, the messages sent through the
   server, and the message box open on the phone. */

import { signal } from "@preact/signals";
import type { Signal } from "@preact/signals";

import type { Place } from "../rules/places.ts";
import type { SentMessage } from "../rules/sent-messages.ts";

const drafts = new Map<string, Signal<string>>();

/* The text not sent to the session yet, which every message box of the session shows. */
export function draftOf(sid: string): Signal<string> {
  const known = drafts.get(sid);
  if (known) return known;
  const draft = signal("");
  drafts.set(sid, draft);
  return draft;
}

/* Gives the draft of session `from` to `to`, the id the same session goes on under. The signal
   itself moves, so a message box that still shows `from` keeps its text and caret until it is told
   of the new id. */
export function moveDraft(from: string, to: string): void {
  const draft = drafts.get(from);
  if (!draft?.value) return;
  drafts.set(to, draft);
  drafts.delete(from);
}

/* The newest first, by session. */
export const sent = signal<Record<string, SentMessage[]>>({});

/* Where the user has the message box open on the phone, or null while it is closed. */
export const openBox = signal<{ sid: string; place: Place } | null>(null);

/* The sessions with a draft or with messages sent through the server. */
export function sessionsWrittenTo(): string[] {
  const drafted = [...drafts].filter(([, draft]) => draft.value !== "");
  return [
    ...new Set([...drafted.map(([sid]) => sid), ...Object.keys(sent.value)]),
  ];
}
