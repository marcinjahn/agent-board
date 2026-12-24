/* The rule of what the page shows of the state the server derives for a session (`derivedState` and
   `derivedNow` of a session in `GET /api/board`) and of the work it finished (`finishedAt` and
   `finishedNote`). */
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
    if (session.finishedAt) return view("finished", "Finished");
    if (derived.reason === "error") {
      return {
        kind: "your_turn",
        text: "Your turn: the last turn stopped on an error",
        error: true,
      };
    }
    return view("your_turn", "Your turn");
  }

  /* What the session said its finished work came to, or empty. */
  function outcome(session) {
    return session.finishedAt ? text(session.finishedNote) : "";
  }

  function nowLine(session, kind) {
    return kind === "working"
      ? text(object(session.derivedNow).text)
      : outcome(session);
  }

  /* What the page shows of `session`, or null when it has no derived state the page knows or has
     ended. `ended`: the page takes the session for ended. `needsYou`: how many decision and action
     items the user still owes it.
     The answer is `{kind, text, since, error, now, excerpt}`: `kind` is one of blocked, working, waiting,
     finished and your_turn; `since` is when the derived state began; `now` is the "now" line: while
     Claude is working what it does, else the outcome of finished work, empty when there is none;
     `excerpt` is the end of the session's last message, several lines, or empty.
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
    outcome: outcome,
    freshAt: freshAt,
  };
});
