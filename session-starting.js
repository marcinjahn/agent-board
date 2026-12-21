/* The rule by which the page treats a starting session on screen: a session host the board server
   started, which still answers under its name and to which no live session is linked yet. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.SessionStarting = factory();
})(this, function () {
  "use strict";

  /* What the page does after `POST /api/start` answered with `reply`: "starting" opens the starting
     view of the session, "wait" keeps the waiting line for a server that does not offer one. */
  function afterStart(reply) {
    return reply && reply.startingTerminal === true ? "starting" : "wait";
  }

  /* What the page does with the starting session it shows, on one board poll.
     `listed`: the name is in the `starting` list of the poll. `lookup`: null when
     `GET /api/start/<name>` was not asked or failed, else its answer `{sid, running}`. `sidLive`:
     the poll lists `lookup.sid` with `live: true`. `connection`: "open", "connecting", or "lost" (the
     connection by name was cut or never opened, and reopening it was refused or failed at least
     once). `ended`: null, or `{exitCode}` (a number or null) once the connection said `ended`.
     The answer is one of ended (with `exitCode`), stay, ask (look the name up), follow (with `sid`)
     and forgotten (the board server no longer knows the name). */
  function decide(input) {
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

  return {
    afterStart: afterStart,
    decide: decide,
  };
});
