import assert from "node:assert";
import { afterEach, test, vi } from "vitest";

import { NOT_REACHED } from "../../src/host-reached.ts";
import {
  askPairingCode,
  getJson,
  postJson,
  redeemPairingCode,
  sendForReply,
  terminalTicket,
  terminalUrl,
  writeUnderWay,
} from "../../src/server.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as PairingStore from "../../src/stores/pairing.ts";

afterEach(() => {
  vi.unstubAllGlobals();
  BoardStore.offline.value = false;
  PairingStore.pairing.value = { state: "notPaired" };
});

const TOKEN = "a-made-up-token";

function pair(): void {
  PairingStore.keepDevice({ token: TOKEN, name: "Test browser" });
}

/* A server that answers with `replies` in turn. */
function answering(...replies: Response[]) {
  const fetched = vi.fn(async (_address: string, _options?: RequestInit) =>
    replies.shift()!,
  );
  vi.stubGlobal("fetch", fetched);
  return fetched;
}

function authorizationOf(options: RequestInit | undefined): string | null {
  return new Headers(options?.headers).get("Authorization");
}

test("an unpaired browser sends a request as it was given", async () => {
  const fetched = answering(new Response("{}"), new Response("{}"));

  await getJson("addresses");
  await postJson("pauses", {});

  assert.strictEqual(fetched.mock.calls[0]![1], undefined);
  assert.deepStrictEqual(fetched.mock.calls[1]![1]!.headers, {
    "Content-Type": "application/json",
  });
});

test("a paired browser sends its token with every request", async () => {
  pair();
  const fetched = answering(new Response("{}"), new Response("{}"));

  await getJson("addresses");
  await postJson("pauses", {});

  for (const [, options] of fetched.mock.calls)
    assert.strictEqual(authorizationOf(options), "Bearer " + TOKEN);
  assert.strictEqual(
    new Headers(fetched.mock.calls[1]![1]!.headers).get("Content-Type"),
    "application/json",
  );
});

test("a refused token is forgotten and the request sent once more without it", async () => {
  pair();
  const fetched = answering(
    new Response("{}", { status: 401 }),
    new Response('{"ok": true}'),
  );

  assert.deepStrictEqual(await getJson("addresses"), { ok: true });

  assert.strictEqual(fetched.mock.calls.length, 2);
  assert.strictEqual(authorizationOf(fetched.mock.calls[1]![1]), null);
  assert.strictEqual(PairingStore.pairing.value.state, "noLongerPaired");
});

test("a 401 to a request without a token is the answer", async () => {
  const fetched = answering(new Response("{}", { status: 401 }));

  await assert.rejects(getJson("addresses"), { message: "HTTP 401" });
  assert.strictEqual(fetched.mock.calls.length, 1);
  assert.strictEqual(PairingStore.pairing.value.state, "notPaired");
});

test("redeeming a code sends no token and keeps the one it gets", async () => {
  pair();
  const fetched = answering(
    new Response('{"token": "another-token", "name": "Phone"}'),
  );

  await redeemPairingCode("ABCD-EFGH", "Phone");

  assert.strictEqual(authorizationOf(fetched.mock.calls[0]![1]), null);
  assert.deepStrictEqual(PairingStore.pairing.value, {
    state: "paired",
    token: "another-token",
    name: "Phone",
  });
});

test("a refused code is told in the server's words and pairs nothing", async () => {
  answering(new Response('{"error": "wrong code"}', { status: 403 }));

  await assert.rejects(redeemPairingCode("ABCD-EFGH", "Phone"), {
    message: "wrong code",
  });
  assert.strictEqual(PairingStore.pairing.value.state, "notPaired");
});

test("a code the page asks for carries no name", async () => {
  const fetched = answering(
    new Response('{"code": "ABCD-EFGH", "link": "l", "expiresInSeconds": 1}'),
  );

  assert.strictEqual((await askPairingCode()).code, "ABCD-EFGH");
  assert.strictEqual(fetched.mock.calls[0]![0], "api/pairing-codes");
  assert.strictEqual(fetched.mock.calls[0]![1]!.body, "{}");
});

test("a ticket is asked for the server's path of the terminal", async () => {
  pair();
  const fetched = answering(new Response('{"ticket": "t1"}'));

  const ticket = await terminalTicket(
    "starting:new one",
    new AbortController().signal,
  );

  assert.strictEqual(ticket, "t1");
  assert.strictEqual(fetched.mock.calls[0]![0], "api/terminal-tickets");
  assert.strictEqual(
    fetched.mock.calls[0]![1]!.body,
    '{"terminal":"/api/start/new%20one/terminal"}',
  );
  assert.strictEqual(writeUnderWay(), false);
});

test("a ticket asked with a dead token gives none", async () => {
  pair();
  answering(
    new Response("{}", { status: 401 }),
    new Response("{}", { status: 401 }),
  );

  assert.strictEqual(
    await terminalTicket("s1", new AbortController().signal),
    null,
  );
  assert.strictEqual(PairingStore.pairing.value.state, "noLongerPaired");
});

test("a ticket is put in the terminal's address", () => {
  vi.stubGlobal("location", {
    protocol: "http:",
    host: "pc.lan:8080",
    pathname: "/",
  });

  assert.strictEqual(
    terminalUrl("s1", "a+b"),
    "ws://pc.lan:8080/api/sessions/s1/terminal?ticket=a%2Bb",
  );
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
