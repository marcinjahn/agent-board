/* The messages sent through the server, which the page keeps until they are delivered or the user
   says what becomes of them. */

import type { Session, TypedMessage } from "./payloads.ts";
import * as SentMessages from "./rules/sent-messages.ts";
import type { SentMessage } from "./rules/sent-messages.ts";
import * as SessionFollow from "./rules/session-follow.ts";
import type { UnreadableSession } from "./stores/board.ts";
import { drop, put } from "./stores/keyed.ts";
import * as MessageStore from "./stores/messages.ts";

export function sentTo(sid: string): SentMessage[] {
  return MessageStore.sent.value[sid] ?? [];
}

export function keepSent(sid: string, messages: SentMessage[]): void {
  if (messages.length) put(MessageStore.sent, sid, messages);
  else drop(MessageStore.sent, sid);
}

/* Changes the message wherever it is by now: its session may have gone on under another id. */
export function changeSent(key: number, change: Partial<SentMessage>): void {
  for (const [sid, messages] of Object.entries(MessageStore.sent.value)) {
    if (!messages.some((message) => message.key === key)) continue;
    keepSent(
      sid,
      messages.map((message) =>
        message.key === key ? { ...message, ...change } : message,
      ),
    );
  }
}

export function discardSent(sid: string, key: number): void {
  keepSent(
    sid,
    sentTo(sid).filter((message) => message.key !== key),
  );
}

export function undeliveredTo(sid: string): SentMessage[] {
  return sentTo(sid).filter(({ state }) => state !== "delivered");
}

export function forgetDelivered(sid: string): void {
  const left = undeliveredTo(sid);
  if (left.length < sentTo(sid).length) keepSent(sid, left);
}

/* Takes what the board of read `read` says of them. The messages are looked for in every session,
   as one may have been sent before its session got another id. */
export function followSent(
  sessions: (Session | UnreadableSession)[],
  read: number,
): void {
  const listed = new Map<string, TypedMessage>();
  for (const session of sessions) {
    if (!("messages" in session)) continue;
    for (const message of session.messages ?? [])
      listed.set(message.id, message);
  }
  for (const [sid, messages] of Object.entries(MessageStore.sent.value)) {
    const followed = SentMessages.follow(messages, listed, read);
    if (followed !== messages) keepSent(sid, followed);
  }
}

/* Hands over what is held for sessions that go on under another id while they are not on screen. */
export function followMovedMessages(
  sessions: (Session | UnreadableSession)[],
  moved: Record<string, string>,
): void {
  for (const sid of MessageStore.sessionsWrittenTo()) {
    const session = sessions.find(({ id }) => id === sid);
    if (session?.live) continue;
    if (session && "controllable" in session && session.controllable) continue;
    const next = SessionFollow.target(sid, sessions, moved);
    if (next !== null) handOverMessages(sid, next);
  }
}

/* Has the draft and the messages of session `from` go on under the id `to`. */
export function handOverMessages(from: string, to: string): void {
  MessageStore.moveDraft(from, to);
  const moved = sentTo(from);
  if (!moved.length) return;
  keepSent(from, []);
  keepSent(to, [...moved, ...sentTo(to)]);
}
