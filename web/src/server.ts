/* What the page asks of the board server goes through here: every request, and the address of a
   terminal's WebSocket. */

import { NOT_REACHED } from "./host-reached.ts";
import { STARTING } from "./rules/fragment.ts";
import { str } from "./rules/notification-rules.ts";
import type { Refusal } from "./payloads.ts";
import * as BoardStore from "./stores/board.ts";

/* How often the page reads the board. */
export const POLL_MS = 2000;

/* The status and the JSON body of an answer, null where the body is no JSON. */
export type Reply = { ok: boolean; status: number; body: unknown };

/* The address of something the server serves. It is relative, so the page also works below a
   path prefix. */
export function serverAddress(path: string): string {
  return path;
}

export function request(
  path: string,
  options?: RequestInit,
): Promise<Response> {
  return fetch(serverAddress(path), options);
}

/* The name of the starting session with this id, or null for the sid of a session. */
export function startingName(id: string): string | null {
  return id.indexOf(STARTING) === 0 ? id.slice(STARTING.length) : null;
}

/* Where the board server's API has the terminal and the ending of a session. */
export function sessionPath(id: string): string {
  const name = startingName(id);
  return name === null
    ? "sessions/" + encodeURIComponent(id)
    : "start/" + encodeURIComponent(name);
}

export function terminalUrl(sid: string): string {
  return (
    (location.protocol === "https:" ? "wss://" : "ws://") +
    location.host +
    location.pathname.replace(/[^/]*$/, "") +
    serverAddress("api/" + sessionPath(sid) + "/terminal")
  );
}

/* How many posts have no reply yet. */
let writes = 0;

/* Whether something that the page sent is still on its way. */
export function writeUnderWay(): boolean {
  return writes > 0;
}

/* Refuses while the host does not answer, so that nothing arrives later than the user meant it. Before
   the first read it does not, because the page's own subscription to push is posted then. */
export async function postJson(
  path: string,
  body: unknown,
  signal?: AbortSignal,
): Promise<Response> {
  if (BoardStore.offline.value) throw new Error(NOT_REACHED);
  writes++;
  try {
    return await request("api/" + path, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
      signal,
    });
  } finally {
    writes--;
  }
}

/* The body of a reply that is JSON, or the reason it is not one that can be used. */
export function getJson(path: string): Promise<unknown> {
  return request("api/" + path).then(function (response) {
    return response
      .json()
      .catch(function () {
        return {};
      })
      .then(function (body: Partial<Refusal>) {
        if (!response.ok)
          throw new Error(str(body.error) || "HTTP " + response.status);
        return body;
      });
  });
}

/* Keeps the status and the JSON body of a refusal; it rejects only
   when the board cannot be reached. */
export function sendForReply(
  path: string,
  body: unknown,
  signal?: AbortSignal,
): Promise<Reply> {
  return postJson(path, body, signal).then(readReply);
}

/* As sendForReply(), for a GET. */
export function getForReply(
  path: string,
  signal?: AbortSignal,
): Promise<Reply> {
  return request("api/" + path, { signal }).then(readReply);
}

function readReply(response: Response): Promise<Reply> {
  return response.text().then(function (text) {
    let parsed: unknown = null;
    try {
      parsed = JSON.parse(text);
    } catch (e) {}
    return { ok: response.ok, status: response.status, body: parsed };
  });
}
