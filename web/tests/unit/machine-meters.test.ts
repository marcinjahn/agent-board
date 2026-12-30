import assert from "node:assert";
import { test } from "vitest";

import type { MachineReply, MachineSession } from "../../src/payloads.ts";
import type { Answered } from "../../src/rules/answered.ts";
import {
  cpuGraph,
  isMachineMissing,
  isMachineReply,
  isUnmetered,
  machinePlots,
  machineView,
  memoryGraph,
  sessionFigure,
  sessionsByUse,
} from "../../src/rules/machine-meters.ts";
import measuring from "../fixtures/payloads/machine-measuring.ts";
import metered from "../fixtures/payloads/machine.ts";

const GIB = 2 ** 30;
const START = Date.parse("2030-01-01T04:00:00Z");

/* The words as they read, with every space a plain one. */
const plain = (value: unknown): unknown =>
  JSON.parse(JSON.stringify(value).replaceAll("\u00a0", " "));

const answered = (reply: Partial<MachineReply>): Answered<MachineReply> => ({
  kind: "answered",
  at: 0,
  reply: { ...measuring, ...reply },
});

const at = (seconds: number) => new Date(START + seconds * 1000).toISOString();

const cpu = (...points: [seconds: number, percent: number][]) =>
  answered({
    cpu: {
      state: "ok",
      percent: points.at(-1)?.[1],
      history: points.map(([seconds, percent]) => ({
        at: at(seconds),
        percent,
      })),
    },
  });

const memory = (usedBytes: number, totalBytes: number) =>
  answered({
    memory: { state: "ok", usedBytes, totalBytes, history: [] },
  });

const session = (
  sessionId: string,
  cpuPercent: number,
  memoryBytes: number,
): MachineSession => ({ sessionId, state: "ok", cpuPercent, memoryBytes });

const sessions = (...list: MachineSession[]) =>
  answered({
    memory: {
      state: "ok",
      usedBytes: 8 * GIB,
      totalBytes: 16 * GIB,
      history: [],
    },
    sessions: {
      state: "ok",
      list,
      other: { cpuPercent: 80, memoryBytes: 4 * GIB },
    },
  });

test("the server's answers are told apart from anything else", () => {
  for (const reply of [metered, measuring]) assert.ok(isMachineReply(reply));
  for (const other of [null, "no", {}, { cpu: {}, memory: {} }])
    assert.ok(!isMachineReply(other));
});

test("nothing is told before an answer or without the route", () => {
  for (const held of [{ kind: "awaited" }, { kind: "absent" }] as const) {
    assert.strictEqual(machineView(held), null);
    assert.strictEqual(cpuGraph(held, 60, 20), null);
    assert.strictEqual(memoryGraph(held, 60, 20), null);
    assert.strictEqual(sessionsByUse(held), null);
    assert.strictEqual(sessionFigure(held, "a", false, "full"), null);
  }
});

test("CPU is a whole percentage, memory what is used of the total and its percentage", () => {
  assert.deepStrictEqual(plain(machineView(answered(metered))), {
    cpu: {
      state: "ok",
      words: null,
      figure: "42%",
      percent: "42%",
      share: 0.42,
    },
    memory: {
      state: "ok",
      words: null,
      figure: "9.1 of 16 GiB",
      percent: "57%",
      share: 9771051008 / (16 * GIB),
    },
  });
  const odd = machineView(memory(2 * GIB, 15.5 * GIB));
  assert.strictEqual(plain(odd?.memory.figure), "2.0 of 15.5 GiB");
});

test("a meter without figures says why", () => {
  const view = machineView(
    answered({
      cpu: { state: "measuring", history: [] },
      memory: { state: "not_available", history: [] },
    }),
  );
  assert.strictEqual(view?.cpu.words, "measuring");
  assert.strictEqual(view?.memory.words, "not available");
  assert.strictEqual(view?.memory.figure, null);
});

test("neither meter can be told only when both are not available", () => {
  const lost = { state: "not_available", history: [] };
  assert.ok(isUnmetered({ ...measuring, cpu: lost, memory: lost }));
  assert.ok(!isUnmetered({ ...measuring, cpu: lost }));
});

test("the machine is missing without the route or with neither meter, but not before an answer", () => {
  const lost = { state: "not_available", history: [] };
  assert.ok(isMachineMissing({ kind: "absent" }));
  assert.ok(isMachineMissing(answered({ cpu: lost, memory: lost })));
  assert.ok(!isMachineMissing({ kind: "awaited" }));
  assert.ok(!isMachineMissing(answered({ cpu: lost })));
});

test("a graph ends at its newest point and spans five minutes of any size", () => {
  const graph = cpuGraph(cpu([0, 100], [10, 50], [20, 0]), 300, 40);
  assert.deepStrictEqual(graph, {
    kind: "drawn",
    segments: [
      [
        { x: 280, y: 0 },
        { x: 290, y: 20 },
        { x: 300, y: 40 },
      ],
    ],
    highest: "100%",
  });
});

test("points older than five minutes are dropped, also from the highest", () => {
  const graph = cpuGraph(cpu([0, 90], [5, 20], [9, 30], [310, 10]), 30, 10);
  assert.strictEqual(graph?.kind, "measuring");
  const kept = cpuGraph(cpu([0, 90], [295, 20], [305, 30]), 30, 10);
  assert.ok(kept?.kind === "drawn");
  assert.strictEqual(kept.highest, "30%");
  assert.strictEqual(kept.segments[0]!.length, 2);
});

test("a hole is not bridged, and a point alone between holes draws nothing", () => {
  const graph = cpuGraph(
    cpu([0, 10], [15, 20], [31, 95], [50, 30], [55, 40]),
    300,
    100,
  );
  assert.ok(graph?.kind === "drawn");
  assert.deepStrictEqual(
    graph.segments.map((points) => points.map(({ x }) => x)),
    [
      [245, 260],
      [295, 300],
    ],
  );
  assert.strictEqual(graph.highest, "40%");
});

test("without two neighbouring points or a meter that is told there is no line", () => {
  const none = { kind: "measuring", words: "measuring" };
  const lost = answered({
    cpu: {
      state: "not_available",
      history: [
        { at: at(0), percent: 1 },
        { at: at(5), percent: 1 },
      ],
    },
  });
  for (const held of [cpu(), cpu([0, 5]), cpu([0, 5], [60, 5]), lost])
    assert.deepStrictEqual(cpuGraph(held, 60, 20), none);
});

test("the memory graph reaches from nothing to the total", () => {
  const graph = memoryGraph(answered(metered), 300, 160);
  assert.ok(graph?.kind === "drawn");
  assert.deepStrictEqual(graph.segments[0]!.at(-1), {
    x: 300,
    y: 160 - (9771051008 / (16 * GIB)) * 160,
  });
  assert.strictEqual(plain(graph.highest), "9.1 GiB");
});

test("a session's figure has three forms", () => {
  const held = sessions(session("a", 6.4, 1.4 * GIB));
  const figure = (form: "full" | "short" | "head") =>
    plain(sessionFigure(held, "a", false, form));
  assert.strictEqual(figure("full"), "6% · 1.4 GiB");
  assert.strictEqual(figure("short"), "6%");
  assert.strictEqual(figure("head"), "CPU 6% · 1.4 GiB");
});

test("a size below a tenth of a GiB is in whole MiB", () => {
  const expected: [bytes: number, text: string][] = [
    [50 * 2 ** 20, "0% · 50 MiB"],
    [0.1 * GIB, "0% · 0.1 GiB"],
  ];
  for (const [bytes, text] of expected) {
    const held = sessions(session("a", 0, bytes));
    assert.strictEqual(plain(sessionFigure(held, "a", false, "full")), text);
  }
});

test("there is no figure for a session that is not measured, not listed or ended", () => {
  const held = sessions(session("a", 6, GIB), {
    sessionId: "new",
    state: "measuring",
  });
  assert.strictEqual(sessionFigure(held, "new", false, "full"), null);
  assert.strictEqual(sessionFigure(held, "gone", false, "full"), null);
  assert.strictEqual(sessionFigure(held, "a", true, "full"), null);
});

test("the large plots say their value, their scale and the highest one", () => {
  const held = answered({
    cpu: {
      state: "ok",
      percent: 23,
      history: [
        { at: at(0), percent: 72 },
        { at: at(5), percent: 23 },
      ],
    },
    memory: {
      state: "ok",
      usedBytes: 9 * GIB,
      totalBytes: 16 * GIB,
      history: [
        { at: at(0), usedBytes: 10 * GIB },
        { at: at(5), usedBytes: 9 * GIB },
      ],
    },
  });
  const plots = machinePlots(held, null, 600, 80);
  assert.deepStrictEqual(plain({ ...plots?.cpu, graph: null }), {
    fact: null,
    now: "23%",
    scale: { top: "100%", half: "50%" },
    graph: null,
    words: null,
    spoken: "CPU 23% now, highest 72%",
  });
  assert.deepStrictEqual(plain({ ...plots?.memory, graph: null }), {
    fact: "9.0 of 16 GiB",
    now: "56%",
    scale: { top: "16 GiB", half: "8 GiB" },
    graph: null,
    words: null,
    spoken: "Memory 9.0 of 16 GiB, 56% now, highest 10.0 GiB",
  });
});

test("a plot without a line says why, also before the first answer", () => {
  const untold = machinePlots(
    answered({
      cpu: { state: "ok", percent: 5, history: [] },
      memory: { state: "not_available", history: [] },
    }),
    null,
    600,
    80,
  );
  assert.deepStrictEqual(
    [untold?.cpu.words, untold?.cpu.spoken],
    ["measuring", "CPU 5% now"],
  );
  assert.deepStrictEqual(
    [untold?.memory.words, untold?.memory.scale, untold?.memory.spoken],
    ["not available", null, "Memory not available"],
  );
  const awaited = machinePlots({ kind: "awaited" }, null, 600, 80);
  assert.deepStrictEqual(
    [awaited?.cpu.words, awaited?.cpu.now, awaited?.cpu.spoken],
    ["measuring", null, "CPU measuring"],
  );
  assert.strictEqual(machinePlots({ kind: "absent" }, null, 600, 80), null);
});

test("both plots say why no answer can come, and stand nowhere for a server without the figures", () => {
  const why = "The host is not reached.";
  const plots = machinePlots({ kind: "awaited" }, why, 600, 80);
  assert.deepStrictEqual(
    [plots?.cpu, plots?.memory].map((plot) => [
      plot?.words,
      plot?.now,
      plot?.fact,
      plot?.spoken,
    ]),
    [
      [why, null, null, "CPU: The host is not reached"],
      [why, null, null, "Memory: The host is not reached"],
    ],
  );
  assert.strictEqual(machinePlots({ kind: "absent" }, why, 600, 80), null);
});

test("sessions stand by CPU, then memory, then as listed, with the unmeasured after them", () => {
  const view = sessionsByUse(
    sessions(
      { sessionId: "blind", state: "cannot_be_read" },
      session("small", 5, GIB),
      session("first", 5, 2 * GIB),
      { sessionId: "new", state: "measuring" },
      session("busy", 40, GIB),
      session("second", 5, 2 * GIB),
    ),
  );
  assert.deepStrictEqual(
    view?.rows.map(({ sessionId }) => sessionId),
    ["busy", "first", "second", "small", "blind", "new"],
  );
  assert.deepStrictEqual(
    view?.rows.slice(4).map(({ words }) => words),
    ["cannot be read", "measuring"],
  );
  assert.deepStrictEqual(
    view?.top.map(({ sessionId }) => sessionId),
    ["busy", "first"],
  );
  assert.deepStrictEqual(plain(view?.other), {
    label: "Other on this PC",
    figure: "80% · 4.0 GiB",
    cpu: "80%",
    memory: "4.0 GiB",
    cpuShare: 0.8,
  });
});

test("only measured sessions are among those that use the most", () => {
  const view = sessionsByUse(answered(metered));
  assert.deepStrictEqual(
    view?.top.map(({ sessionId }) => sessionId),
    ["sample-working"],
  );
});

test("sessions that are not told yet say so", () => {
  assert.deepStrictEqual(sessionsByUse(answered(measuring)), {
    words: "measuring",
    rows: [],
    other: null,
    top: [],
  });
});
