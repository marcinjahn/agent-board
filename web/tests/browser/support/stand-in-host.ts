import http from "node:http";
import type { AddressInfo } from "node:net";
import { buffer } from "node:stream/consumers";

import { expect, type Page } from "@playwright/test";

/** One of the two files a page build's document names. */
export type BuildFile = "script" | "stylesheet";

const ENDINGS = { script: "js", stylesheet: "css" };

/** Path of a file of a made-up page build: the real name, the build's own, and the ending. */
const BUILD_FILE = /^(\/assets\/.+)-build-(\w+)\.(js|css)$/;

/** What carries the build's name on the page, once from the script and once from the stylesheet. */
const MARK = "page-build-mark";

/* Headers that say how the real answer was sent, not what it is. */
const OF_THE_BODY = ["content-length", "transfer-encoding", "connection"];

type Answer = {
  status: number;
  headers: http.IncomingHttpHeaders;
  body: Buffer;
};

/**
 * A host at one loopback address, whatever becomes of the server behind it. It hands every request
 * to a real board and can stop, start again, fail like a proxy, hold its answers, or serve another
 * page build.
 *
 * A page build here is the real one under a name of its own: its hashed files are renamed, and it
 * says its name on the page (`expectBuild`). Files of any other build are not found, as on a host
 * that was updated.
 */
export class StandInHost {
  readonly address: string;
  readonly #board: URL;
  readonly #server: http.Server;
  #build = "first";
  /** The build that an opened page is given in place of the served one. */
  #opened: string | null = null;
  #state: "up" | "stopped" | "bad gateway" = "up";
  #fault: { file: BuildFile; kind: "missing" | "broken off" } | null = null;
  #faultsMet = 0;
  #worker: string | null = null;
  #holds: { path: RegExp; released: Promise<void> }[] = [];

  private constructor(board: string, server: http.Server) {
    this.#board = new URL(board);
    this.#server = server;
    const { port } = server.address() as AddressInfo;
    this.address = `http://127.0.0.1:${port}/`;
    server.on("request", (request, response) => {
      this.#answer(request, response).catch(() => response.destroy());
    });
    /* The port stays taken while the host is stopped, so that nothing else can get it. */
    server.on("connection", (socket) => {
      if (this.#state === "stopped") socket.destroy();
    });
  }

  static async open(board: string): Promise<StandInHost> {
    const server = http.createServer();
    await new Promise<void>((resolve, reject) => {
      server.once("error", reject);
      server.listen(0, "127.0.0.1", resolve);
    });
    return new StandInHost(board, server);
  }

  async close(): Promise<void> {
    const closed = new Promise((resolve) => this.#server.close(resolve));
    this.#server.closeAllConnections();
    await closed;
  }

  /**
   * Serves the page build of this name from now on. With `opened`, a page that is opened gets that
   * one instead, while whoever asks which build is served is told of `build`.
   */
  serve(build: string, { opened }: { opened?: string } = {}): void {
    this.#build = build;
    this.#opened = opened ?? null;
    this.#fault = null;
  }

  /** The served build lacks this file. */
  lack(file: BuildFile): void {
    this.#fault = { file, kind: "missing" };
  }

  /** The connection ends half way through this file of the served build. */
  breakOff(file: BuildFile): void {
    this.#fault = { file, kind: "broken off" };
  }

  /** The served build has all its files again. */
  mend(): void {
    this.#fault = null;
  }

  /** How often a file was asked for that the served build lacks or breaks off. */
  get faultsMet(): number {
    return this.#faultsMet;
  }

  /** Serves this text as the page's service worker. */
  serveWorker(script: string): void {
    this.#worker = script;
  }

  /** Takes no request any more and ends those under way. */
  stop(): void {
    this.#state = "stopped";
    this.#server.closeAllConnections();
  }

  /** Answers like a proxy whose server is away. */
  answerBadGateway(): void {
    this.#state = "bad gateway";
  }

  start(): void {
    this.#state = "up";
  }

  /** Keeps back every answer to `path` until the returned function is called. */
  hold(path: RegExp): () => void {
    let release!: () => void;
    const released = new Promise<void>((resolve) => (release = resolve));
    const hold = { path, released };
    this.#holds.push(hold);
    return () => {
      this.#holds = this.#holds.filter((held) => held !== hold);
      release();
    };
  }

  async #answer(
    request: http.IncomingMessage,
    response: http.ServerResponse,
  ): Promise<void> {
    const { pathname } = new URL(request.url!, this.address);
    const sent = await buffer(request);
    await Promise.all(
      this.#holds
        .filter(({ path }) => path.test(pathname))
        .map(({ released }) => released),
    );
    if (response.destroyed) return;
    if (this.#state === "bad gateway") {
      response.writeHead(502, { "Content-Type": "text/html" });
      response.end("<!doctype html><title>Bad gateway</title>");
      return;
    }
    if (pathname === "/") return this.#answerDocument(request, response);
    const [, name, build, ending] = BUILD_FILE.exec(pathname) ?? [];
    if (name) return this.#answerFile(response, name, build!, ending!);
    const answer = await this.#ask(
      request.method!,
      request.url!,
      request.headers,
      sent,
    );
    const isWorker = pathname === "/service-worker.js" && this.#worker !== null;
    response.writeHead(answer.status, answer.headers);
    response.end(isWorker ? this.#worker : answer.body);
  }

  async #answerDocument(
    request: http.IncomingMessage,
    response: http.ServerResponse,
  ): Promise<void> {
    const isOpening = /\btext\/html\b/.test(request.headers.accept ?? "");
    const build = (isOpening && this.#opened) || this.#build;
    const { headers, body } = await this.#ask("GET", "/");
    const tag = `"${build}-${headers.etag?.replace(/\W/g, "")}"`;
    if (request.headers["if-none-match"] === tag) {
      response.writeHead(304, { ...headers, etag: tag });
      response.end();
      return;
    }
    response.writeHead(200, { ...headers, etag: tag });
    response.end(
      body
        .toString()
        .replace(/(assets\/[^"]+)\.(js|css)"/g, `$1-build-${build}.$2"`),
    );
  }

  async #answerFile(
    response: http.ServerResponse,
    name: string,
    build: string,
    ending: string,
  ): Promise<void> {
    const fault =
      this.#fault && ENDINGS[this.#fault.file] === ending ? this.#fault : null;
    if (fault) this.#faultsMet++;
    const isServed = build === this.#build || build === this.#opened;
    if (!isServed || fault?.kind === "missing") {
      response.writeHead(404, { "Content-Type": "application/json" });
      response.end('{"error":"not found"}');
      return;
    }
    const { status, headers, body } = await this.#ask(
      "GET",
      `${name}.${ending}`,
    );
    const mark =
      ending === "js" ? scriptMark(build) : `\n#${MARK}{--style:${build}}`;
    const whole = Buffer.concat([body, Buffer.from(mark)]);
    response.writeHead(status, {
      ...headers,
      etag: `"${build}"`,
      "content-length": whole.length,
    });
    if (fault)
      response.write(whole.subarray(0, whole.length / 2), () =>
        response.destroy(),
      );
    else response.end(whole);
  }

  /** What the real board answers, whose guards want its own address in the request. */
  #ask(
    method: string,
    path: string,
    headers: http.IncomingHttpHeaders = {},
    body?: Buffer,
  ): Promise<Answer> {
    return new Promise((resolve, reject) => {
      const own = { ...headers, host: this.#board.host };
      if (headers.origin) own.origin = this.#board.origin;
      http
        .request(new URL(path, this.#board), { method, headers: own })
        .on("error", reject)
        .on("response", (answer) => {
          const kept = Object.entries(answer.headers).filter(
            ([name]) => !OF_THE_BODY.includes(name),
          );
          buffer(answer).then(
            (body) =>
              resolve({
                status: answer.statusCode!,
                headers: Object.fromEntries(kept),
                body,
              }),
            reject,
          );
        })
        .end(body);
    });
  }
}

/* The mark lies over the page and takes no room and no press. */
function scriptMark(build: string): string {
  return `
{
  const mark = document.createElement("p");
  mark.id = "${MARK}";
  mark.textContent = "${build}";
  mark.style.cssText = "position:fixed;top:0;right:0;margin:0;pointer-events:none";
  document.body.append(mark);
}`;
}

/** The page on screen is of this page build, its script and its stylesheet alike. */
export async function expectBuild(page: Page, build: string): Promise<void> {
  const mark = page.locator(`#${MARK}`);
  await expect(mark).toHaveText(build);
  await expect(mark).toHaveCSS("--style", build);
}
