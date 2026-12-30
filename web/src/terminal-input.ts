/* What goes to the session through its terminal. */

import { hostReached } from "./host-reached.ts";
import type { OpenTerminal } from "./stores/terminal.ts";

export type KeySpec = {
  key: string;
  code: string;
  keyCode: number;
  shiftKey?: boolean;
  ctrlKey?: boolean;
};

export const ENTER: KeySpec = { key: "Enter", code: "Enter", keyCode: 13 };
export const CTRL_V: KeySpec = {
  key: "v",
  code: "KeyV",
  keyCode: 86,
  ctrlKey: true,
};

/* The key row's, each with what it shows and what it is called. */
export const KEYS: readonly (KeySpec & { label: string; name: string })[] = [
  { label: "Esc", name: "Escape", key: "Escape", code: "Escape", keyCode: 27 },
  {
    label: "Shift-Tab",
    name: "Shift-Tab",
    key: "Tab",
    code: "Tab",
    keyCode: 9,
    shiftKey: true,
  },
  {
    label: "←",
    name: "Left arrow",
    key: "ArrowLeft",
    code: "ArrowLeft",
    keyCode: 37,
  },
  {
    label: "↑",
    name: "Up arrow",
    key: "ArrowUp",
    code: "ArrowUp",
    keyCode: 38,
  },
  {
    label: "↓",
    name: "Down arrow",
    key: "ArrowDown",
    code: "ArrowDown",
    keyCode: 40,
  },
  {
    label: "→",
    name: "Right arrow",
    key: "ArrowRight",
    code: "ArrowRight",
    keyCode: 39,
  },
  { label: "Enter", name: "Enter", ...ENTER },
  {
    label: "Ctrl-C",
    name: "Control-C",
    key: "c",
    code: "KeyC",
    keyCode: 67,
    ctrlKey: true,
  },
];

/* xterm.js's legacy key encoder reads keyCode and which, which the KeyboardEvent constructor
   ignores. */
export function pressKey(open: OpenTerminal, spec: KeySpec): void {
  const event = new KeyboardEvent("keydown", {
    key: spec.key,
    code: spec.code,
    shiftKey: spec.shiftKey === true,
    ctrlKey: spec.ctrlKey === true,
    bubbles: true,
    cancelable: true,
  });
  Object.defineProperty(event, "keyCode", { value: spec.keyCode });
  Object.defineProperty(event, "which", { value: spec.keyCode });
  open.term.textarea?.dispatchEvent(event);
}

export function sendTerminal(
  open: OpenTerminal,
  data: string | Uint8Array<ArrayBuffer>,
): void {
  if (open.connected) open.socket?.send(data);
}

/* For everything that can change the session's prompt, except the path of an image. */
export function sendInput(
  open: OpenTerminal,
  data: string | Uint8Array<ArrayBuffer>,
): void {
  if (!hostReached()) return;
  sendTerminal(open, data);
  open.line?.wrote();
}

/* For what acts on the program without being input to its prompt that the image line does not know
   of: the emulator's reports, the mouse's among them, and the path of an image. */
export function sendAside(
  open: OpenTerminal,
  data: Uint8Array<ArrayBuffer>,
): void {
  if (hostReached()) sendTerminal(open, data);
}

export function sendText(open: OpenTerminal, text: string): void {
  sendInput(open, JSON.stringify({ type: "message", text }));
}
