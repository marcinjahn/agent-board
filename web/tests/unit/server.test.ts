import assert from "node:assert";
import { afterEach, test, vi } from "vitest";

import { sendForReply, terminalUrl } from "../../src/server.ts";

afterEach(() => {
  vi.unstubAllGlobals();
});

test.each([
  [
    { protocol: "http:", host: "pc.lan:8080", pathname: "/" },
    "ws://pc.lan:8080/api/sessions/s1/terminal",
  ],
  [
    { protocol: "https:", host: "board.lan:8443", pathname: "/" },
    "wss://board.lan:8443/api/sessions/s1/terminal",
  ],
  [
    { protocol: "https:", host: "mypc.tail1234.ts.net", pathname: "/" },
    "wss://mypc.tail1234.ts.net/api/sessions/s1/terminal",
  ],
  [
    { protocol: "https:", host: "board.lan", pathname: "/tools/board.html" },
    "wss://board.lan/tools/api/sessions/s1/terminal",
  ],
])("a terminal's address is secure exactly when the page's is: %o", (location, address) => {
  vi.stubGlobal("location", location);

  assert.strictEqual(terminalUrl("s1"), address);
});

test("the terminal of a starting session is addressed by the session's name", () => {
  vi.stubGlobal("location", {
    protocol: "http:",
    host: "pc.lan:8080",
    pathname: "/",
  });

  assert.strictEqual(
    terminalUrl("starting:new one"),
    "ws://pc.lan:8080/api/start/new%20one/terminal",
  );
});

test("the signal of a post reaches its request, which rejects once aborted", async () => {
  const fetched = vi.fn(
    (_address: string, options: RequestInit) =>
      new Promise<Response>((_resolve, reject) => {
        options.signal!.addEventListener("abort", () => reject(options.signal!.reason));
      }),
  );
  vi.stubGlobal("fetch", fetched);
  const controller = new AbortController();

  const reply = sendForReply("sessions/s1/images", { data: "" }, controller.signal);
  assert.strictEqual(fetched.mock.calls[0]![1].signal, controller.signal);
  controller.abort();

  await assert.rejects(reply, { name: "AbortError" });
});
