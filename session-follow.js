/* The rule by which the page follows a session to its new sid: Claude Code gives a session a new sid
   after /clear or a resume, and the board reports the old sid's successor in `moved`. Also what
   happens to the terminal when the page replaces it. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.SessionFollow = factory();
})(this, function () {
  "use strict";

  /* The most steps of `moved` that are followed. */
  var MAX_STEPS = 10;

  /* The most polls in a row the page holds while a session is between its two hooks. */
  var WAIT_POLLS = 2;

  function own(object, key) {
    return Object.prototype.hasOwnProperty.call(object, key);
  }

  function find(sessions, sid) {
    for (var i = 0; i < sessions.length; i++) {
      if (sessions[i].id === sid) return sessions[i];
    }
    return null;
  }

  function mapping(moved) {
    return moved && typeof moved === "object" ? moved : {};
  }

  /* The last sid reached by following `moved` from `sid` that is in `sessions`, or null if the first
     step leads nowhere. A sid in `sessions` is followed whatever its state, so a session that has
     ended is reached as well. The walk stops at a sid it has already seen, at one that is not in
     `sessions`, and after MAX_STEPS steps. */
  function target(sid, sessions, moved) {
    var steps = mapping(moved);
    var seen = [sid];
    var current = sid;
    var last = null;
    for (var i = 0; i < MAX_STEPS; i++) {
      if (!own(steps, current)) break;
      var next = steps[current];
      if (typeof next !== "string" || seen.indexOf(next) !== -1) break;
      if (!find(sessions, next)) break;
      seen.push(next);
      last = next;
      current = next;
    }
    return last;
  }

  /* What the page does with the session `sid` it shows, on one board poll: follow it to its new sid
     (keeping `view`), hold (keep the terminal and do not act on this poll), or stay with the usual
     handling. Claude Code runs the SessionEnd hook for the old sid first, so the old sid shows as
     not live while still controllable; only the SessionStart hook of the new sid then moves the link.
     `hold` covers the moment between the two hooks.
     `terminalShown`: the terminal of `sid` was on screen before this poll, or the address names `sid`
     in the Control form. `connectionOpen`: the terminal connection for `sid` is open.
     `endedByConnection`: the server said over that connection that the session ended. `heldPolls`:
     how many polls in a row have already been held for `sid`. */
  function decide(input) {
    var wanted = find(input.sessions, input.sid);
    var next = target(input.sid, input.sessions, input.moved);
    if (!wanted) {
      return next === null
        ? { action: "stay" }
        : { action: "follow", sid: next, view: input.view };
    }
    if (!wanted.live && !wanted.controllable && next !== null) {
      return input.terminalShown
        ? { action: "follow", sid: next, view: input.view }
        : { action: "stay" };
    }
    if (
      !wanted.live &&
      input.terminalShown &&
      input.connectionOpen &&
      !input.endedByConnection &&
      input.heldPolls < WAIT_POLLS
    ) {
      return { action: "hold" };
    }
    return { action: "stay" };
  }

  /* What the terminal that replaces the one on screen takes over from it. `state` is the control
     state of the session now shown, `from` the sid the page has just followed it from (null if it
     followed none), `shown` the sid whose terminal is on screen, and `focusInTerminal` whether that
     terminal has the focus. `keepSize`: the same session host is behind both, so the size is not
     given back in between. `focus`: the focus goes into the new terminal; it is never taken from
     anywhere else. `keepMessage`: the message box keeps what it holds, since it is still the same
     session; otherwise it is emptied, so that a draft never reaches another one. */
  function terminalSwitch(input) {
    var followed =
      input.state === "live" &&
      input.from !== null &&
      input.from === input.shown;
    return {
      keepSize: followed,
      focus: followed && input.focusInTerminal,
      keepMessage: followed,
    };
  }

  return {
    MAX_STEPS: MAX_STEPS,
    WAIT_POLLS: WAIT_POLLS,
    target: target,
    decide: decide,
    terminalSwitch: terminalSwitch,
  };
});
