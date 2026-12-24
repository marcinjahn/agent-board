/* The rule of which state a session is in and of all that the page shows of it: the state the
   server derives (`derivedState` and `derivedNow` of a session in `GET /api/board`), the work it
   finished (`finishedAt` and `finishedNote`), its start and end, and what went wrong with it. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.SessionState = factory();
})(this, function () {
  "use strict";

  var QUIET_AFTER_MIN = 30;

  var DERIVED_STATES = ["working", "blocked", "your_turn"];

  /* What is shown of each state. `headerText` is there only where it is not the label. */
  var STATES = {
    ended: {
      label: "Ended",
      headerText: "Session ended",
      tone: "neutral",
      shape: "border",
    },
    ending: { label: "Ending", tone: "neutral", shape: "half" },
    starting: { label: "Starting", tone: "neutral", shape: "word" },
    blocked: {
      label: "Blocked in the terminal",
      tone: "warn",
      shape: "square",
    },
    quiet: {
      label: "Working, no word for " + QUIET_AFTER_MIN + " min",
      tone: "neutral",
      shape: "ring",
    },
    working: { label: "Claude is working", tone: "accent", shape: "disc" },
    waiting: { label: "Waiting for you", tone: "warn", shape: "count" },
    finished: { label: "Finished", tone: "ok", shape: "check" },
    error: {
      label: "Stopped on an error",
      headerText: "Your turn: the last turn stopped on an error",
      tone: "warn",
      shape: "cross",
    },
    your_turn: { label: "Your turn", tone: "neutral", shape: "chevron" },
    none: { label: "", headerText: "Idle", tone: "neutral", shape: "" },
  };

  function object(value) {
    return value && typeof value === "object" ? value : {};
  }

  function text(value) {
    return typeof value === "string" ? value : "";
  }

  /* The time in milliseconds, or NaN for a missing or unreadable one, which makes every comparison
     with it false. */
  function time(iso) {
    return typeof iso === "string" ? Date.parse(iso) : NaN;
  }

  /* The session's derived state, or an empty object when it has none the page knows. */
  function derivedOf(session) {
    var derived = object(session.derivedState);
    return DERIVED_STATES.indexOf(derived.state) === -1 ? {} : derived;
  }

  /* The latest time at which something was heard of `session`, NaN when none can be read. */
  function heardAt(session) {
    return [
      session.updatedAt,
      object(session.derivedState).since,
      object(session.derivedNow).at,
    ].reduce(function (latest, iso) {
      var at = time(iso);
      return isNaN(at) || at < latest ? latest : at;
    }, NaN);
  }

  function isQuiet(session, now) {
    return now - heardAt(session) > QUIET_AFTER_MIN * 60 * 1000;
  }

  /* The first state that applies; the derived ones follow in derivedStateOf(). */
  function stateOf(session, facts) {
    if (facts.ended) return "ended";
    if (isOver(session, facts)) return "none";
    if (facts.ending === "ending") return "ending";
    if (session.starting === true) return "starting";
    return derivedStateOf(session, facts);
  }

  function derivedStateOf(session, facts) {
    var derived = derivedOf(session);
    if (derived.state === "blocked") return "blocked";
    if (derived.state === "working")
      return isQuiet(session, facts.now) ? "quiet" : "working";
    if (derived.state !== "your_turn") return "none";
    if (facts.needsYou > 0) return "waiting";
    if (text(session.finishedAt)) return "finished";
    if (derived.reason === "error") return "error";
    return "your_turn";
  }

  /* Whether it is a starting session whose terminal may not be connected again. */
  function isOver(session, facts) {
    return session.starting === true && !!facts.over;
  }

  function troubledDelivery(deliveries) {
    var troubled = (deliveries || []).filter(function (delivery) {
      return delivery.trouble;
    });
    var bad = troubled.filter(function (delivery) {
      return delivery.tone === "bad";
    });
    return bad[0] || troubled[0] || null;
  }

  /* What went wrong with the session, the first that applies, or null. After the end the items
     themselves say what became of an answer. */
  function troubleOf(session, facts) {
    if (!facts.ended && isOver(session, facts)) return null;
    if (text(session.unreadable))
      return { text: "This board could not be read", tone: "bad" };
    if (facts.ended) return null;
    var delivery = troubledDelivery(facts.deliveries);
    if (delivery) return { text: delivery.text, tone: delivery.tone };
    if (facts.ending === "failed")
      return { text: "Could not be ended", tone: "bad" };
    return null;
  }

  function nowLine(session, facts) {
    if (!facts.ended && derivedOf(session).state === "working")
      return text(object(session.derivedNow).text);
    return text(session.finishedAt) ? text(session.finishedNote) : "";
  }

  /* Taken from the derived state, so a session being ended keeps it. */
  function excerptOf(session, facts) {
    var over =
      ["waiting", "finished", "your_turn"].indexOf(
        derivedStateOf(session, facts),
      ) !== -1;
    return over && !facts.ended ? text(session.excerpt) : "";
  }

  function sinceOf(session, state) {
    return ["ended", "ending", "starting", "none"].indexOf(state) === -1
      ? text(derivedOf(session).since)
      : "";
  }

  /* Which state `session` is in and what the page shows of it. No field of the session is taken to
     be well formed. `facts` is what the page knows beside it:
     `ended`: the page takes the session for ended. `ending`: "ending" while it is being ended,
     "failed" when that failed, else null. `over`: the terminal of this starting session may not be
     connected again. `needsYou`: how many decision and action items the user still owes it.
     `count`: the number shown, which has the mirrored items too. `deliveries`: what ItemRules says
     of the deliveries of its items, without the nulls. `now`: the time in milliseconds.
     The answer is `{state, label, headerText, tone, shape, count, trouble, since, now, excerpt}`:
     `state` is a name in STATES; `label` is its text on a tab and `headerText` the one in the
     header; `shape` is the mark drawn for it; `trouble` is `{text, tone}` or null; `since` is when
     the derived state began, or empty; `now` is the "now" line: while Claude is working what it
     does, else the outcome of finished work, empty when there is none; `excerpt` is the end of the
     session's last message, several lines, or empty.
     `now` may come from the session's tool calls and `excerpt` is Claude's words, so both are
     inserted as text, never as HTML. */
  function shown(session, facts) {
    var known = object(session);
    var state = stateOf(known, facts);
    var look = STATES[state];
    return {
      state: state,
      label: look.label,
      headerText: look.headerText || look.label,
      tone: look.tone,
      shape: look.shape,
      count: facts.count,
      trouble: troubleOf(known, facts),
      since: sinceOf(known, state),
      now: nowLine(known, facts),
      excerpt: excerptOf(known, facts),
    };
  }

  return { shown: shown };
});
