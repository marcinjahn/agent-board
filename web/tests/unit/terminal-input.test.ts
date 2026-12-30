/* What is typed or pressed for the terminal reaches it only while the host is reached. */

import assert from "node:assert";
import { beforeEach, test, vi } from "vitest";

import * as BoardStore from "../../src/stores/board.ts";
import type { OpenTerminal } from "../../src/stores/terminal.ts";
import { sendAside, sendInput, sendText } from "../../src/terminal-input.ts";

const send = vi.fn();
const wrote = vi.fn();
/* Only what the input reads of it is there. The socket may still seem open while the host is away. */
const open = {
  connected: true,
  socket: { send },
  line: { wrote },
} as unknown as OpenTerminal;

beforeEach(() => {
  send.mockClear();
  wrote.mockClear();
  BoardStore.phase.value = "ready";
  BoardStore.offline.value = false;
});

function sendAll(): void {
  sendInput(open, "a");
  sendText(open, "a message");
  sendAside(open, new Uint8Array([1]));
}

test("input goes to the terminal while the host is reached", () => {
  sendAll();
  assert.deepStrictEqual(
    send.mock.calls.map(([data]) => data),
    [
      "a",
      JSON.stringify({ type: "message", text: "a message" }),
      new Uint8Array([1]),
    ],
  );
  assert.strictEqual(wrote.mock.calls.length, 2);
});

test("input is held back while the host is away, and is not sent afterwards", () => {
  BoardStore.offline.value = true;
  sendAll();
  BoardStore.offline.value = false;
  assert.strictEqual(send.mock.calls.length, 0);
  assert.strictEqual(wrote.mock.calls.length, 0);
});

test("input is held back on the kept board", () => {
  BoardStore.phase.value = "kept";
  sendAll();
  assert.strictEqual(send.mock.calls.length, 0);
});
