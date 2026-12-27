/* Seeded random sequences around the page's terminal size rule for one or two pages, and what the
   model of a session is built from. terminal-size-session.ts runs them. */

import type { Size } from "../../src/rules/terminal-size.ts";

export const SIZES: readonly Size[] = [
  { cols: 80, rows: 24 },
  { cols: 100, rows: 30 },
  { cols: 120, rows: 40 },
];
export const NAMES = ["A", "B"];

export type Random = (below: number) => number;

export function random(seed: number): Random {
  let state = seed >>> 0;
  return (below) => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return (((t ^ (t >>> 14)) >>> 0) % below) >>> 0;
  };
}

export function label(size: Size | null): string {
  return size ? `${size.cols}x${size.rows}` : "-";
}

export function sameSize(a: Size | null, b: Size | null): boolean {
  return !!a && !!b && a.cols === b.cols && a.rows === b.rows;
}

/* Time that passes only when it is told to. */
export class Clock {
  now = 0;
  private nextId = 0;
  private readonly timers = new Map<number, { at: number; callback: () => void }>();

  readonly setTimeout = (callback: () => void, ms: number): number => {
    this.nextId += 1;
    this.timers.set(this.nextId, { at: this.now + ms, callback });
    return this.nextId;
  };

  readonly clearTimeout = (id: unknown): void => {
    this.timers.delete(id as number);
  };

  get waiting(): boolean {
    return this.timers.size > 0;
  }

  get next(): number {
    let at = Infinity;
    for (const timer of this.timers.values()) at = Math.min(at, timer.at);
    return at;
  }

  advance(ms: number): void {
    const end = this.now + ms;
    for (;;) {
      let due: [number, { at: number; callback: () => void }] | null = null;
      for (const entry of this.timers) {
        if (entry[1].at <= end && (!due || entry[1].at < due[1].at)) due = entry;
      }
      if (!due) break;
      this.timers.delete(due[0]);
      this.now = due[1].at;
      due[1].callback();
    }
    this.now = end;
  }
}

/* Removes steps for as long as `keeps` holds for what is left. */
export function shorten<Step>(steps: Step[], keeps: (steps: Step[]) => boolean): Step[] {
  let kept = steps;
  for (let chunk = Math.ceil(kept.length / 2); chunk >= 1; ) {
    let removed = false;
    for (let at = 0; at < kept.length; ) {
      const rest = kept.slice(0, at).concat(kept.slice(at + chunk));
      if (keeps(rest)) {
        kept = rest;
        removed = true;
      } else at += chunk;
    }
    if (!removed || chunk > 1) chunk = Math.floor(chunk / 2);
  }
  return kept;
}

export type PagesSetup = {
  name: string;
  pages: number;
  /* Before one page is used after the other, everything in flight is delivered. */
  turns?: boolean;
  blur?: boolean;
  typing?: boolean;
  /* A request replaces every one the server has not read yet. */
  coalesce?: boolean;
};

const FEATURES: readonly Omit<PagesSetup, "pages">[] = [
  { name: "fit and release only" },
  { name: "focus changes", blur: true },
  { name: "focus and typed input", blur: true, typing: true },
  { name: "focus, input, unread request replaced", blur: true, typing: true, coalesce: true },
];

function family(prefix: string, extra: { pages: number; turns?: boolean }) {
  return FEATURES.map((features, i): [string, PagesSetup] => [
    `${prefix}${i + 1}`,
    { ...features, ...extra },
  ]);
}

export const PAGES_SETUPS: ReadonlyMap<string, PagesSetup> = new Map([
  ...family("two", { pages: 2 }),
  ...family("one", { pages: 1 }),
  ...family("turns", { pages: 2, turns: true }),
]);

type PagesStep =
  | { do: "room"; page: number; size: number }
  | { do: "used"; page: number; input: boolean }
  | { do: "focus"; page: number; on: boolean }
  | { do: "wait"; ms: number }
  | { do: "up"; page: number }
  | { do: "down"; page: number };

export type PagesScript = {
  seed: number;
  size: number;
  rooms: number[];
  steps: PagesStep[];
};

/* The steps depend on the seed and the setup alone, so two rules can be compared on the same user
   and the same network. */
export function pagesScript(seed: number, setup: PagesSetup): PagesScript {
  const rand = random(seed);
  const size = rand(3);
  const rooms = [rand(3), rand(3)].slice(0, setup.pages);
  const steps: PagesStep[] = [];
  const length = 3 + rand(60);
  while (steps.length < length) {
    const page = rand(setup.pages);
    const what = rand(100);
    const room = rand(3);
    const flag = rand(2) === 1;
    const ms = [50, 260, 260, 320, 1100][rand(5)];
    if (what < 22) steps.push({ do: "room", page, size: room });
    else if (what < 32) steps.push({ do: "used", page, input: !!setup.typing && flag });
    else if (what < 36 && setup.blur) steps.push({ do: "focus", page, on: flag });
    else if (what < 52) steps.push({ do: "wait", ms });
    else if (what < 76) steps.push({ do: "up", page });
    else steps.push({ do: "down", page });
  }
  return { seed, size, rooms, steps };
}
