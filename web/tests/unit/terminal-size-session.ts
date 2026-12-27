/* A whole session around the page's terminal size rule: the session host with its rule for the
   owner of the size, desktop viewers, one relay of the board server per page connection, and what
   goes wrong between them. Every message waits at every hop until a step moves it. */

import type { Size } from "../../src/rules/terminal-size.ts";
import {
  Clock,
  label,
  NAMES,
  type PagesScript,
  type PagesSetup,
  random,
  type Random,
  sameSize,
  shorten,
  SIZES,
} from "./terminal-size-model.ts";

const GONE_OWNER_WAIT_MS = 5000;
const PAGE_SILENCE_MS = 6000;
const FINISH_LIMIT_MS = 60_000;
const STALL_LIMIT_MS = 10_000;
const LOOK_AGAIN_MS = 1000;
const RECONNECT_MS = 1000;
const MOVES_LIMIT = 5000;

export type Want = "take" | "keep" | "release";

export type PageMessage =
  | { type: "fit"; size: Size }
  | { type: "release" }
  | { type: "input" }
  | { type: "want"; want: Want; seq: number; size: Size };

/* Who owns the size, as told to one page: that page, another one, or no page at all. */
export type FactOwner = "you" | "page" | "none";

export type Fact = {
  type: "fact";
  generation: number;
  owner: FactOwner;
  size: Size;
  /* The latest request of the page that is dealt with, and so is every earlier one. */
  answered: number;
  /* Whether what it asked for is so. */
  applied: boolean;
  /* Whether the outcome was not known yet when it was answered: it may still have its way. */
  late: boolean;
};

export type PageFrame =
  | { type: "reset" }
  | { type: "size"; size: Size }
  | { type: "snapshot" }
  | { type: "responder"; is: boolean }
  | Fact;

export type HostRequest =
  | { type: "open" }
  | { type: "join" }
  | { type: "take"; size: Size }
  | { type: "release" }
  | { type: "input" }
  | { type: "confirm" }
  | { type: "viewerSize"; size: Size }
  | { type: "close" };

type HostFrame =
  /* `confirms` is whether the board server can tell from it that ConfirmHandled is answered. */
  | { type: "info"; confirms: boolean }
  | { type: "resync" }
  | { type: "size"; size: Size }
  | { type: "snapshot" }
  | { type: "responder"; is: boolean }
  | { type: "handled" }
  | { type: "closed" }
  | { type: "lost" };

export type PagePort = {
  measure(): Size;
  current(): Size;
  send(message: PageMessage): void;
  setTimeout(callback: () => void, ms: number): number;
  clearTimeout(id: unknown): void;
};

/* What decides in the page. */
export type PageRule = {
  connected(): void;
  disconnected(): void;
  received(frame: PageFrame): void;
  visible(is: boolean): void;
  focused(is: boolean): void;
  used(): void;
  roomChanged(): void;
  isSettled(): boolean;
  active(): boolean;
  /* The owner as far as the page knows; a page that only knows about itself says so. */
  owner(): FactOwner | "not you";
};

/* What decides in the relay of one page connection. */
export type RelayRule = {
  /* Returns false for a message it leaves to be passed on unchanged. */
  asked(message: PageMessage): boolean;
  /* What the session host sent, after it was queued for the page. */
  received(frame: HostFrame): void;
  /* The connection to the session host is replaced. */
  left(): void;
  /* The page went; the connection may stay for a while. */
  pageGone(): void;
  closed(): void;
};

export type RelayPort = {
  /* Queued for the session host behind everything the page sent before. */
  request(request: HostRequest): void;
  /* Takes back every request that was not written yet. */
  withdraw(): void;
  show(fact: Fact): void;
  setTimeout(callback: () => void, ms: number): number;
  clearTimeout(id: unknown): void;
};

export type Rules = {
  page(port: PagePort): PageRule;
  /* A page that was loaded before the server was updated. */
  oldPage(port: PagePort): PageRule;
  /* Called when the server starts; gives the rule of each relay. */
  server(): (port: RelayPort) => RelayRule;
};

export type SessionSetup = {
  name: string;
  pages: number;
  start: "desktop" | "nobody";
  desktops?: boolean;
  /* The session host's queue overflows: the screen is sent again. */
  resend?: boolean;
  /* The page's queue overflows: the relay leaves its connection and joins on a new one. */
  rejoin?: boolean;
  /* The page's connection breaks, seen by the server at once or only by its silence. */
  drop?: boolean;
  /* The session host reads nothing for a while. */
  stall?: boolean;
  /* The connection to the session host is lost. */
  lose?: boolean;
  /* The board server starts again. */
  restart?: boolean;
  /* The session host does not say that it answers ConfirmHandled: it does, or it does not. */
  unsaid?: "confirms" | "mute";
  /* The second page is an old one; what it shows and knows is not judged. */
  oldPage?: boolean;
  /* Nobody but the page ever wants the size, so nothing it asks for may be refused. */
  alone?: boolean;
};

const FAULTS = { resend: true, rejoin: true, drop: true, stall: true, lose: true, restart: true };

export const SESSION_SETUPS: ReadonlyMap<string, SessionSetup> = new Map<string, SessionSetup>([
  ["page", { name: "one page, desktop terminals", pages: 1, start: "desktop", desktops: true }],
  ["pages", { name: "two pages, desktop terminals", pages: 2, start: "desktop", desktops: true }],
  ["shell", { name: "two pages, nobody owns the size at first", pages: 2, start: "nobody" }],
  ["resend", { name: "one page, screen sent again", pages: 1, start: "desktop", resend: true }],
  [
    "alone",
    {
      name: "one page and nobody else, connections replaced",
      pages: 1,
      start: "nobody",
      resend: true,
      rejoin: true,
      lose: true,
      alone: true,
    },
  ],
  ["rejoin", { name: "two pages, page falls behind", pages: 2, start: "desktop", rejoin: true }],
  [
    "return",
    { name: "two pages, page comes back", pages: 2, start: "desktop", drop: true, stall: true },
  ],
  [
    "lost",
    { name: "two pages, session host lost", pages: 2, start: "desktop", lose: true, stall: true },
  ],
  ["restart", { name: "two pages, server restarts", pages: 2, start: "desktop", restart: true }],
  [
    "allshell",
    { name: "everything, nobody at first", pages: 2, start: "nobody", desktops: true, ...FAULTS },
  ],
  ["all", { name: "everything", pages: 2, start: "desktop", desktops: true, ...FAULTS }],
  [
    "mute",
    {
      name: "everything, host confirms nothing",
      pages: 2,
      start: "desktop",
      desktops: true,
      ...FAULTS,
      unsaid: "mute",
    },
  ],
  [
    "unsaid",
    {
      name: "everything, host confirms but does not say so",
      pages: 2,
      start: "desktop",
      desktops: true,
      ...FAULTS,
      unsaid: "confirms",
    },
  ],
  [
    "oldpage",
    {
      name: "everything, beside an old page",
      pages: 2,
      start: "desktop",
      desktops: true,
      ...FAULTS,
      oldPage: true,
    },
  ],
]);

export type Hop = "up" | "write" | "host" | "relay" | "down";
type Fault = "resend" | "rejoin" | "drop" | "stall" | "lose" | "restart";

export type SessionStep =
  | { do: "room"; page: number; size: number }
  | { do: "used"; page: number; input: boolean }
  | { do: "focus"; page: number; on: boolean }
  | { do: "visible"; page: number; on: boolean }
  | { do: "wait"; ms: number }
  /* Moves `count` messages, each picked at random among all that can move. */
  | { do: "deliver"; count: number; pick: number }
  /* Moves the first message of one hop. */
  | { do: "move"; hop: Hop; page: number }
  /* Moves one message at every hop of the way up to the session host, or down from it. */
  | { do: "pass"; page: number; way: "up" | "down" }
  /* Moves everything, with the time that takes if `timePasses`. */
  | { do: "settle"; timePasses?: boolean }
  | { do: "desktop"; act: "join" | "leave" | "type"; desktop: number }
  | { do: "desktop"; act: "resize"; desktop: number; size: number }
  | { do: "resend" | "rejoin"; page: number }
  | { do: "drop"; page: number; noticed: boolean; back: boolean }
  | { do: "stall"; on: boolean }
  | { do: "lose"; page: number }
  | { do: "restart" };

export type SessionScript = {
  seed: number;
  size: number;
  rooms: number[];
  /* The launching terminal and one that may attach. */
  desktops: number[];
  steps: SessionStep[];
};

export function sessionScript(seed: number, setup: SessionSetup): SessionScript {
  const rand = random(seed);
  const script: SessionScript = {
    seed,
    size: rand(3),
    rooms: [rand(3), rand(3)].slice(0, setup.pages),
    desktops: [rand(3), rand(3)],
    steps: [],
  };
  const faults = (Object.keys(FAULTS) as Fault[]).filter((fault) => setup[fault]);
  const length = 3 + rand(40);
  while (script.steps.length < length) {
    const step = sessionStep(rand, setup, faults);
    if (step) script.steps.push(step);
  }
  return script;
}

function sessionStep(rand: Random, setup: SessionSetup, faults: Fault[]): SessionStep | null {
  const page = rand(setup.pages);
  const what = rand(100);
  const size = rand(3);
  const flag = rand(2) === 1;
  if (what < 16) return { do: "room", page, size };
  if (what < 28) return { do: "used", page, input: flag };
  if (what < 33) return { do: "focus", page, on: flag };
  if (what < 37) return { do: "visible", page, on: flag };
  if (what < 50) return { do: "wait", ms: [50, 260, 260, 320, 1100, 3100, 5200][rand(7)] };
  if (what < 58) {
    if (!setup.desktops) return null;
    const desktop = rand(2);
    const act = (["join", "leave", "type", "resize"] as const)[rand(4)];
    return act === "resize"
      ? { do: "desktop", act, desktop, size }
      : { do: "desktop", act, desktop };
  }
  if (what < 65) {
    if (!faults.length) return null;
    const fault = faults[rand(faults.length)];
    if (fault === "restart") return { do: "restart" };
    if (fault === "stall") return { do: "stall", on: flag };
    if (fault === "drop") return { do: "drop", page, noticed: flag, back: rand(5) > 0 };
    return { do: fault, page };
  }
  return { do: "deliver", count: 1 + rand(12), pick: rand(1 << 30) };
}

type Viewer = {
  id: number;
  kind: "browser" | "desktop";
  joined: boolean;
  closed: boolean;
  size: Size | null;
  up: HostRequest[];
  down: HostFrame[];
};

/* The session host: one event loop, so what it handles has one order. */
class Host {
  size: Size;
  owner: Viewer | null = null;
  stalled = false;
  readonly viewers: Viewer[] = [];
  private nextId = 0;
  private lastDesktop: Viewer | null = null;
  private launching: Viewer | null = null;
  private gone: unknown = null;
  private readonly clock: Clock;
  private readonly unsaid: SessionSetup["unsaid"];

  constructor(size: Size, clock: Clock, unsaid: SessionSetup["unsaid"]) {
    this.size = size;
    this.clock = clock;
    this.unsaid = unsaid;
  }

  connect(kind: Viewer["kind"]): Viewer {
    this.nextId += 1;
    const viewer: Viewer = {
      id: this.nextId,
      kind,
      joined: false,
      closed: false,
      size: null,
      up: [{ type: "open" }],
      down: [],
    };
    this.viewers.push(viewer);
    return viewer;
  }

  launch(size: Size): Viewer {
    const viewer = this.connect("desktop");
    viewer.up = [];
    viewer.joined = true;
    viewer.size = size;
    this.size = size;
    this.launching = viewer;
    this.lastDesktop = viewer;
    this.owner = viewer;
    return viewer;
  }

  handle(viewer: Viewer): void {
    const request = viewer.up.shift()!;
    switch (request.type) {
      case "open":
        if (viewer.kind === "browser") {
          viewer.down.push({ type: "info", confirms: !this.unsaid });
        } else this.join(viewer);
        return;
      case "join":
        return this.join(viewer);
      case "take":
        return this.take(viewer, request.size);
      case "release":
        if (this.owner !== viewer) return;
        this.handOver(null);
        return this.handToDesktop();
      case "input":
        if (viewer.kind === "desktop") return this.take(viewer, viewer.size);
        if (!this.desktops().length) this.take(viewer, null);
        return;
      case "confirm":
        if (this.unsaid !== "mute") viewer.down.push({ type: "handled" });
        return;
      case "viewerSize":
        viewer.size = request.size;
        if (this.owner === viewer) this.resize(request.size);
        return;
      case "close":
        this.leave(viewer);
        viewer.down.push({ type: "closed" });
    }
  }

  /* The queue of `viewer` overflowed: only the confirmations stay in it. */
  resend(viewer: Viewer): void {
    if (!viewer.joined) return;
    viewer.down = viewer.down.filter(({ type }) => type === "handled");
    viewer.down.push({ type: "resync" });
    this.catchUp(viewer);
  }

  leave(viewer: Viewer): void {
    viewer.closed = true;
    viewer.joined = false;
    viewer.up = [];
    this.viewers.splice(this.viewers.indexOf(viewer), 1);
    if (this.owner !== viewer) return;
    this.owner = null;
    if (viewer.kind === "browser") {
      this.gone = this.clock.setTimeout(() => this.handToDesktop(), GONE_OWNER_WAIT_MS);
    }
  }

  private desktops(): Viewer[] {
    return this.viewers.filter(({ kind, joined }) => kind === "desktop" && joined);
  }

  private join(viewer: Viewer): void {
    viewer.joined = true;
    if (viewer.kind === "desktop" && !this.owner) this.handOver(viewer);
    this.catchUp(viewer);
  }

  private catchUp(viewer: Viewer): void {
    viewer.down.push(
      { type: "size", size: this.size },
      { type: "snapshot" },
      { type: "responder", is: this.owner === viewer },
    );
  }

  private take(viewer: Viewer, size: Size | null): void {
    this.handOver(viewer);
    if (size) this.resize(size);
  }

  private handOver(to: Viewer | null): void {
    if (this.gone !== null) this.clock.clearTimeout(this.gone);
    this.gone = null;
    if (to?.kind === "desktop") this.lastDesktop = to;
    const from = this.owner;
    this.owner = to;
    if (from === to) return;
    from?.down.push({ type: "responder", is: false });
    to?.down.push({ type: "responder", is: true });
  }

  private handToDesktop(): void {
    this.gone = null;
    const attached = this.desktops();
    const to =
      [this.lastDesktop, this.launching].find((viewer) => viewer && attached.includes(viewer)) ??
      attached[0];
    if (to) this.take(to, to.size);
  }

  private resize(size: Size): void {
    if (sameSize(size, this.size)) return;
    this.size = size;
    for (const viewer of this.viewers) {
      if (viewer.joined) viewer.down.push({ type: "size", size });
    }
  }
}

type Socket = { up: (PageMessage | { type: "end" })[]; down: PageFrame[] };

/* The board server's side of one page connection. */
class Relay {
  readonly number: number;
  readonly page: number;
  readonly socket: Socket;
  viewer: Viewer;
  state: "joining" | "joined" | "leaving" | "ended" = "joining";
  pageGone = false;
  outbox: HostRequest[] = [];
  private carriesTyped = false;
  private limit: unknown = null;
  private began = 0;
  private progressed = 0;
  private readonly world: SessionWorld;
  private readonly rule: RelayRule;

  constructor(world: SessionWorld, number: number, page: number, socket: Socket) {
    this.world = world;
    this.number = number;
    this.page = page;
    this.socket = socket;
    this.viewer = world.host.connect("browser");
    this.rule = world.relayRule({
      request: (request) => this.queue(request),
      withdraw: () => {
        this.outbox = this.outbox.filter(({ type }) => type === "input");
      },
      show: (fact) => {
        if (!this.pageGone) socket.down.push(fact);
      },
      setTimeout: world.clock.setTimeout,
      clearTimeout: world.clock.clearTimeout,
    });
  }

  fromPage(): void {
    const message = this.socket.up.shift()!;
    if (message.type === "end") return this.pageEnded();
    if (this.state === "ended" || this.rule.asked(message)) return;
    if (message.type === "input") {
      if (this.state === "joined" || this.carriesTyped) this.outbox.push(message);
    } else if (message.type === "fit") this.queue({ type: "take", size: message.size });
    else if (message.type === "release") this.queue({ type: "release" });
  }

  canWrite(): boolean {
    return this.state === "joined" && this.outbox.length > 0 && !this.world.olderFinishing(this);
  }

  write(): void {
    this.viewer.up.push(this.outbox.shift()!);
    this.progressed = this.world.clock.now;
    this.endWriting();
  }

  fromHost(): void {
    const frame = this.viewer.down.shift()!;
    if (frame.type === "info") {
      if (this.pageGone && !this.carriesTyped) return this.close();
      this.state = "joined";
      this.carriesTyped = false;
      this.show({ type: "reset" });
      this.viewer.up.push({ type: "join" });
      this.endWriting();
    } else if (frame.type === "resync") this.show({ type: "reset" });
    else if (frame.type === "size" || frame.type === "snapshot" || frame.type === "responder") {
      this.show(frame);
    } else if (frame.type === "closed" || frame.type === "lost") {
      return this.connectionEnded(frame.type === "closed");
    }
    this.rule.received(frame);
  }

  /* The page read too slowly: what waited for it is gone, and it is shown nothing until the
     session is joined again. */
  rejoin(): void {
    if (this.state !== "joined" || this.pageGone) return;
    this.socket.down.length = 0;
    this.state = "leaving";
    this.carriesTyped = true;
    this.viewer.up.push({ type: "close" });
    this.startLimit();
  }

  pageEnded(): void {
    if (this.pageGone) return;
    this.pageGone = true;
    this.socket.up.length = 0;
    this.socket.down.length = 0;
    this.outbox = this.outbox.filter(({ type }) => type !== "take");
    this.rule.pageGone();
    if (this.state === "joined") {
      this.startLimit();
      this.endWriting();
    } else if (this.state === "joining" && !(this.carriesTyped && this.outbox.length)) {
      this.giveUp();
    }
  }

  /* The server stops: the session host still reads what was written. */
  giveUp(): void {
    if (!this.viewer.closed && !this.viewer.up.some(({ type }) => type === "close")) {
      this.viewer.up.push({ type: "close" });
    }
    this.close();
  }

  private queue(request: HostRequest): void {
    if (request.type === "take" || request.type === "release") {
      this.outbox = this.outbox.filter(({ type }) => type !== "take" && type !== "release");
    }
    this.outbox.push(request);
  }

  private show(frame: PageFrame): void {
    if (!this.pageGone && this.state !== "leaving") this.socket.down.push(frame);
  }

  private endWriting(): void {
    if (this.pageGone && this.state === "joined" && !this.outbox.length) {
      this.viewer.up.push({ type: "close" });
    }
  }

  private connectionEnded(handled: boolean): void {
    this.clearLimit();
    if (this.state === "joined" && this.pageGone) return this.close();
    if (this.state === "leaving" && handled) return this.joinAgain();
    this.dropTyped();
    if (this.pageGone) return this.close();
    this.state = "joining";
    this.rule.left();
    this.world.clock.setTimeout(() => {
      if (this.state === "joining") this.viewer = this.world.host.connect("browser");
    }, LOOK_AGAIN_MS);
  }

  private joinAgain(): void {
    this.rule.left();
    if (this.pageGone && !this.outbox.length) return this.close();
    this.state = "joining";
    this.viewer = this.world.host.connect("browser");
  }

  private dropTyped(): void {
    this.carriesTyped = false;
    this.outbox = this.outbox.filter(({ type }) => type === "take" || type === "release");
  }

  private startLimit(): void {
    this.began = this.world.clock.now;
    this.progressed = this.began;
    this.watchLimit();
  }

  private watchLimit(): void {
    this.clearLimit();
    const { clock } = this.world;
    const due = Math.min(this.progressed + STALL_LIMIT_MS, this.began + FINISH_LIMIT_MS);
    this.limit = clock.setTimeout(() => {
      if (this.world.olderFinishing(this)) this.progressed = clock.now;
      if (clock.now < Math.min(this.progressed + STALL_LIMIT_MS, this.began + FINISH_LIMIT_MS)) {
        return this.watchLimit();
      }
      if (this.state !== "leaving") return this.giveUp();
      this.dropTyped();
      this.joinAgain();
    }, due - clock.now);
  }

  private clearLimit(): void {
    if (this.limit !== null) this.world.clock.clearTimeout(this.limit);
    this.limit = null;
  }

  private close(): void {
    this.clearLimit();
    this.state = "ended";
    this.pageGone = true;
    this.rule.closed();
    this.world.relayClosed(this);
  }
}

type Page = {
  index: number;
  room: Size;
  terminal: Size;
  visible: boolean;
  gone: boolean;
  socket: Socket | null;
  relay: Relay | null;
  rule: PageRule;
  asked: { want: Want; seq: number } | null;
};

/* What is wrong once nothing moves any more. `settled` is what the page itself reports; `whole` is
   the property: every viewer knows the owner and shows the terminal's size, and the owner's size
   is its room's. */
export type SessionResult = { settled: string | null; whole: string | null };

class SessionWorld {
  readonly clock = new Clock();
  readonly host: Host;
  relayRule: (port: RelayPort) => RelayRule;
  private readonly pages: Page[];
  private readonly judged: Page[];
  private readonly desktops: (Viewer | null)[] = [null, null];
  private readonly desktopSizes: Size[];
  private readonly relays: Relay[] = [];
  private relayNumber = 0;
  private wronglyRefused = false;
  private readonly alone: boolean;
  private readonly rules: Rules;
  private readonly script: SessionScript;
  private readonly log?: string[];

  constructor(rules: Rules, setup: SessionSetup, script: SessionScript, log?: string[]) {
    this.rules = rules;
    this.script = script;
    this.log = log;
    this.alone = !!setup.alone;
    this.relayRule = rules.server();
    this.host = new Host(SIZES[script.size], this.clock, setup.unsaid);
    this.desktopSizes = script.desktops.map((size) => SIZES[size]);
    if (setup.start === "desktop") this.desktops[0] = this.host.launch(this.desktopSizes[0]);
    this.pages = script.rooms.map((room, index) => this.page(index, SIZES[room], setup));
    this.judged = setup.oldPage ? this.pages.slice(0, 1) : this.pages;
    for (const page of this.pages) {
      this.connect(page);
      page.rule.visible(true);
      page.rule.focused(true);
    }
  }

  run(): SessionResult {
    for (const step of this.script.steps) {
      this.log?.push(describe(step));
      this.step(step);
    }
    this.log?.push("-- no more user actions; the rest is delivered --");
    const rand = random(this.script.seed ^ 0x2a2a2a);
    this.host.stalled = false;
    if (!this.drain(rand, true)) return { settled: "endless", whole: "endless" };
    const settled = this.unsettled();
    const whole = this.wrong();
    if (settled || whole) return { settled, whole: whole ?? settled };
    return { settled, whole: this.takes(rand) };
  }

  olderFinishing(relay: Relay): boolean {
    return this.relays.some(({ number, pageGone }) => pageGone && number < relay.number);
  }

  relayClosed(relay: Relay): void {
    const at = this.relays.indexOf(relay);
    if (at >= 0) this.relays.splice(at, 1);
  }

  private page(index: number, room: Size, setup: SessionSetup): Page {
    const page = {
      index,
      room,
      terminal: this.host.size,
      visible: true,
      gone: false,
      socket: null,
      relay: null,
      asked: null,
    } as unknown as Page;
    const port: PagePort = {
      measure: () => page.room,
      current: () => page.terminal,
      send: (message) => {
        this.log?.push(`    ${NAMES[index]} sends ${describeMessage(message)}`);
        page.socket?.up.push(message);
        if (message.type === "want") page.asked = message;
      },
      setTimeout: this.clock.setTimeout,
      clearTimeout: this.clock.clearTimeout,
    };
    const isOld = !!setup.oldPage && index > 0;
    page.rule = isOld ? this.rules.oldPage(port) : this.rules.page(port);
    return page;
  }

  private connect(page: Page): void {
    const socket: Socket = { up: [], down: [] };
    this.relayNumber += 1;
    page.socket = socket;
    page.relay = new Relay(this, this.relayNumber, page.index, socket);
    this.relays.push(page.relay);
    page.rule.connected();
  }

  private disconnect(page: Page, back: boolean): void {
    page.socket = null;
    page.relay = null;
    page.rule.disconnected();
    if (back) this.clock.setTimeout(() => this.connect(page), RECONNECT_MS);
    else page.gone = true;
  }

  private step(step: SessionStep): void {
    switch (step.do) {
      case "wait":
        return this.clock.advance(step.ms);
      case "deliver": {
        const rand = random(step.pick);
        for (let i = 0; i < step.count; i++) {
          const moves = this.moves();
          if (moves.length) this.move(moves[rand(moves.length)]);
        }
        return;
      }
      case "settle":
        this.drain(random(this.script.seed ^ 0x5f5f5f), !!step.timePasses);
        return;
      case "stall":
        this.host.stalled = step.on;
        return;
      case "restart":
        return this.restart();
      case "desktop":
        return this.desktop(step);
    }
    const page = this.pages[step.page];
    if (page.gone) return;
    switch (step.do) {
      case "room":
        page.room = SIZES[step.size];
        return page.rule.roomChanged();
      case "used":
        if (!page.visible) return;
        page.rule.used();
        if (step.input) page.socket?.up.push({ type: "input" });
        return;
      case "focus":
        return page.rule.focused(step.on);
      case "visible":
        page.visible = step.on;
        return page.rule.visible(step.on);
      case "move":
        return this.moveOne(page, step.hop);
      case "pass": {
        const hops: Hop[] = step.way === "up" ? ["up", "write", "host"] : ["relay", "down"];
        for (const hop of hops) this.tryMove(page, hop);
        return;
      }
    }
    const { relay, socket } = page;
    if (!relay || !socket) return;
    if (step.do === "resend") this.host.resend(relay.viewer);
    else if (step.do === "rejoin") relay.rejoin();
    else if (step.do === "drop") {
      this.disconnect(page, step.back);
      if (step.noticed) socket.up.push({ type: "end" });
      else {
        socket.up.length = 0;
        this.clock.setTimeout(() => relay.pageEnded(), PAGE_SILENCE_MS);
      }
    } else if (step.do === "lose" && !relay.viewer.closed) {
      this.host.leave(relay.viewer);
      relay.viewer.down = [{ type: "lost" }];
    }
  }

  private restart(): void {
    for (const relay of [...this.relays]) relay.giveUp();
    this.relayRule = this.rules.server();
    for (const page of this.pages) if (page.socket) this.disconnect(page, true);
  }

  private desktop(step: Extract<SessionStep, { do: "desktop" }>): void {
    const viewer = this.desktops[step.desktop];
    if (step.act === "join") {
      if (viewer) return;
      const joining = this.host.connect("desktop");
      joining.up.push({ type: "viewerSize", size: this.desktopSizes[step.desktop] });
      this.desktops[step.desktop] = joining;
      return;
    }
    if (step.act === "resize") this.desktopSizes[step.desktop] = SIZES[step.size];
    if (!viewer) return;
    if (step.act === "resize") viewer.up.push({ type: "viewerSize", size: SIZES[step.size] });
    else if (step.act === "type") viewer.up.push({ type: "input" });
    else {
      viewer.up.push({ type: "close" });
      this.desktops[step.desktop] = null;
    }
  }

  private moves(): [Hop, Relay | Viewer | Page][] {
    const moves: [Hop, Relay | Viewer | Page][] = [];
    for (const relay of this.relays) {
      if (relay.socket.up.length) moves.push(["up", relay]);
      if (relay.canWrite()) moves.push(["write", relay]);
      if (relay.viewer.down.length) moves.push(["relay", relay]);
    }
    if (!this.host.stalled) {
      for (const viewer of this.host.viewers) if (viewer.up.length) moves.push(["host", viewer]);
    }
    for (const page of this.pages) if (page.socket?.down.length) moves.push(["down", page]);
    return moves;
  }

  private moveOne(page: Page, hop: Hop): void {
    if (!this.tryMove(page, hop)) {
      throw new Error(`nothing to move for ${NAMES[page.index]} at ${hop}`);
    }
  }

  private tryMove(page: Page, hop: Hop): boolean {
    const { relay } = page;
    if (!relay) return false;
    const subject = hop === "host" ? relay.viewer : hop === "down" ? page : relay;
    const move = this.moves().find(([at, of]) => at === hop && of === subject);
    if (move) this.move(move);
    return !!move;
  }

  private move([hop, subject]: [Hop, Relay | Viewer | Page]): void {
    if (hop === "host") {
      const viewer = subject as Viewer;
      this.log?.push(`  host handles ${this.nameOf(viewer)}'s ${describeMessage(viewer.up[0])}`);
      const before = `${this.nameOf(this.host.owner)} ${label(this.host.size)}`;
      this.host.handle(viewer);
      const after = `${this.nameOf(this.host.owner)} ${label(this.host.size)}`;
      if (after !== before) this.log?.push(`    owner and size: ${before} -> ${after}`);
    } else if (hop === "down") {
      const page = subject as Page;
      const frame = page.socket!.down.shift()!;
      this.log?.push(`  ${NAMES[page.index]} gets ${describeMessage(frame)}`);
      if (frame.type === "size") page.terminal = frame.size;
      if (frame.type === "fact") this.checkAnswer(page, frame);
      page.rule.received(frame);
    } else {
      const relay = subject as Relay;
      if (this.log) {
        const queue =
          hop === "up" ? relay.socket.up : hop === "write" ? relay.outbox : relay.viewer.down;
        const verb = { up: "takes", write: "writes", relay: "reads" }[hop];
        const name = `${NAMES[relay.page]}#${relay.number}`;
        this.log.push(`  relay ${name} ${verb} ${describeMessage(queue[0])}`);
      }
      if (hop === "up") relay.fromPage();
      else if (hop === "write") relay.write();
      else relay.fromHost();
    }
  }

  private checkAnswer(page: Page, { answered, applied, late }: Fact): void {
    if (!page.asked || answered < page.asked.seq) return;
    if (this.alone && page.asked.want === "take" && !applied && !late) this.wronglyRefused = true;
    page.asked = null;
  }

  /* Moves everything there is, and lets time pass whenever nothing moves. */
  private drain(rand: Random, timePasses: boolean): boolean {
    for (let i = 0; i < MOVES_LIMIT; i++) {
      const moves = this.moves();
      if (moves.length) this.move(moves[rand(moves.length)]);
      else if (timePasses && this.clock.waiting) {
        const ms = this.clock.next - this.clock.now;
        this.log?.push(`  (${ms} ms pass)`);
        this.clock.advance(ms);
      } else return true;
    }
    return false;
  }

  private unsettled(): string | null {
    if (this.wronglyRefused) return "a request is refused though nobody else wants the size";
    const page = this.judged.find(({ gone, rule }) => !gone && !rule.isSettled());
    return page ? "a page does not settle" : null;
  }

  private wrong(): string | null {
    const { owner, size } = this.host;
    if (owner?.kind === "desktop" && owner.size && !sameSize(owner.size, size)) {
      return "a desktop terminal owns the size, which is not its own";
    }
    const owning = this.pages.find(({ relay }) => relay && relay.viewer === owner);
    if (owner?.kind === "browser" && !owning) return "a page that went owns the size";
    for (const page of this.judged) {
      if (page.gone) continue;
      if (!sameSize(page.terminal, size)) return "a page shows another size than the terminal's";
      const known = page.rule.owner();
      const told = page === owning ? "you" : owning ? "page" : "none";
      if (known !== told && !(known === "not you" && told !== "you")) {
        return "a page is wrong about the owner";
      }
    }
    if (!owning || !this.judged.includes(owning)) return null;
    if (!sameSize(owning.room, size)) return "the size is not that of its owner's room";
    return owning.rule.active() ? null : "a page nobody uses owns the size";
  }

  /* A rule that refused everything would settle too: each page is used once more. */
  private takes(rand: Random): string | null {
    for (const page of this.judged) {
      if (page.gone) continue;
      this.log?.push(`-- ${NAMES[page.index]} is shown and tapped --`);
      if (!page.visible) page.rule.visible(true);
      page.visible = true;
      page.rule.used();
      if (!this.drain(rand, true)) return "endless";
      const wrong = this.unsettled() ?? this.wrong();
      if (wrong) return `after a tap, ${wrong}`;
      if (page.relay?.viewer !== this.host.owner) return "a tap does not take the size";
    }
    return null;
  }

  private nameOf(viewer: Viewer | null): string {
    if (!viewer) return "nobody";
    const relay = this.relays.find((one) => one.viewer === viewer);
    if (relay) return `${NAMES[relay.page]}#${relay.number}`;
    return `${viewer.kind} ${viewer.id}`;
  }
}

function describeMessage(
  message: PageMessage | PageFrame | HostRequest | HostFrame | { type: "end" },
): string {
  if (message.type === "want") return `${message.want} ${label(message.size)} (${message.seq})`;
  if (message.type === "responder") return `responder ${message.is}`;
  if (message.type === "fact") {
    const { generation, owner, size, answered, applied, late } = message;
    const outcome = applied ? "applied" : late ? "not yet" : "refused";
    return `fact ${generation}: owner ${owner}, ${label(size)}, answered ${answered} ${outcome}`;
  }
  return "size" in message ? `${message.type} ${label(message.size)}` : message.type;
}

function describe(step: SessionStep): string {
  const { do: what, ...rest } = step;
  const parts = Object.entries(rest).map(([key, value]) => {
    if (key === "page") return NAMES[value as number];
    if (key === "size") return label(SIZES[value as number]);
    return `${key} ${value}`;
  });
  return [what, ...parts].join(" ");
}

/* The user's actions of a script for the pages alone, on a session that a desktop never joined. */
export function sessionFromPages(
  setup: PagesSetup,
  script: PagesScript,
): { setup: SessionSetup; script: SessionScript } {
  const steps: SessionStep[] = [{ do: "settle" }];
  let actor: number | null = null;
  for (const step of script.steps) {
    if (step.do === "up" || step.do === "down") {
      steps.push({ do: "pass", page: step.page, way: step.do });
      continue;
    }
    if (setup.turns && step.do !== "wait") {
      if (actor !== null && actor !== step.page) steps.push({ do: "settle", timePasses: true });
      actor = step.page;
    }
    steps.push(step);
  }
  return {
    setup: { name: setup.name, pages: setup.pages, start: "nobody" },
    script: { ...script, desktops: [], steps },
  };
}

export function runSession(
  rules: Rules,
  setup: SessionSetup,
  script: SessionScript,
  log?: string[],
): SessionResult {
  return new SessionWorld(rules, setup, script, log).run();
}

/* The shortest list of steps found that fails as the seed does, as readable lines. */
export function explainSession(rules: Rules, key: string, seed: number): string {
  const setup = SESSION_SETUPS.get(key)!;
  return explain(rules, `${key} seed ${seed}`, setup, sessionScript(seed, setup));
}

export function explain(
  rules: Rules,
  title: string,
  setup: SessionSetup,
  full: SessionScript,
): string {
  const { whole } = runSession(rules, setup, full);
  const steps = whole
    ? shorten(
        full.steps,
        (rest) => runSession(rules, setup, { ...full, steps: rest }).whole === whole,
      )
    : full.steps;
  const log = [
    `${title}: ${whole ?? "settles"}; size ${label(SIZES[full.size])}, rooms ` +
      full.rooms.map((room, i) => `${NAMES[i]} ${label(SIZES[room])}`).join(", ") +
      `, desktops ${full.desktops.map((size) => label(SIZES[size])).join(", ") || "none"}`,
    `steps: ${JSON.stringify(steps)}`,
  ];
  runSession(rules, setup, { ...full, steps }, log);
  return log.join("\n");
}
