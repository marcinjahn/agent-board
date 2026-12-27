import { expect, type Page, type WebSocketRoute } from "@playwright/test";

import type { Size } from "../../../src/rules/terminal-size.ts";
import { ARBITER } from "../../unit/terminal-size-arbiter.ts";
import { Clock } from "../../unit/terminal-size-model.ts";
import {
  type Fact,
  Host,
  type PageFrame,
  type PageMessage,
  Relay,
  type RelayWorld,
  type Socket,
} from "../../unit/terminal-size-session.ts";
import type { Frame } from "./scripted-terminal";

const TERMINAL = /\/api\/sessions\/[^/]+\/terminal$/;
const LAUNCHING_TERMINAL: Size = { cols: 80, rows: 24 };
const STEP_MS = 50;
/* The page gives up a connection that is silent for longer. */
const ALIVE_EVERY_MS = 2000;

/** One page of a shared session, and what went over its connection. */
export class SharedPage {
  readonly page: Page;
  /** Everything the page sent, in order: a text frame parsed, or the bytes typed. */
  readonly received: (Frame | Buffer)[] = [];
  /** What the page was told about the size, in order. */
  readonly facts: Fact[] = [];

  constructor(page: Page) {
    this.page = page;
  }

  /** The size requests the page sent. */
  requests(): Frame[] {
    return this.received.filter(
      (sent): sent is Frame =>
        !Buffer.isBuffer(sent) &&
        ["wantSize", "fit", "release"].includes(sent.type),
    );
  }

  /** All bytes the page sent, as text. */
  typed(): string {
    return Buffer.concat(this.received.filter(Buffer.isBuffer)).toString();
  }
}

type Connection = {
  shared: SharedPage;
  socket: Socket;
  relay: Relay;
  route: WebSocketRoute;
};

/**
 * One session that several pages use at the same time: the board server and the session host of
 * the size model of the unit tests, with the pages' real connections in place of the model's
 * pages. A terminal launched the session and owns the size at first.
 *
 * Time stands still for the pages and the server alike, and passes only by `pass()` and `until()`.
 */
export class SharedSession implements RelayWorld {
  readonly clock = new Clock();
  readonly host = new Host(LAUNCHING_TERMINAL, this.clock, {
    name: "pages of a browser",
    pages: 2,
    start: "desktop",
  });
  readonly relayRule = ARBITER.server();
  readonly pages: SharedPage[] = [];
  readonly #connections: Connection[] = [];
  #relays: Relay[] = [];
  #relayNumber = 0;
  #screen: string;

  /** `screen` is what the session's program has written before any page joins. */
  constructor(screen = "") {
    this.#screen = screen;
    this.host.launch(LAUNCHING_TERMINAL);
    this.#staysAlive();
  }

  /** The size of the terminal. */
  get size(): Size {
    return this.host.size;
  }

  /** Opens the Control view of session `sid` on `page`, and waits until it owns the size. */
  async open(page: Page, sid: string): Promise<SharedPage> {
    const shared = new SharedPage(page);
    await page.routeWebSocket(TERMINAL, (route) =>
      this.#connect(shared, route),
    );
    const start = new Date("2026-03-04T10:00:00Z");
    await page.clock.install({ time: start });
    await page.clock.pauseAt(new Date(start.getTime() + 1000));
    await page.goto(`/#${sid}/control`);
    this.pages.push(shared);
    await this.until("a page that was just opened owns the size", () => {
      return shared.facts.at(-1)?.owner === "you";
    });
    return shared;
  }

  /** Writes `output` as the session's program does. */
  print(output: string): void {
    this.#screen += output;
    for (const { route } of this.#connections) route.send(Buffer.from(output));
  }

  /** The session host reads nothing more, so that the requests of the pages wait side by side. */
  holdRequests(): void {
    this.host.stalled = true;
  }

  /** The session host reads what has waited, that of one page after that of another. */
  readRequests(order: SharedPage[]): void {
    this.host.stalled = false;
    for (const page of order) {
      for (const { shared, relay } of this.#connections) {
        if (shared !== page) continue;
        while (relay.viewer.up.length) this.host.handle(relay.viewer);
      }
    }
    this.#deliver();
  }

  /** Lets time pass for the server and every page. */
  async pass(ms: number): Promise<void> {
    for (let left = ms; left > 0; left -= STEP_MS) {
      const step = Math.min(left, STEP_MS);
      this.clock.advance(step);
      this.#deliver();
      await Promise.all(this.pages.map(({ page }) => page.clock.runFor(step)));
    }
  }

  /** Lets time pass, at about its real pace, until `probe` holds. */
  async until(
    what: string,
    probe: () => boolean | Promise<boolean>,
  ): Promise<void> {
    await expect
      .poll(
        async () => {
          if (await probe()) return true;
          await this.pass(STEP_MS);
          return probe();
        },
        { message: what, intervals: [STEP_MS] },
      )
      .toBe(true);
  }

  olderFinishing(relay: Relay): boolean {
    return this.#relays.some(
      ({ number, pageGone }) => pageGone && number < relay.number,
    );
  }

  relayClosed(relay: Relay): void {
    this.#relays = this.#relays.filter((one) => one !== relay);
  }

  #connect(shared: SharedPage, route: WebSocketRoute): void {
    const socket: Socket = { up: [], down: [] };
    this.#relayNumber += 1;
    const number = this.#relayNumber;
    const relay = new Relay(this, number, this.pages.indexOf(shared), socket);
    const connection = { shared, socket, relay, route };
    this.#relays.push(relay);
    this.#connections.push(connection);
    route.onMessage((message) => {
      const sent =
        typeof message === "string" ? (JSON.parse(message) as Frame) : message;
      shared.received.push(sent);
      const known = messageOf(sent);
      if (known) socket.up.push(known);
      this.#deliver();
    });
    route.onClose((code, reason) => {
      this.#connections.splice(this.#connections.indexOf(connection), 1);
      socket.up.push({ type: "end" });
      this.#deliver();
      void route.close({ code, reason });
    });
    this.#deliver();
  }

  #staysAlive(): void {
    this.clock.setTimeout(() => {
      for (const { route } of this.#connections)
        route.send(JSON.stringify({ type: "alive" }));
      this.#staysAlive();
    }, ALIVE_EVERY_MS);
  }

  /* Moves every message to where it goes, but none past a session host that reads nothing. */
  #deliver(): void {
    let moved = true;
    while (moved) {
      moved = false;
      for (const relay of this.#relays) {
        const { socket, viewer } = relay;
        if (socket.up.length) relay.fromPage();
        else if (relay.canWrite()) relay.write();
        else if (viewer.up.length && !this.host.stalled)
          this.host.handle(viewer);
        else if (viewer.down.length) relay.fromHost();
        else continue;
        moved = true;
      }
    }
    for (const { shared, socket, route } of this.#connections) {
      for (const frame of socket.down.splice(0)) {
        if (frame.type === "fact") shared.facts.push(frame);
        route.send(this.#wordsOf(frame));
      }
    }
  }

  #wordsOf(frame: PageFrame): string | Buffer {
    switch (frame.type) {
      case "snapshot":
        return Buffer.from(this.#screen);
      case "size":
        return JSON.stringify({ type: "size", ...frame.size });
      case "responder":
        return JSON.stringify({ type: "responder", responder: frame.is });
      case "fact": {
        const { generation, owner, size, answered, applied, late } = frame;
        const outcome = applied ? "applied" : late ? "notYet" : "refused";
        return JSON.stringify({
          type: "sizeFact",
          generation,
          owner,
          ...size,
          answered,
          outcome,
        });
      }
      default:
        return JSON.stringify(frame);
    }
  }
}

/* What a frame of the page is to the size model, or null for one that is nothing to it. */
function messageOf(sent: Frame | Buffer): PageMessage | null {
  if (Buffer.isBuffer(sent) || sent.type === "message")
    return { type: "input" };
  const size = { cols: Number(sent.cols), rows: Number(sent.rows) };
  switch (sent.type) {
    case "fit":
      return { type: "fit", size };
    case "release":
      return { type: "release" };
    case "wantSize": {
      const { want, seq } = sent as Frame & { want: "take"; seq: number };
      return { type: "want", want, seq, size };
    }
    default:
      return null;
  }
}
