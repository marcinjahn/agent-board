import {
  expect,
  type BrowserContext,
  type WebSocketRoute,
} from "@playwright/test";

/** A text frame, as the page and the server exchange them: an object with a `type`. */
export type Frame = { type: string; [field: string]: unknown };

const TERMINAL = /\/api\/(?:sessions|start)\/([^/]+)\/terminal$/;

/**
 * Stands in for the server's end of the terminal's WebSocket, for every session. A connection
 * starts as a session host starts it: reset, size, responder, then what is on `screen`.
 *
 * It never sends `alive` by itself, and the page gives up a connection that is silent for ten
 * seconds of its own clock: a test that moves the clock that far sends one with `tell()`.
 */
export class ScriptedTerminal {
  /** What a new connection shows at once. */
  screen = "";
  /** Whether the session takes the size the page asks for. */
  takesSize = true;
  /** The session of each connection the page asked for, refused ones included. */
  readonly asked: string[] = [];
  /** Everything the page sent, in order: a text frame parsed, or the bytes typed. */
  readonly received: (Frame | Buffer)[] = [];

  #socket: WebSocketRoute | null = null;
  #refuses = false;

  async attach(context: BrowserContext): Promise<void> {
    await context.routeWebSocket(TERMINAL, (socket) => this.#open(socket));
  }

  /** Waits until the page has a connection. */
  async connected(): Promise<void> {
    await expect
      .poll(() => this.#socket !== null, {
        message: "the page connects its terminal",
      })
      .toBe(true);
  }

  /** Sends what the session's program writes. */
  send(output: string | Buffer): void {
    this.#connection().send(Buffer.from(output));
  }

  /** Sends a text frame of the server. */
  tell(frame: Frame): void {
    this.#connection().send(JSON.stringify(frame));
  }

  /** The text frames of one type the page sent. */
  frames(type: string): Frame[] {
    return this.received.filter(
      (sent): sent is Frame => !Buffer.isBuffer(sent) && sent.type === type,
    );
  }

  /** All bytes the page sent, as text. */
  typed(): string {
    return Buffer.concat(this.received.filter(Buffer.isBuffer)).toString();
  }

  /** Closes the connection; the page may connect again. */
  async close(): Promise<void> {
    const socket = this.#connection();
    this.#socket = null;
    await socket.close();
  }

  /** Refuses every further connection before it opens, until `accept()`. */
  refuse(): void {
    this.#refuses = true;
  }

  accept(): void {
    this.#refuses = false;
  }

  #connection(): WebSocketRoute {
    if (!this.#socket) throw new Error("the page has no terminal connection");
    return this.#socket;
  }

  async #open(socket: WebSocketRoute): Promise<void> {
    this.asked.push(
      decodeURIComponent(TERMINAL.exec(new URL(socket.url()).pathname)![1]),
    );
    if (this.#refuses) {
      await socket.close();
      return;
    }
    this.#socket = socket;
    socket.onClose((code, reason) => {
      if (this.#socket === socket) this.#socket = null;
      void socket.close({ code, reason });
    });
    socket.onMessage((message) => {
      if (typeof message !== "string") {
        this.received.push(message);
        return;
      }
      const frame = JSON.parse(message) as Frame;
      this.received.push(frame);
      if (frame.type === "fit" && this.takesSize)
        socket.send(
          JSON.stringify({ type: "size", cols: frame.cols, rows: frame.rows }),
        );
    });
    this.tell({ type: "reset" });
    this.tell({ type: "size", cols: 80, rows: 24 });
    this.tell({ type: "responder", responder: true });
    if (this.screen) this.send(this.screen);
  }
}
