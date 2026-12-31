/* The terminal of the open Control view and its connection. */

import { signal } from "@preact/signals";
import type { Terminal } from "@xterm/xterm";

import type {
  ImageLine,
  PasteKey,
  PendingImage,
} from "../rules/image-attach.ts";
import type { TerminalQueue } from "../rules/terminal-queue.ts";
import type { Follower } from "../rules/terminal-size.ts";

export type OpenTerminal = {
  sid: string;
  term: Terminal;
  scaled: HTMLElement;
  scale: number;
  /** The height the frame must not exceed. */
  frameRoom: number;
  /** Whether the frame is lower than the terminal. */
  cut: boolean;
  socket: WebSocket | null;
  /** Aborts the ask for the ticket that the next socket waits for. */
  ticketAsk: AbortController | null;
  connected: boolean;
  responder: boolean;
  retries: number;
  retryTimer: number;
  silenceTimer: number;
  queue: TerminalQueue;
  size: Follower;
  /** Only for a session that takes images. */
  line: ImageLine<PendingImage<File>> | null;
  /** Only for a session that takes images. */
  pasteKey: PasteKey | null;
  /** The line's own paste is on its way through the emulator. */
  pastingPath: boolean;
};

/* Where the finger was last, how far it still has to scroll, and how far it went in all. */
export type TerminalTouch = {
  x: number;
  y: number;
  pending: number;
  travelled: number;
};

export type ImagesLeft = {
  sid: string;
  images: PendingImage<File>[];
};

export const controlSid = signal<string | null>(null);

export const controlState = signal<"live" | "ended" | "unlinked" | null>(null);

/* It is changed in place and known by its identity. */
export const terminal = signal<OpenTerminal | null>(null);

/* The finger dragging over the terminal. It is changed in place. */
export const touch = signal<TerminalTouch | null>(null);

/* A mouse button pressed on the scaled terminal is still down. */
export const terminalButtonHeld = signal(false);

/* The sid whose terminal said it ended. */
export const terminalEnded = signal<string | null>(null);

/* The focus is in the terminal. */
export const terminalFocused = signal(false);

/* What the Control bar says of the terminal, or why there is none. */
export const stateLine = signal("");

/* What the phone's bar says instead of the terminal's state, if anything. */
export const stateBrief = signal<string | null>(null);

/* The images not sent when their Control view went off the page. It is changed in place. */
export const imagesLeft = signal<ImagesLeft | null>(null);
