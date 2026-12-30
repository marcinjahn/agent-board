/* What became of the messages sent through the server. */

import type { TypedMessage } from "../payloads.ts";
import * as ItemRules from "./item-rules.ts";
import { endedBy } from "./pending-change.ts";

export type SentMessage = {
  /** Its own on the page: the server names a message only once it has taken it. */
  key: number;
  text: string;
  /** The server's id for it, or null while the request is under way or when it was not taken. */
  id: string | null;
  /** `unknown`: the server took it and knows nothing of it any more. */
  state: TypedMessage["state"] | "unknown";
  /** Why it could not be delivered, or "". */
  error: string;
  /** The last read of the board that had begun when the request was answered, or null. */
  answeredAt: number | null;
};

export type SentWords = { tone: "" | "warn" | "bad"; text: string };

const UNKNOWN: SentWords = {
  tone: "warn",
  text: "Not known whether it arrived.",
};

const MAY_BE_WITH_SUBAGENT =
  "It may have gone to a subagent whose view is open in the terminal.";

export function words({
  state,
  error,
}: Pick<SentMessage, "state" | "error">): SentWords {
  if (state === "unknown") return UNKNOWN;
  const { tone, text } = ItemRules.typedWords(state);
  if (state === "failed" && error) return { tone, text: text + " " + error };
  if (state === "unconfirmed")
    return { tone, text: text + " " + MAY_BE_WITH_SUBAGENT };
  return { tone, text };
}

/* Whether the user has to say what becomes of the message. */
export function isLeftToUser({ state }: Pick<SentMessage, "state">): boolean {
  return state !== "sending" && state !== "delivered";
}

/* The messages as the board of read `read` has them. An id that is missing from a board newer than
   the answer that gave it was lost with a restart of the server; an end that is known stays, since
   the server lists only the last messages. The same array when nothing changed. */
export function follow(
  messages: SentMessage[],
  listed: Map<string, TypedMessage>,
  read: number,
): SentMessage[] {
  let changed = false;
  const followed = messages.map((message) => {
    if (message.id === null) return message;
    const now = listed.get(message.id);
    const lost = !now && message.state === "sending" && endedBy(message, read);
    const state = now?.state ?? (lost ? "unknown" : message.state);
    const error = now ? (now.error ?? "") : message.error;
    if (state === message.state && error === message.error) return message;
    changed = true;
    return { ...message, state, error };
  });
  return changed ? followed : messages;
}

/* A slash command and a shell command are the terminal's: what they open or print shows only
   there. */
export function isForTerminal(text: string): boolean {
  return /^\s*[/!]/.test(text);
}

/* The start of a message in one line. The page cuts it to its room. */
export function startOf(text: string): string {
  return text.trim().slice(0, 200).replace(/\s+/g, " ");
}
