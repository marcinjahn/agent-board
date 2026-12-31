/* What the page asks of the board server goes through here: every request, and the address of a
   terminal's WebSocket. */

import { NOT_REACHED } from "./host-reached.ts";
import { STARTING } from "./rules/fragment.ts";
import { str } from "./rules/notification-rules.ts";
import type {
  PairingCodeReply,
  RedeemReply,
  Refusal,
  TerminalTicketReply,
} from "./payloads.ts";
import * as BoardStore from "./stores/board.ts";
import * as PairingStore from "./stores/pairing.ts";

/* How often the page reads the board. */
export const POLL_MS = 2000;

/* The status and the JSON body of an answer, null where the body is no JSON. */
export type Reply = { ok: boolean; status: number; body: unknown };

/* The address of something the server serves. It is relative, so the page also works below a
   path prefix. */
export function serverAddress(path: string): string {
  return path;
}

/* A paired browser sends its token with every request. The server refuses a dead token on every
   route, so a 401 forgets it and the request is sent once more. */
export function request(
  path: string,
  options?: RequestInit,
  token: string | null = PairingStore.deviceToken(),
): Promise<Response> {
  const reply = fetch(
    serverAddress(path),
    token === null ? options : withToken(options, token),
  );
  if (token === null) return reply;
  return reply.then(function (response) {
    if (response.status !== 401) return response;
    PairingStore.forgetDevice(token);
    return request(path, options);
  });
}

function withToken(
  options: RequestInit | undefined,
  token: string,
): RequestInit {
  const headers = new Headers(options?.headers);
  headers.set("Authorization", "Bearer " + token);
  return { ...options, headers };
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

function terminalPath(sid: string): string {
  return "api/" + sessionPath(sid) + "/terminal";
}

export function terminalUrl(sid: string, ticket: string | null = null): string {
  return (
    (location.protocol === "https:" ? "wss://" : "ws://") +
    location.host +
    location.pathname.replace(/[^/]*$/, "") +
    serverAddress(terminalPath(sid)) +
    (ticket === null ? "" : "?ticket=" + encodeURIComponent(ticket))
  );
}

/* A ticket that opens the terminal of `sid` once, or null for a browser that is not paired, also
   one that turns out to be so by asking. */
export function terminalTicket(
  sid: string,
  signal: AbortSignal,
): Promise<string | null> {
  /* The server knows its terminals without the path prefix the page may be served below. */
  const terminal = "/" + terminalPath(sid);
  return request("api/terminal-tickets", jsonPost({ terminal }, signal))
    .then(usableBody)
    .then(
      (body) => (body as TerminalTicketReply).ticket,
      (error: unknown) => {
        if (PairingStore.deviceToken() === null) return null;
        throw error;
      },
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
  token?: string | null,
): Promise<Response> {
  if (BoardStore.offline.value) throw new Error(NOT_REACHED);
  writes++;
  try {
    return await request("api/" + path, jsonPost(body, signal), token);
  } finally {
    writes--;
  }
}

function jsonPost(body: unknown, signal?: AbortSignal): RequestInit {
  return {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    signal,
  };
}

/* What the server serves as a file, for an element that could not send the token itself. */
export function getBlob(path: string): Promise<Blob> {
  return request(path).then(function (response) {
    if (!response.ok) throw new Error("HTTP " + response.status);
    return response.blob();
  });
}

/* Why something that was sent failed, in words for the user. A request that got no answer fails with
   a TypeError in the browser's words. */
export function failureWords(error: unknown): string {
  return error instanceof TypeError ? NOT_REACHED : (error as Error).message;
}

/* The body of a reply that is JSON, or the reason it is not one that can be used. */
export function getJson(path: string): Promise<unknown> {
  return request("api/" + path).then(usableBody);
}

function usableBody(response: Response): Promise<unknown> {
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
}

/* Pairs this browser with the board. It sends no token, so that a dead one cannot stand in the
   way. */
export function redeemPairingCode(code: string, name: string): Promise<void> {
  return postJson("pairing-codes/redeem", { code, name }, undefined, null)
    .then(usableBody)
    .then((body) => PairingStore.keepDevice(body as RedeemReply));
}

/* A new code with which another device can pair. */
export function askPairingCode(): Promise<PairingCodeReply> {
  return postJson("pairing-codes", {})
    .then(usableBody)
    .then((body) => body as PairingCodeReply);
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
