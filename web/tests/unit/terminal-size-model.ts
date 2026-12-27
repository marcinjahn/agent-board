/* Seeded random sequences around the page's terminal size rule: one or two pages, a socket each,
   and the owner of the session's size. The server answers at once here and there is nothing but
   pages; terminal-size-session.ts has the rest. */

import type {
  Follower,
  FollowerOptions,
  FollowerPage,
  Size,
} from "../../src/rules/terminal-size.ts";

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

export type FollowerRule = new (page: FollowerPage, options: FollowerOptions) => Follower;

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

type Upward = { type: "fit"; size: Size } | { type: "release" } | { type: "input" };
type Downward = { type: "size"; size: Size } | { type: "responder"; is: boolean };
type ModelPage = {
  index: number;
  room: Size;
  terminal: Size;
  up: Upward[];
  down: Downward[];
  follower: Follower;
};

export type PagesFailure =
  | "endless"
  | "request never answered"
  | "responder at the wrong size, a size still under way"
  | "responder at the wrong size";

class PagesWorld {
  private readonly clock = new Clock();
  private readonly pages: ModelPage[];
  private readonly turns: Random;
  private size: Size;
  private owner: number | null = null;
  private actor: number | null = null;
  private readonly setup: PagesSetup;
  private readonly script: PagesScript;
  private readonly log?: string[];

  constructor(Rule: FollowerRule, setup: PagesSetup, script: PagesScript, log?: string[]) {
    this.setup = setup;
    this.script = script;
    this.log = log;
    this.size = SIZES[script.size];
    this.turns = random(script.seed ^ 0x5f5f5f);
    this.pages = script.rooms.map((room, index) => this.page(Rule, index, SIZES[room]));
    for (const { follower } of this.pages) {
      follower.connected();
      follower.resetApplied();
      follower.responderApplied(false);
      follower.visible(true);
      follower.focused(true);
    }
  }

  run(): PagesFailure | null {
    for (const step of this.script.steps) this.step(step);
    this.log?.push("-- no more user actions; the rest is delivered --");
    if (!this.drain(random(this.script.seed ^ 0x2a2a2a))) return "endless";
    const page = this.pages.find((one) => !one.follower.isSettled());
    if (!page) return null;
    const { asked, underWay, isResponder } = page.follower;
    this.log?.push(
      `UNSETTLED ${NAMES[page.index]}: responder ${isResponder}, terminal ${label(page.terminal)},` +
        ` room ${label(page.room)}, asked ${label(asked)}, under way ${label(underWay)},` +
        ` active ${page.follower.active()}`,
    );
    if (asked) return "request never answered";
    if (underWay) return "responder at the wrong size, a size still under way";
    return "responder at the wrong size";
  }

  private page(Rule: FollowerRule, index: number, room: Size): ModelPage {
    const page = { index, room, terminal: this.size, up: [], down: [] } as unknown as ModelPage;
    page.follower = new Rule(
      {
        measure: () => page.room,
        current: () => page.terminal,
        send: (frame) => {
          if (this.setup.coalesce) page.up = page.up.filter(({ type }) => type === "input");
          page.up.push(
            frame.type === "fit"
              ? { type: "fit", size: { cols: frame.cols, rows: frame.rows } }
              : { type: "release" },
          );
          const size = frame.type === "fit" ? ` ${label(frame)}` : "";
          this.log?.push(`    ${NAMES[index]} sends ${frame.type}${size}`);
          return true;
        },
      },
      {
        visible: false,
        focused: false,
        setTimeout: this.clock.setTimeout,
        clearTimeout: this.clock.clearTimeout,
      },
    );
    return page;
  }

  private step(step: PagesStep): void {
    if (step.do === "wait") {
      this.log?.push(`wait ${step.ms} ms`);
      this.clock.advance(step.ms);
      return;
    }
    const page = this.pages[step.page];
    if (step.do === "up") return this.up(page);
    if (step.do === "down") return this.down(page);
    if (this.setup.turns && this.actor !== null && this.actor !== step.page) {
      this.log?.push("  (everything in flight is delivered before the other page is used)");
      this.drain(this.turns);
    }
    this.actor = step.page;
    const name = NAMES[step.page];
    if (step.do === "room") {
      page.room = SIZES[step.size];
      this.log?.push(`${name}: room becomes ${label(page.room)}`);
      page.follower.roomChanged();
    } else if (step.do === "focus") {
      this.log?.push(`${name}: window ${step.on ? "gets" : "loses"} the focus`);
      page.follower.focused(step.on);
    } else {
      this.log?.push(
        `${name}: ${step.input ? "key typed" : "tap or click"} (room ${label(page.room)})`,
      );
      page.follower.used();
      if (step.input) page.up.push({ type: "input" });
    }
  }

  private up(page: ModelPage): void {
    const message = page.up.shift();
    if (!message) return;
    this.log?.push(
      `server gets ${NAMES[page.index]}'s ${message.type}` +
        `${message.type === "fit" ? ` ${label(message.size)}` : ""} (owner ` +
        `${this.owner === null ? "none" : NAMES[this.owner]}, size ${label(this.size)})`,
    );
    if (message.type === "release") {
      if (this.owner !== page.index) return;
      this.owner = null;
      page.down.push({ type: "responder", is: false });
      return;
    }
    if (this.owner !== page.index) {
      if (this.owner !== null) this.pages[this.owner].down.push({ type: "responder", is: false });
      page.down.push({ type: "responder", is: true });
      this.owner = page.index;
    }
    if (message.type === "fit" && !sameSize(message.size, this.size)) {
      this.size = message.size;
      for (const other of this.pages) other.down.push({ type: "size", size: message.size });
    }
  }

  private down(page: ModelPage): void {
    const message = page.down.shift();
    if (!message) return;
    if (message.type === "size") {
      this.log?.push(`${NAMES[page.index]} gets size ${label(message.size)}`);
      page.terminal = message.size;
      page.follower.sizeApplied();
    } else {
      this.log?.push(`${NAMES[page.index]} gets responder ${message.is}`);
      page.follower.responderApplied(message.is);
    }
  }

  private drain(rand: Random): boolean {
    for (let i = 0; i < 2000; i++) {
      const ready: (() => void)[] = [];
      for (const page of this.pages) {
        if (page.up.length) ready.push(() => this.up(page));
        if (page.down.length) ready.push(() => this.down(page));
      }
      if (ready.length) ready[rand(ready.length)]();
      else if (this.clock.waiting) {
        this.log?.push("  (wait)");
        this.clock.advance(1100);
      } else return true;
    }
    return false;
  }
}

/* What keeps a page from being settled once everything is delivered, or null. */
export function runPages(
  Rule: FollowerRule,
  setup: PagesSetup,
  script: PagesScript,
  log?: string[],
): PagesFailure | null {
  return new PagesWorld(Rule, setup, script, log).run();
}

/* The shortest list of steps found that fails as the seed does, as readable lines. */
export function explainPages(Rule: FollowerRule, key: string, seed: number): string {
  const setup = PAGES_SETUPS.get(key)!;
  const full = pagesScript(seed, setup);
  const failure = runPages(Rule, setup, full);
  const steps = failure
    ? shorten(full.steps, (rest) => runPages(Rule, setup, { ...full, steps: rest }) === failure)
    : full.steps;
  const log = [
    `${key} seed ${seed}: ${failure ?? "settles"}; size ${label(SIZES[full.size])}, rooms ` +
      full.rooms.map((room, i) => `${NAMES[i]} ${label(SIZES[room])}`).join(", "),
  ];
  runPages(Rule, setup, { ...full, steps }, log);
  return log.join("\n");
}
