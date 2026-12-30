/* What is shown of the CPU and memory of the server's machine: the meters, their graph lines and
   what each session uses of them. */

import type {
  MachineReply,
  MachineSession,
  MeterState,
  UsedResources,
} from "../payloads.ts";
import type { Answered } from "./answered.ts";
import { instant, unbroken } from "./time-ago.ts";

export type Meter = {
  state: "ok" | "measuring" | "not_available";
  /** Stands in place of the figures. */
  words: string | null;
  figure: string | null;
  percent: string | null;
  /** Of a bar, from 0 to 1. */
  share: number | null;
};

export type Point = { x: number; y: number };

export type Graph =
  | { kind: "measuring"; words: string }
  /** Each segment has two points or more. */
  | { kind: "drawn"; segments: Point[][]; highest: string };

export type UseRow = {
  sessionId: string;
  state: "ok" | "measuring" | "cannot_be_read";
  /** Stands in place of the figure. */
  words: string | null;
  /** Both of the two below, as one. */
  figure: string | null;
  cpu: string | null;
  memory: string | null;
  cpuShare: number | null;
};

type Used = Pick<UseRow, "figure" | "cpu" | "memory" | "cpuShare">;

export type OtherRow = Used & { label: string };

/* What is shown of one meter beside and in its large graph. */
export type Plot = {
  /** Stands beside the name. */
  fact: string | null;
  /** The newest value. */
  now: string | null;
  /** What the lines above the graph and at half of its height stand for. */
  scale: { top: string; half: string } | null;
  graph: Graph | null;
  /** Stands in the middle where there is no line. */
  words: string | null;
  spoken: string;
};

export type SessionsByUse = {
  /** Stands in place of the rows. */
  words: string | null;
  rows: UseRow[];
  other: OtherRow | null;
  /** The two sessions that use the most. */
  top: UseRow[];
};

/* "head" names what its first number is. */
export type FigureForm = "full" | "short" | "head";

const MEASURING = "measuring";
const NOT_AVAILABLE = "not available";
const CANNOT_BE_READ = "cannot be read";
const OTHER = "Other on this PC";

const GIB = 2 ** 30;
const MIB = 2 ** 20;

const AXIS_MS = 5 * 60000;
/* Two points further apart than this have a hole between them. */
const HOLE_MS = 15000;

export function isMachineReply(body: unknown): body is MachineReply {
  const sent = body as Partial<MachineReply> | null;
  return [
    sent?.cpu?.history,
    sent?.memory?.history,
    sent?.sessions?.list,
  ].every((list) => Array.isArray(list));
}

/* The server can tell neither of the two. */
export function isUnmetered({ cpu, memory }: MachineReply): boolean {
  return cpu.state === "not_available" && memory.state === "not_available";
}

/* The server is known to tell nothing of its machine. */
export function isMachineMissing(held: Answered<MachineReply>): boolean {
  return (
    held.kind === "absent" ||
    (held.kind === "answered" && isUnmetered(held.reply))
  );
}

export function machineView(
  held: Answered<MachineReply>,
): { cpu: Meter; memory: Meter } | null {
  if (held.kind !== "answered") return null;
  return {
    cpu: cpuMeter(held.reply.cpu),
    memory: memoryMeter(held.reply.memory),
  };
}

export function cpuGraph(
  held: Answered<MachineReply>,
  width: number,
  height: number,
): Graph | null {
  if (held.kind !== "answered") return null;
  const { state, history } = held.reply.cpu;
  const values = history.map(({ at, percent }) => ({ at, value: percent }));
  return graph(state, values, 100, percentText, width, height);
}

export function memoryGraph(
  held: Answered<MachineReply>,
  width: number,
  height: number,
): Graph | null {
  if (held.kind !== "answered") return null;
  const { state, history, totalBytes } = held.reply.memory;
  const values = history.map(({ at, usedBytes }) => ({
    at,
    value: usedBytes,
  }));
  return graph(state, values, totalBytes, size, width, height);
}

/* Null where the server tells nothing of its machine. Before its answer both plots stand, so that they
   keep their room, and say `whyNone`, or that they are measuring where there is no such reason. */
export function machinePlots(
  held: Answered<MachineReply>,
  whyNone: string | null,
  width: number,
  height: number,
): { cpu: Plot; memory: Plot } | null {
  if (isMachineMissing(held)) return null;
  const view = machineView(held);
  const total =
    held.kind === "answered" ? held.reply.memory.totalBytes : undefined;
  return {
    cpu: plot({
      name: "CPU",
      meter: view?.cpu,
      whyNone,
      fact: null,
      scale: { top: "100%", half: "50%" },
      graph: cpuGraph(held, width, height),
    }),
    memory: plot({
      name: "Memory",
      meter: view?.memory,
      whyNone,
      fact: view?.memory.figure ?? null,
      scale: total
        ? {
            top: unbroken(gibCount(total) + " GiB"),
            half: unbroken(gibCount(total / 2) + " GiB"),
          }
        : null,
      graph: memoryGraph(held, width, height),
    }),
  };
}

/* The figure of one session, as a string so that a computed signal changes only with it; null where
   there is none to show. */
export function sessionFigure(
  held: Answered<MachineReply>,
  sessionId: string,
  hasEnded: boolean,
  form: FigureForm,
): string | null {
  if (held.kind !== "answered" || hasEnded) return null;
  const session = held.reply.sessions.list.find(
    (listed) => listed.sessionId === sessionId,
  );
  return session?.state === "ok" ? figure(session, form) : null;
}

export function sessionsByUse(
  held: Answered<MachineReply>,
): SessionsByUse | null {
  if (held.kind !== "answered") return null;
  const { sessions } = held.reply;
  if (sessions.state !== "ok") {
    const words = sessions.state === "measuring" ? MEASURING : NOT_AVAILABLE;
    return { words, rows: [], other: null, top: [] };
  }
  const measured = sessions.list
    .filter(({ state }) => state === "ok")
    .toSorted(
      (one, other) =>
        (other.cpuPercent ?? 0) - (one.cpuPercent ?? 0) ||
        (other.memoryBytes ?? 0) - (one.memoryBytes ?? 0),
    );
  const unmeasured = sessions.list.filter(({ state }) => state !== "ok");
  const rows = [...measured, ...unmeasured].map(useRow);
  return {
    words: null,
    rows,
    other: sessions.other ? { label: OTHER, ...used(sessions.other) } : null,
    top: rows.slice(0, Math.min(2, measured.length)),
  };
}

function cpuMeter({ state, percent }: MachineReply["cpu"]): Meter {
  if (state !== "ok" || percent === undefined) return withoutFigures(state);
  const whole = percentText(percent);
  return {
    state: "ok",
    words: null,
    figure: whole,
    percent: whole,
    share: share(percent, 100),
  };
}

function memoryMeter({
  state,
  usedBytes,
  totalBytes,
}: MachineReply["memory"]): Meter {
  if (state !== "ok" || usedBytes === undefined || !totalBytes)
    return withoutFigures(state);
  const usedGib = (usedBytes / GIB).toFixed(1);
  return {
    state: "ok",
    words: null,
    figure: unbroken(`${usedGib} of ${gibCount(totalBytes)} GiB`),
    percent: percentText((usedBytes / totalBytes) * 100),
    share: share(usedBytes, totalBytes),
  };
}

/* A whole number of GiB stands without a decimal. */
function gibCount(bytes: number): string {
  return (bytes / GIB).toFixed(1).replace(/\.0$/, "");
}

function plot({
  name,
  meter,
  whyNone,
  fact,
  scale,
  graph,
}: {
  name: string;
  meter: Meter | undefined;
  whyNone: string | null;
  fact: string | null;
  scale: Plot["scale"];
  graph: Graph | null;
}): Plot {
  if (!meter && whyNone) {
    // Without its stop, which every spoken part gets where it is drawn.
    const spoken = `${name}: ${whyNone.replace(/\.$/, "")}`;
    return { fact, now: null, scale, graph, words: whyNone, spoken };
  }
  const drawn = graph?.kind === "drawn" ? graph : null;
  const words = drawn ? null : (meter?.words ?? MEASURING);
  const now = meter?.percent ?? null;
  let spoken = `${name} ${meter?.words ?? MEASURING}`;
  if (now !== null) {
    spoken = `${name} ${fact ? fact + ", " : ""}${now} now`;
    if (drawn) spoken += `, highest ${drawn.highest}`;
  }
  return { fact, now, scale, graph, words, spoken };
}

/* A meter that is not told, or whose state this page does not know. */
function withoutFigures(state: MeterState): Meter {
  const isMeasuring = state === "measuring";
  return {
    state: isMeasuring ? "measuring" : "not_available",
    words: isMeasuring ? MEASURING : NOT_AVAILABLE,
    figure: null,
    percent: null,
    share: null,
  };
}

/* The time axis ends at the newest point: the times are the server's, which the device's clock need
   not agree with. */
function graph(
  state: MeterState,
  values: { at: string; value: number }[],
  top: number | undefined,
  text: (value: number) => string,
  width: number,
  height: number,
): Graph {
  const measuring: Graph = { kind: "measuring", words: MEASURING };
  if (state !== "ok" || !top) return measuring;
  const timed = values.flatMap(({ at, value }) => {
    const time = instant(at);
    return time === null ? [] : [{ time, value }];
  });
  const newest = timed.at(-1)?.time ?? 0;
  const runs: (typeof timed)[] = [];
  let before = -Infinity;
  for (const point of timed) {
    if (newest - point.time > AXIS_MS) continue;
    if (point.time - before > HOLE_MS) runs.push([]);
    runs.at(-1)?.push(point);
    before = point.time;
  }
  const drawn = runs.filter((run) => run.length > 1);
  if (drawn.length === 0) return measuring;
  const segments = drawn.map((run) =>
    run.map(({ time, value }) => ({
      x: width - ((newest - time) / AXIS_MS) * width,
      y: height - share(value, top) * height,
    })),
  );
  const highest = Math.max(...drawn.flat().map(({ value }) => value));
  return { kind: "drawn", segments, highest: text(highest) };
}

function useRow(session: MachineSession): UseRow {
  const { sessionId, state } = session;
  if (state === "ok")
    return { sessionId, state: "ok", words: null, ...used(session) };
  const isMeasuring = state === "measuring";
  return {
    sessionId,
    state: isMeasuring ? "measuring" : "cannot_be_read",
    words: isMeasuring ? MEASURING : CANNOT_BE_READ,
    figure: null,
    cpu: null,
    memory: null,
    cpuShare: null,
  };
}

function used(resources: UsedResources): Used {
  const { cpuPercent, memoryBytes } = resources;
  return {
    figure: figure(resources, "full"),
    cpu: cpuPercent === undefined ? null : percentText(cpuPercent),
    memory: memoryBytes === undefined ? null : size(memoryBytes),
    cpuShare: cpuPercent === undefined ? null : share(cpuPercent, 100),
  };
}

function figure(
  { cpuPercent, memoryBytes }: UsedResources,
  form: FigureForm,
): string | null {
  if (cpuPercent === undefined) return null;
  const cpu = percentText(cpuPercent);
  if (form === "short") return cpu;
  if (memoryBytes === undefined) return null;
  const both = unbroken(cpu + " · ") + size(memoryBytes);
  return form === "head" ? unbroken("CPU ") + both : both;
}

function size(bytes: number): string {
  return unbroken(
    bytes >= 0.1 * GIB
      ? (bytes / GIB).toFixed(1) + " GiB"
      : Math.round(bytes / MIB) + " MiB",
  );
}

function percentText(percent: number): string {
  return Math.round(percent) + "%";
}

function share(value: number, top: number): number {
  return Math.min(1, Math.max(0, value / top));
}
