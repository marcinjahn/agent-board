import assert from "node:assert";
import { afterEach, test, vi } from "vitest";

import { NOT_REACHED } from "../../src/host-reached.ts";
import {
  postJson,
  sendForReply,
  terminalUrl,
  writeUnderWay,
} from "../../src/server.ts";
import * as BoardStore from "../../src/stores/board.ts";

afterEach(() => {
  vi.unstubAllGlobals();
  BoardStore.offline.value = false;
});

/* A server that answers each request when the test says so. */
function server() {
  const requests: PromiseWithResolvers<Response>[] = [];
  vi.stubGlobal("fetch", () => {
    const request = Promise.withResolvers<Response>();
    requests.push(request);
    return request.promise;
  });
  return requests;
}

test("while the host does not answer a post is refused at once, and none is sent later", async () => {
  const requests = server();
  BoardStore.offline.value = true;
  await assert.rejects(postJson("pauses", {}), { message: NOT_REACHED });
  await assert.rejects(sendForReply("pauses", {}), { message: NOT_REACHED });
  assert.strictEqual(writeUnderWay(), false);

  BoardStore.offline.value = false;
  await new Promise((resolve) => setTimeout(resolve));
  assert.strictEqual(requests.length, 0);
});

test("before the first read a post is sent", async () => {
  const requests = server();
  assert.strictEqual(BoardStore.phase.value, "loading");
  const post = postJson("push/subscriptions", {});
  assert.strictEqual(requests.length, 1);
  requests[0]!.resolve(new Response("{}"));
  await post;
});

test("a write is under way from the start of a post until the last one has its reply or failed", async () => {
  const requests = server();
  assert.strictEqual(writeUnderWay(), false);
  const image = sendForReply("sessions/s1/images", { data: "" });
  assert.strictEqual(writeUnderWay(), true);
  const post = postJson("pauses", {});

  requests[0]!.resolve(new Response("{}", { status: 500 }));
  await image;
  assert.strictEqual(writeUnderWay(), true);
  requests[1]!.reject(new TypeError("no server"));
  await assert.rejects(post);
  assert.strictEqual(writeUnderWay(), false);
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
])(
  "a terminal's address is secure exactly when the page's is: %o",
  (location, address) => {
    vi.stubGlobal("location", location);

    assert.strictEqual(terminalUrl("s1"), address);
  },
);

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
        options.signal!.addEventListener("abort", () =>
          reject(options.signal!.reason),
        );
      }),
  );
  vi.stubGlobal("fetch", fetched);
  const controller = new AbortController();

  const reply = sendForReply(
    "sessions/s1/images",
    { data: "" },
    controller.signal,
  );
  assert.strictEqual(fetched.mock.calls[0]![1].signal, controller.signal);
  controller.abort();

  await assert.rejects(reply, { name: "AbortError" });
});
