/* The rule of what the page shows of the state the server derives for a session (`derivedState` and
   `derivedNow` of a session in `GET /api/board`), beside what the session wrote itself. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.SessionState = factory();
})(this, function () {
  "use strict";

  var DERIVED_STATES = ["working", "blocked", "your_turn"];

  function object(value) {
    return value && typeof value === "object" ? value : {};
  }

  function text(value) {
    return value ? String(value) : "";
  }

  /* The time in milliseconds, or NaN for a missing or unreadable one, which makes every comparison
     with it false. */
  function time(iso) {
    return typeof iso === "string" ? Date.parse(iso) : NaN;
  }

  /* `updatedAt` is stored in whole seconds, so the turn's start is cut to them: a write in the same
     second as the start counts as made in the turn. */
  function writtenInTurn(session, derived) {
    var start = Math.floor(time(derived.turnStartedAt) / 1000) * 1000;
    return time(session.updatedAt) >= start;
  }

  function view(kind, label) {
    return { kind: kind, text: label, error: false };
  }

  /* The end of the last message, only while the state shown is that the turn is over and did not
     stop on an error. */
  function excerpt(session, result) {
    var over = ["waiting", "finished", "your_turn"].indexOf(result.kind) !== -1;
    return over && !result.error && typeof session.excerpt === "string"
      ? session.excerpt
      : "";
  }

  function match(session, derived, needsYou) {
    if (derived.state === "blocked")
      return view("blocked", "Blocked in the terminal");
    if (derived.state === "working")
      return view("working", "Claude is working");
    if (needsYou > 0) return view("waiting", "Waiting for you");
    if (session.state === "done" && writtenInTurn(session, derived))
      return view("finished", "Finished");
    if (derived.reason === "error") {
      return {
        kind: "your_turn",
        text: "Your turn: the last turn stopped on an error",
        error: true,
      };
    }
    return view("your_turn", "Your turn");
  }

  /* While Claude is working, the newer of the session's own `now` and the derived one. */
  function nowLine(session, kind) {
    var own = text(session.now);
    if (kind !== "working") return own;
    var derived = object(session.derivedNow);
    var at = time(derived.at);
    var written = time(session.updatedAt);
    var newer = !isNaN(at) && (isNaN(written) || at > written);
    return text(derived.text) && (newer || !own) ? text(derived.text) : own;
  }

  /* What the page shows of `session`, or null when it has no derived state the page knows or has
     ended. `ended`: the page takes the session for ended. `needsYou`: how many decision and action
     items the user still owes it.
     The answer is `{kind, text, since, error, now, excerpt}`: `kind` is one of blocked, working, waiting,
     finished and your_turn; `since` is when the derived state began; `now` is the "now" line, empty
     when there is none; `excerpt` is the end of the session's last message, several lines, or empty.
     `now` may come from the session's tool calls and `excerpt` is Claude's words, so both are
     inserted as text, never as HTML. */
  function shown(session, input) {
    var derived = object(session.derivedState);
    if (input.ended || DERIVED_STATES.indexOf(derived.state) === -1)
      return null;
    var result = match(session, derived, input.needsYou);
    result.since = text(derived.since);
    result.now = nowLine(session, result.kind);
    result.excerpt = excerpt(session, result);
    return result;
  }

  /* The latest time at which something was heard of `session`, as written; empty when none can be
     read. */
  function freshAt(session) {
    return [
      session.updatedAt,
      object(session.derivedState).since,
      object(session.derivedNow).at,
    ].reduce(function (latest, iso) {
      var at = time(iso);
      if (isNaN(at)) return latest;
      return latest === "" || at > time(latest) ? iso : latest;
    }, "");
  }

  return {
    shown: shown,
    freshAt: freshAt,
  };
});
