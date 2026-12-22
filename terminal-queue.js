/* Hands a terminal's frames to xterm.js strictly in the order they arrived. xterm.js parses what
   `write` gives it later, from its own timer, and `resize` first parses everything still waiting
   at the old size; so a size is applied only once the output before it has been parsed, and the
   output after it reaches xterm.js only once the size has been applied. */
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.TerminalQueue = factory();
})(this, function () {
  "use strict";

  /* `term` is used only through `write(data, callback)`, `reset()` and `resize(cols, rows)`.
     `steps.reset()` runs right after the terminal has been reset, in the same turn,
     `steps.size(cols, rows)` runs after the terminal has been resized, and
     `steps.responder(isResponder)` runs for a responder frame. `steps.output()`, which may be left
     out, runs once xterm.js has parsed an output step, before the next step starts. */
  function TerminalQueue(term, steps) {
    this.term = term;
    this.steps = steps;
    this.waiting = [];
    /* The output step xterm.js has been given and has not reported parsed yet, or null. */
    this.writing = null;
    this.running = false;
    this.closed = false;
  }

  TerminalQueue.prototype.output = function (data) {
    this.append({ kind: "output", data: data });
  };

  TerminalQueue.prototype.reset = function () {
    this.append({ kind: "reset" });
  };

  TerminalQueue.prototype.size = function (cols, rows) {
    this.append({ kind: "size", cols: cols, rows: rows });
  };

  TerminalQueue.prototype.responder = function (isResponder) {
    this.append({ kind: "responder", responder: isResponder });
  };

  /* The step already with xterm.js cannot be taken back: xterm.js keeps its bytes even through a
     reset and reports them parsed later. So it stays in place, and the next connection's steps
     wait for it like any others. */
  TerminalQueue.prototype.drop = function () {
    if (this.closed) return;
    this.waiting = [];
  };

  TerminalQueue.prototype.close = function () {
    this.closed = true;
    this.waiting = [];
    this.writing = null;
    this.term = null;
    this.steps = null;
  };

  /* Whether the terminal's buffer shows everything received so far: no step waits and xterm.js has
     parsed all it was given. */
  TerminalQueue.prototype.isIdle = function () {
    return !this.writing && !this.waiting.length;
  };

  TerminalQueue.prototype.append = function (step) {
    if (this.closed) return;
    this.waiting.push(step);
    this.run();
  };

  /* Starts steps one after another until one is with xterm.js or none is left. A call from inside
     a running loop (a step's own callback, or a write callback xterm.js runs at once) only
     appends, and the loop already running picks the step up. */
  TerminalQueue.prototype.run = function () {
    if (this.running) return;
    this.running = true;
    try {
      while (!this.closed && !this.writing && this.waiting.length)
        this.start(this.waiting.shift());
    } finally {
      this.running = false;
    }
  };

  TerminalQueue.prototype.start = function (step) {
    var term = this.term;
    if (step.kind === "output") {
      var self = this;
      var token = {};
      this.writing = token;
      /* The next step starts inside this callback, in the same turn: waiting a turn per frame
         would let a background tab, whose timers are throttled, fall behind live output. */
      term.write(step.data, function () {
        if (self.writing !== token) return;
        self.writing = null;
        if (self.steps.output) self.steps.output();
        self.run();
      });
    } else if (step.kind === "reset") {
      term.reset();
      this.steps.reset();
    } else if (step.kind === "size") {
      term.resize(step.cols, step.rows);
      this.steps.size(step.cols, step.rows);
    } else {
      this.steps.responder(step.responder);
    }
  };

  return TerminalQueue;
});
