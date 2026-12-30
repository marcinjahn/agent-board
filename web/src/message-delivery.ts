/* Sending a message through the server, which types it into the session. Nothing is sent a second
   time unless the user asks for it. */

import { refresh } from "./board-reading.ts";
import { hostReached } from "./host-reached.ts";
import { str } from "./rules/notification-rules.ts";
import * as SentMessages from "./rules/sent-messages.ts";
import type { SentMessage } from "./rules/sent-messages.ts";
import {
  changeSent,
  forgetDelivered,
  keepSent,
  sentTo,
} from "./sent-messages.ts";
import { sendForReply, sessionPath } from "./server.ts";
import * as BoardStore from "./stores/board.ts";
import * as MessageStore from "./stores/messages.ts";

const UNREACHABLE = "Could not reach the board.";

let lastKey = 0;

/* The server takes no message of white space alone. */
export function isBlank(text: string): boolean {
  return !text.trim();
}

/* Sends the draft of the session, unless it is for the terminal, and empties it. */
export function sendDraft(sid: string): void {
  if (!hostReached()) return;
  const draft = MessageStore.draftOf(sid);
  const text = draft.value;
  if (isBlank(text) || SentMessages.isForTerminal(text)) return;
  forgetDelivered(sid);
  const message: SentMessage = {
    key: ++lastKey,
    text,
    id: null,
    state: "sending",
    error: "",
    answeredAt: null,
  };
  /* Kept before the field is emptied, so the text is never nowhere. */
  keepSent(sid, [message, ...sentTo(sid)]);
  draft.value = "";
  void deliver(sid, message);
}

/* Sends the message of a line again, in that line. */
export function sendAgain(sid: string, key: number): void {
  if (!hostReached()) return;
  const message = sentTo(sid).find((sent) => sent.key === key);
  if (!message || !SentMessages.isLeftToUser(message)) return;
  forgetDelivered(sid);
  changeSent(key, { id: null, state: "sending", error: "", answeredAt: null });
  void deliver(sid, message);
}

async function deliver(
  sid: string,
  { key, text }: Pick<SentMessage, "key" | "text">,
): Promise<void> {
  try {
    const { ok, status, body } = await sendForReply(
      sessionPath(sid) + "/messages",
      { text },
    );
    const said = (body ?? {}) as Record<string, unknown>;
    const id = str(said.id);
    if (!ok) {
      const error = str(said.error) || "HTTP " + status;
      changeSent(key, { state: "failed", error });
    } else if (id) {
      changeSent(key, { id, answeredAt: BoardStore.reads.value });
    } else {
      changeSent(key, { state: "unknown" });
    }
  } catch {
    changeSent(key, { state: "failed", error: UNREACHABLE });
    return;
  }
  /* A board that cannot be read now is read again by the page's own timer. */
  await refresh().catch(() => {});
}
