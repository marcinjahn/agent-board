/* The rule by which the page treats a starting session on screen: a session host the board server
   started, which still answers under its name and to which no live session is linked yet. */

import type { StartingSessionReply } from "../payloads.ts";

export type StartingInput = {
  listed: boolean;
  lookup: Pick<StartingSessionReply, "sid" | "running"> | null;
  sidLive: boolean;
  connection: "open" | "connecting" | "lost";
  ended: { exitCode: number | null } | null;
};

export type StartingDecision =
  | { action: "ended"; exitCode: number | null }
  | { action: "stay" }
  | { action: "ask" }
  | { action: "follow"; sid: string }
  | { action: "forgotten" };

/* What the page does with the starting session it shows, on one board poll.
   `listed`: the name is in the `starting` list of the poll. `lookup`: null when
   `GET /api/start/<name>` was not asked or failed, else its answer `{sid, running}`. `sidLive`:
   the poll lists `lookup.sid` with `live: true`. `connection`: "open", "connecting", or "lost" (the
   connection by name was cut or never opened, and reopening it was refused or failed at least
   once). `ended`: null, or `{exitCode}` (a number or null) once the connection said `ended`.
   The answer is one of ended (with `exitCode`), stay, ask (look the name up), follow (with `sid`)
   and forgotten (the board server no longer knows the name). */
function decide(input: StartingInput): StartingDecision {
  if (input.ended) return { action: "ended", exitCode: input.ended.exitCode };
  if (input.listed) return { action: "stay" };
  var lookup = input.lookup;
  if (lookup === null) return { action: "ask" };
  if (lookup.sid) {
    return input.sidLive
      ? { action: "follow", sid: lookup.sid }
      : { action: "stay" };
  }
  if (!lookup.running) return { action: "ended", exitCode: null };
  if (input.connection === "lost") return { action: "forgotten" };
  return { action: "stay" };
}

export { decide };
