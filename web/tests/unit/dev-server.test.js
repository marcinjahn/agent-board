import assert from "node:assert";
import fs from "node:fs";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { createServer } from "vite";
import { onTestFinished, test } from "vitest";

import {
  boardOrigin,
  devServer,
  isFromOwnPage,
} from "../../build/dev-server.ts";

test("a named board gives its origin", () => {
  for (const [address, origin] of [
    ["http://127.0.0.1:8000", "http://127.0.0.1:8000"],
    ["http://127.0.0.1:8000/", "http://127.0.0.1:8000"],
    ["http://LOCALHOST:17433", "http://localhost:17433"],
    ["https://board.example", "https://board.example"],
    ["http://[::1]:8000", "http://[::1]:8000"],
  ])
    assert.strictEqual(boardOrigin(address), origin);
});

test("there is no default board", () => {
  for (const address of [undefined, ""])
    assert.throws(() => boardOrigin(address), /^Error: Set BOARD_ADDRESS/);
});

test("the live board's port is refused in every spelling", () => {
  for (const address of [
    "http://127.0.0.1:7433",
    "http://127.0.0.1:7433/",
    "http://127.0.0.1:07433",
    " http://127.0.0.1:7433 ",
    "http://127.1:7433",
    "http://localhost:7433",
    "http://[::1]:7433",
    "http://board.example:7433",
    "https://board.example:7433",
    "HTTP://LOCALHOST:7433",
  ])
    assert.throws(
      () => boardOrigin(address),
      /must not name port 7433/,
      address,
    );
});

test("an address that is not just a web server's is refused", () => {
  for (const address of [
    "8000",
    "127.0.0.1:7433",
    "localhost:7433",
    "ws://127.0.0.1:7433",
    "http://127.0.0.1:8000/board",
    "http://127.0.0.1:8000/?a",
    "http://user@127.0.0.1:8000",
  ])
    assert.throws(
      () => boardOrigin(address),
      /has to be an address like/,
      address,
    );
});

test("a build, a preview and a test run need no board", () => {
  const { apply } = devServer(undefined);
  const applies = (env) => apply({}, { mode: "development", ...env });
  assert.ok(applies({ command: "serve" }));
  assert.ok(!applies({ command: "build" }));
  assert.ok(!applies({ command: "serve", isPreview: true }));
  assert.ok(!applies({ command: "serve", mode: "test" }));
});

test("only the page of the development server itself may ask", () => {
  const asks = (origin, host) => isFromOwnPage({ headers: { origin, host } });
  assert.ok(asks(undefined, "127.0.0.1:5173"));
  assert.ok(asks("http://127.0.0.1:5173", "127.0.0.1:5173"));
  assert.ok(asks("http://localhost:5173", "localhost:5173"));
  assert.ok(!asks("http://localhost:3000", "localhost:5173"));
  assert.ok(!asks("https://site.example", "127.0.0.1:5173"));
  assert.ok(!asks("http://site.example:5173", "site.example:5173"));
  assert.ok(!asks("null", "127.0.0.1:5173"));
});

test("the server passes on /api alone, as the board's own page would ask", async () => {
  const seen = [];
  const board = http.createServer((request, response) => {
    seen.push(told("GET", request));
    response.end("board");
  });
  board.on("upgrade", (request, socket) => {
    seen.push(told("upgrade", request));
    socket.end("HTTP/1.1 418 Seen\r\nConnection: close\r\n\r\n");
  });
  await new Promise((resolve) => board.listen(0, "127.0.0.1", resolve));
  onTestFinished(() => new Promise((resolve) => board.close(resolve)));
  const boardHost = `127.0.0.1:${board.address().port}`;

  const root = fs.mkdtempSync(path.join(os.tmpdir(), "dev-server-"));
  onTestFinished(() => fs.rmSync(root, { recursive: true }));
  const server = await createServer({
    root,
    configFile: false,
    mode: "development",
    logLevel: "silent",
    server: { host: "0.0.0.0", port: 0 },
    plugins: [devServer(`http://${boardHost}`)],
  });
  onTestFinished(() => server.close());
  await server.listen();
  const { address, port } = server.httpServer.address();
  assert.strictEqual(address, "127.0.0.1");

  const own = `http://127.0.0.1:${port}`;
  const other = "https://site.example";
  const upgrade = { connection: "Upgrade", upgrade: "websocket" };
  for (const [url, headers, expected] of [
    ["/api/sessions", { origin: own }, 200],
    ["/api/a/terminal", { origin: own, ...upgrade }, 418],
    ["/api/sessions", { origin: other }, 404],
    ["/api/a/terminal", { origin: other, ...upgrade }, 404],
  ])
    assert.strictEqual(await status(port, url, headers), expected, url);
  await status(port, "/apis", { origin: own });
  await status(port, "/", { origin: own });

  const asBoard = { host: boardHost, origin: `http://${boardHost}` };
  assert.deepStrictEqual(seen, [
    { kind: "GET", url: "/api/sessions", ...asBoard },
    { kind: "upgrade", url: "/api/a/terminal", ...asBoard },
  ]);
});

function told(kind, { url, headers: { host, origin } }) {
  return { kind, url, host, origin };
}

function status(port, url, headers) {
  return new Promise((resolve, reject) => {
    http
      .get({ host: "127.0.0.1", port, path: url, headers }, (response) => {
        response.resume();
        resolve(response.statusCode);
      })
      .on("error", reject);
  });
}
