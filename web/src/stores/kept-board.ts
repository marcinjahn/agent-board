/* The kept board: the last board read, held on the device, so that the page has something to draw
   before the host answers. It is the text of that answer and the time of the read, nothing else. */

import { signal } from "@preact/signals";

import type { BoardReply } from "../payloads.ts";
import { storeValue, storedValue } from "./remembered.ts";

/* How long a kept board may lag behind the board on the page. */
const EVERY_MS = 30000;

export type KeptBoard = {
  board: Pick<BoardReply, "sessions"> & Partial<BoardReply>;
  /** When the host gave it, in ms. */
  readAt: number;
};

/* When the board on the page was read while that is the kept one, else null. */
export const drawnFrom = signal<number | null>(null);

/* The newest read, while the device does not have it yet. */
let unwritten: { text: string; readAt: number } | null = null;
let writtenAt: number | null = null;

/* The path tells apart two boards that one origin serves below different prefixes. */
function key(): string {
  return "agent-board.kept-board." + location.pathname;
}

/* To be called with the text of each successful read. The first one is written at once. */
export function keepBoard(text: string, readAt: number): void {
  unwritten = { text, readAt };
  if (writtenAt === null || readAt - writtenAt >= EVERY_MS) writeKeptBoard();
}

/* Writes the newest read if the device does not have it. A copy that the device refuses must not
   leave an older one behind, which would pass for the last. */
export function writeKeptBoard(): void {
  if (!unwritten) return;
  const { text, readAt } = unwritten;
  const stored = JSON.stringify({ readAt, text });
  storeValue(key(), stored);
  if (storedValue(key()) !== stored) deleteKeptBoard();
  unwritten = null;
  writtenAt = readAt;
}

/* The kept board, or null where there is none that can be read. */
export function readKeptBoard(): KeptBoard | null {
  const stored = storedValue(key());
  if (stored === null) return null;
  const kept = parsed(stored);
  if (!kept) deleteKeptBoard();
  return kept;
}

/* Deletes the board text and the time of its read from the device, for this address of the page, and
   what waits to be written there. Nothing else the browser remembers of the page is touched, and the
   next read of the board is kept again. */
export function deleteKeptBoard(): void {
  storeValue(key(), null);
  unwritten = null;
  writtenAt = null;
}

function parsed(stored: string): KeptBoard | null {
  try {
    const { readAt, text } = JSON.parse(stored) as Record<string, unknown>;
    if (typeof readAt !== "number" || typeof text !== "string") return null;
    if (isNaN(new Date(readAt).getTime())) return null;
    const board: unknown = JSON.parse(text);
    return isBoard(board) ? { board, readAt } : null;
  } catch (e) {
    return null;
  }
}

function isBoard(board: unknown): board is KeptBoard["board"] {
  const { sessions } = (board ?? {}) as { sessions?: unknown };
  return Array.isArray(sessions) && sessions.every(isSession);
}

function isSession(session: unknown): boolean {
  const { id, items } = (session ?? {}) as { id?: unknown; items?: unknown };
  return typeof id === "string" && Array.isArray(items);
}
