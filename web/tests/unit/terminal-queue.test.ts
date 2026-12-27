import assert from "node:assert";
import { test } from "vitest";

import xterm from "@xterm/xterm/lib/xterm.js";
import type { Terminal as XtermTerminal } from "@xterm/xterm";
import { TerminalQueue } from "../../src/rules/terminal-queue.ts";
import type { QueueSteps, QueueTerminal } from "../../src/rules/terminal-queue.ts";
import type { SizeFact } from "../../src/rules/terminal-size.ts";

const { Terminal } = xterm;

function newTerminal(cols: number, rows: number) {
  return new Terminal({ allowProposedApi: true, cols: cols, rows: rows });
}

type Calls = {
  reset: number;
  size: number[][];
  responder: boolean[];
  facts: SizeFact[];
  order: string[];
};

const FACT: SizeFact = {
  generation: 1,
  owner: "you",
  cols: 97,
  rows: 43,
  answered: 1,
  outcome: "applied",
};

/* What the page does after each step, recorded, with the order the steps ran in. */
function recordingSteps(
  onResponder?: (isResponder: boolean) => void,
): QueueSteps & { calls: Calls } {
  const calls: Calls = { reset: 0, size: [], responder: [], facts: [], order: [] };
  return {
    calls: calls,
    reset: function () {
      calls.reset += 1;
      calls.order.push("reset");
    },
    size: function (cols, rows) {
      calls.size.push([cols, rows]);
      calls.order.push("size");
    },
    responder: function (isResponder) {
      calls.responder.push(isResponder);
      calls.order.push("responder");
      if (onResponder) onResponder(isResponder);
    },
    fact: function (fact) {
      calls.facts.push(fact);
      calls.order.push("fact");
    },
  };
}

/* The text of a screen row (1-based). A resize that shrinks the terminal below the cursor scrolls
   the buffer, so the viewport starts at baseY rather than at line 0. */
function row(term: XtermTerminal, n: number) {
  const buffer = term.buffer.active;
  return buffer.getLine(buffer.baseY + n - 1)!.translateToString(true);
}

/* Resolves when the queue has run its last step, which the test makes a responder step. */
function finished() {
  let resolve!: () => void;
  const promise = new Promise<void>(function (r) {
    resolve = r;
  });
  return { promise: promise, done: resolve };
}

/* Resolves once xterm.js has parsed everything it was given before this call. */
function parsed(term: XtermTerminal) {
  return new Promise<void>(function (resolve) {
    term.write("", resolve);
  });
}

test("a reset, size, snapshot and responder in one turn leave the snapshot where the new size puts it", async function () {
  const term = newTerminal(80, 24);
  const end = finished();
  const steps = recordingSteps(end.done);
  const queue = new TerminalQueue(term, steps);

  queue.reset();
  queue.size(97, 43);
  queue.output("\x1b[30;85HFAR\x1b[43;1HLAST");
  queue.responder(true);
  await end.promise;

  assert.strictEqual(term.cols, 97);
  assert.strictEqual(term.rows, 43);
  assert.strictEqual(row(term, 30).indexOf("FAR"), 84);
  assert.strictEqual(row(term, 43), "LAST");
  assert.deepStrictEqual(steps.calls.order, ["reset", "size", "responder"]);
});

test("output after a size is placed for the new size, growing and shrinking", async function () {
  const grown = newTerminal(80, 24);
  const grownEnd = finished();
  const growing = new TerminalQueue(grown, recordingSteps(grownEnd.done));
  growing.size(120, 40);
  growing.output("\x1b[35;100HGROWN");
  growing.responder(true);
  await grownEnd.promise;

  assert.strictEqual(grown.cols, 120);
  assert.strictEqual(grown.rows, 40);
  assert.strictEqual(row(grown, 35).indexOf("GROWN"), 99);

  const shrunk = newTerminal(120, 40);
  const shrunkEnd = finished();
  const shrinking = new TerminalQueue(shrunk, recordingSteps(shrunkEnd.done));
  shrinking.size(60, 20);
  shrinking.output("\x1b[18;50HSHRUNK");
  shrinking.responder(true);
  await shrunkEnd.promise;

  assert.strictEqual(shrunk.cols, 60);
  assert.strictEqual(shrunk.rows, 20);
  assert.strictEqual(row(shrunk, 18).indexOf("SHRUNK"), 49);
});

test("output before a size is drawn at the size before and output after it at the size after", async function () {
  const term = newTerminal(80, 24);
  const line = "0123456789".repeat(10);
  const before: { first?: string; second?: string } = {};
  const end = finished();
  /* The first responder step sits between the two sizes' outputs and reads the screen as it is
     then; growing the terminal afterwards reflows the wrapped line, so it cannot be read later. */
  const steps = recordingSteps(function (isResponder) {
    if (isResponder) {
      before.first = row(term, 1);
      before.second = row(term, 2);
    } else {
      end.done();
    }
  });
  const queue = new TerminalQueue(term, steps);

  queue.output(line);
  queue.responder(true);
  queue.size(120, 40);
  queue.output("\x1b[10;1H" + line);
  queue.responder(false);
  await end.promise;

  assert.strictEqual(before.first, line.slice(0, 80));
  assert.strictEqual(before.second, line.slice(80));
  assert.strictEqual(row(term, 10), line);
  assert.strictEqual(row(term, 11), "");
});

test("steps not started when the connection drops do not run, and nothing runs after close", async function () {
  const dropped = newTerminal(80, 24);
  const droppedSteps = recordingSteps();
  const queue = new TerminalQueue(dropped, droppedSteps);

  queue.output("pending");
  queue.size(97, 43);
  queue.fact(FACT);
  queue.responder(true);
  queue.drop();
  await parsed(dropped);

  assert.deepStrictEqual(droppedSteps.calls, {
    reset: 0,
    size: [],
    responder: [],
    facts: [],
    order: [],
  });
  assert.strictEqual(dropped.cols, 80);
  assert.strictEqual(dropped.rows, 24);
  assert.strictEqual(row(dropped, 1), "pending");

  const real = newTerminal(80, 24);
  const touched: string[] = [];
  let closed = false;
  const watched: QueueTerminal = {
    write: function (data, callback) {
      if (closed) touched.push("write");
      return real.write(data, callback);
    },
    reset: function () {
      if (closed) touched.push("reset");
      return real.reset();
    },
    resize: function (cols, rows) {
      if (closed) touched.push("resize");
      return real.resize(cols, rows);
    },
  };
  const closedSteps = recordingSteps();
  const closing = new TerminalQueue(watched, closedSteps);

  closing.output("in flight");
  closing.size(97, 43);
  closing.responder(true);
  closing.close();
  closed = true;
  closing.output("more");
  closing.reset();
  closing.size(120, 40);
  closing.responder(false);
  closing.drop();
  closing.close();
  await parsed(real);

  assert.deepStrictEqual(touched, []);
  assert.deepStrictEqual(closedSteps.calls, {
    reset: 0,
    size: [],
    responder: [],
    facts: [],
    order: [],
  });
  assert.strictEqual(real.cols, 80);
  assert.strictEqual(real.rows, 24);
});

test("output that switched to the alternate screen before the connection dropped does not outlive the next reset", async function () {
  const term = newTerminal(80, 24);
  const end = finished();
  const steps = recordingSteps(end.done);
  const queue = new TerminalQueue(term, steps);

  queue.output("\x1b[?1049hALTERNATE");
  queue.drop();

  queue.reset();
  queue.size(97, 43);
  queue.output("\x1b[30;85HSNAPSHOT");
  queue.responder(true);
  await end.promise;

  assert.strictEqual(term.buffer.active.type, "normal");
  assert.strictEqual(term.cols, 97);
  assert.strictEqual(term.rows, 43);
  assert.strictEqual(row(term, 30).indexOf("SNAPSHOT"), 84);
  assert.deepStrictEqual(steps.calls, {
    reset: 1,
    size: [[97, 43]],
    responder: [true],
    facts: [],
    order: ["reset", "size", "responder"],
  });
});

test("two thousand small frames are drawn within a few timer turns", async function () {
  const term = newTerminal(80, 24);
  const end = finished();
  let turns = 0;
  let turnsAtResponder = -1;
  let running = true;
  function tick() {
    turns += 1;
    if (running) setTimeout(tick, 0);
  }
  const steps = recordingSteps(function () {
    turnsAtResponder = turns;
    running = false;
    end.done();
  });
  const queue = new TerminalQueue(term, steps);

  setTimeout(tick, 0);
  for (let i = 0; i < 2000; i++)
    queue.output("frame " + String(i).padStart(4, "0") + " xxxxx\r\n");
  queue.responder(true);
  await end.promise;

  assert.ok(
    turnsAtResponder <= 10,
    "the frames took " + turnsAtResponder + " timer turns",
  );
  assert.strictEqual(row(term, 23), "frame 1999 xxxxx");
});

test("a responder step takes effect only after the output before it is in the buffer", async function () {
  const term = newTerminal(80, 24);
  const end = finished();
  let seen: string | null = null;
  const steps = recordingSteps(function () {
    seen = row(term, 1);
    end.done();
  });
  const queue = new TerminalQueue(term, steps);

  queue.output("before the responder");
  queue.responder(true);
  await end.promise;

  assert.strictEqual(seen, "before the responder");
});

test("a size fact takes effect after the size and the output before it, and before the size after it", async function () {
  const term = newTerminal(80, 24);
  const end = finished();
  const steps = recordingSteps(end.done);
  const seen: { fact: SizeFact; size: number[]; text: string }[] = [];
  steps.fact = function (fact) {
    seen.push({ fact: fact, size: [term.cols, term.rows], text: row(term, 1) });
  };
  const queue = new TerminalQueue(term, steps);

  queue.output("before");
  queue.size(97, 43);
  queue.output(" the fact");
  queue.fact(FACT);
  queue.size(120, 40);
  queue.output(", after it");
  queue.responder(true);
  await end.promise;

  assert.deepStrictEqual(seen, [{ fact: FACT, size: [97, 43], text: "before the fact" }]);
});

test("the queue is idle before a write and after it, not while a step waits or is being parsed", async function () {
  const term = newTerminal(80, 24);
  const end = finished();
  const queue = new TerminalQueue(term, recordingSteps(end.done));
  assert.strictEqual(queue.isIdle(), true);

  queue.output("only");
  assert.strictEqual(queue.isIdle(), false);
  await parsed(term);
  assert.strictEqual(queue.isIdle(), true);

  queue.output("first");
  queue.responder(true);
  queue.drop();
  assert.strictEqual(queue.isIdle(), false, "a dropped connection's output is still parsed");
  queue.responder(true);
  await end.promise;
  assert.strictEqual(queue.isIdle(), true);
});

test("the output step runs once for each parsed chunk, before the next step starts", async function () {
  const term = newTerminal(80, 24);
  const end = finished();
  const steps = recordingSteps(end.done);
  const seen: { text: string; idle: boolean }[] = [];
  steps.output = function () {
    steps.calls.order.push("output");
    seen.push({ text: row(term, 1), idle: queue.isIdle() });
  };
  const queue = new TerminalQueue(term, steps);

  queue.output("one");
  queue.size(97, 43);
  queue.output(" two");
  queue.responder(true);
  await end.promise;
  queue.output(" three");
  await parsed(term);

  assert.deepStrictEqual(steps.calls.order, ["output", "size", "output", "responder", "output"]);
  assert.deepStrictEqual(seen, [
    { text: "one", idle: false },
    { text: "one two", idle: false },
    { text: "one two three", idle: true },
  ]);
});

test("the output step does not run for a chunk parsed after close, and may close the queue itself", async function () {
  const term = newTerminal(80, 24);
  let outputs = 0;
  const steps = recordingSteps();
  steps.output = function () {
    outputs += 1;
  };
  const closed = new TerminalQueue(term, steps);
  closed.output("in flight");
  closed.close();
  await parsed(term);
  assert.strictEqual(outputs, 0);

  const closing = new TerminalQueue(term, steps);
  steps.output = function () {
    outputs += 1;
    closing.close();
  };
  closing.output("last");
  closing.responder(true);
  await parsed(term);
  assert.strictEqual(outputs, 1);
  assert.deepStrictEqual(steps.calls.responder, []);
});
