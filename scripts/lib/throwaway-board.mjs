// Starts board servers with made-up sessions for whatever looks at the page, with no Node package.
// Everything a run writes is in one temporary directory, and `end()` stops what it started and
// removes that directory.

import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";

const LIVE_PORT = 7433;
/* Read once: `openBrowser` moves this program's temporary directory into the run's own, and a run in
   there would have paths too long for the server's sockets. */
const TEMPORARY = os.tmpdir();
export const DEPLOY_OWNER = "example-org";
/* What the server would otherwise ask this computer about. */
const FAILING_PROGRAMS = [
  "alacritty",
  "claude",
  "claude-cage",
  "cswap",
  "gh",
  "podman",
  "systemctl",
  "systemd-run",
  "tailscale",
  "umbriel",
];

/* A `gh` of one board's own, for a board whose server reads GitHub. `silent` answers no read before
   the server gives up on it, so for that long the page shows the readings as they were seeded. */
const GITHUB_STAND_INS = {
  silent: "exec sleep 20",
  "no-login": "exit 4",
};

/**
 * What a hook of a session said, `minutes` ago. Its other keys are the fields of the event as the
 * server takes them.
 *
 * @typedef {{event: string, minutes: number, [field: string]: unknown}} HookEvent
 */

/**
 * A made-up session: `items` by id, what its hooks said (`events`) and what they last said
 * (`turn`). `ended` leaves its lifeline free.
 *
 * @typedef {object} Session
 * @property {string} title
 * @property {Record<string, object>} [items]
 * @property {HookEvent[]} [events] in their order
 * @property {{state: "stopped" | "working", minutes: number, description?: string}} [turn]
 * @property {string[]} [views] the written views the session declares
 * @property {object} [link] what its launch link says beyond its name, program, location and
 *   directory, or instead of them
 * @property {{name: string, phases: object[]}} [initiative] a phase's `tasks`, `splitStartedAt` and
 *   `now` go to its `TASKS.json`, its other keys to `PHASES.json`
 * @property {boolean} [ended]
 * @property {object[]} [waits] the deployments it waits for, as its board holds them
 * @property {number} [updated] how many minutes ago its board was last written; else its place in
 *   the list
 */

/* ---------- a run ---------- */

export class ThrowawayRun {
  #stops = [];
  #ending = null;

  /** @param {string} name the start of the temporary directory's name */
  constructor(name) {
    this.directory = fs.mkdtempSync(path.join(TEMPORARY, `${name}-`));
  }

  /**
   * What has to be stopped at the end, the latest first.
   *
   * @param {() => Promise<unknown>} stop
   */
  onEnd(stop) {
    this.#stops.push(stop);
  }

  /** @returns {Promise<void>} */
  end() {
    this.#ending ??= (async () => {
      for (const stop of this.#stops.reverse())
        await stop().catch((error) => console.error(error.message));
      fs.rmSync(this.directory, {
        recursive: true,
        force: true,
        maxRetries: 10,
      });
    })();
    return this.#ending;
  }
}

/**
 * Ends `run`, and then the program, at a signal that would end the program.
 *
 * @param {ThrowawayRun} run
 */
export function endAtSignals(run) {
  for (const [signal, status] of [
    ["SIGINT", 130],
    ["SIGTERM", 143],
    ["SIGHUP", 129],
  ])
    process.on(signal, () => run.end().finally(() => process.exit(status)));
}

/* ---------- processes and files ---------- */

function exited(child) {
  if (child.exitCode !== null || child.signalCode !== null)
    return Promise.resolve();
  return new Promise((resolve) => child.once("exit", resolve));
}

/* The output of a program, or an error that says what it wrote. */
export function runProgram(program, args, options) {
  return new Promise((resolve, reject) => {
    const child = spawn(program, args, {
      ...options,
      stdio: ["ignore", "pipe", "pipe"],
    });
    let output = "";
    let errors = "";
    child.stdout.setEncoding("utf8").on("data", (text) => (output += text));
    child.stderr.setEncoding("utf8").on("data", (text) => (errors += text));
    child.on("error", reject);
    child.on("close", (status) => {
      if (status === 0) resolve(output);
      else
        reject(
          new Error(
            `${path.basename(program)} ${args[0]} failed:\n${errors || output}`,
          ),
        );
    });
  });
}

async function until(what, check) {
  const deadline = Date.now() + 20000;
  while (Date.now() < deadline) {
    const result = await check().catch(() => null);
    if (result) return result;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  throw new Error(`gave up waiting for ${what}`);
}

export function writeFile(file, text) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(`${file}.partial`, text);
  fs.renameSync(`${file}.partial`, file);
}

function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.on("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port === LIVE_PORT ? freePort() : port));
    });
  });
}

function minutesBefore(now, minutes) {
  return new Date(now - minutes * 60000).toISOString();
}

function writeProgram(file, script) {
  writeFile(file, `#!/bin/sh\n${script}\n`);
  fs.chmodSync(file, 0o755);
}

/* The environment of everything a board starts: nothing of the caller's is passed on. It names no
   listen address, so the server is on loopback alone. */
function boardEnvironment(root, bin, port, { github, followsDeployments }) {
  if (port === LIVE_PORT)
    throw new Error(`port ${LIVE_PORT} belongs to the user's own board`);
  for (const name of FAILING_PROGRAMS)
    writeProgram(path.join(bin, name), "exit 1");
  const programs = [bin, "/usr/bin", "/bin"];
  if (github) {
    const own = path.join(root, "bin");
    writeProgram(path.join(own, "gh"), GITHUB_STAND_INS[github]);
    programs.unshift(own);
  }
  return {
    ...(!followsDeployments && { AGENT_BOARD_DEPLOY_FOLLOW: "0" }),
    PATH: programs.join(path.delimiter),
    LANG: "C.UTF-8",
    HOME: path.join(root, "home"),
    AGENT_BOARD_STATE: path.join(root, "state"),
    AGENT_BOARD_PRIVATE_DIR: path.join(root, "private"),
    AGENT_BOARD_PORT: String(port),
    AGENT_BOARD_RUNTIME_DIR: path.join(root, "run"),
    AGENT_BOARD_PROJECTS_DIR: path.join(root, "projects"),
    AGENT_BOARD_DEPLOY_OWNERS: DEPLOY_OWNER,
  };
}

/* ---------- a board ---------- */

/**
 * Starts a board server that ends with `run`.
 *
 * @param {ThrowawayRun} run
 * @param {{binary: string, name?: string, startsDeployHubs?: boolean,
 *   github?: keyof typeof GITHUB_STAND_INS, followsDeployments?: boolean}} options `name` tells the
 *   boards of one run apart; `startsDeployHubs` names a directory to start a deploy hub in, so that
 *   the page offers to start one; `github` is the stand-in the board has for `gh`, else one that
 *   fails
 * @returns {Promise<ThrowawayBoard>}
 */
export async function startBoard(
  run,
  {
    binary,
    name = "board",
    startsDeployHubs = false,
    github,
    followsDeployments = true,
  },
) {
  const root = path.join(run.directory, name);
  const port = await freePort();
  const env = boardEnvironment(root, path.join(run.directory, "bin"), port, {
    github,
    followsDeployments,
  });
  for (const part of ["home", "state", "private", "run", "projects"])
    fs.mkdirSync(path.join(root, part), { recursive: true, mode: 0o700 });
  if (startsDeployHubs)
    env.AGENT_BOARD_DEPLOY_HUB_DIRECTORY = path.join(root, "home");
  const address = `http://127.0.0.1:${port}/`;

  const board = new ThrowawayBoard({ run, binary, root, env, address });
  run.onEnd(() => board.stopServer());
  await board.startServer();
  return board;
}

class ThrowawayBoard {
  #run;
  #binary;
  #root;
  #env;
  /* What lets go of a session's lifeline, by its sid. */
  #lifelines = new Map();
  /* The titles of the sessions that were added, by their sid. */
  #titles = new Map();
  #server = null;

  constructor({ run, binary, root, env, address }) {
    this.#run = run;
    this.#binary = binary;
    this.#root = root;
    this.#env = env;
    /** @type {string} */
    this.address = address;
  }

  /* Starts the board's server and waits until it answers. */
  async startServer() {
    const server = spawn(this.#binary, ["serve"], {
      env: this.#env,
      stdio: ["ignore", "ignore", "pipe"],
    });
    this.#server = server;
    let log = "";
    server.stderr
      .setEncoding("utf8")
      .on("data", (text) => (log = (log + text).slice(-4000)));
    server.on("error", (error) => (log = error.message));
    await until("the board server", async () => {
      if (server.pid === undefined || server.exitCode !== null)
        throw new Error("the server has ended");
      return (await this.request("health")).service === "session-board";
    }).catch((error) => {
      throw new Error(`${error.message}\n${log}`);
    });
  }

  async stopServer() {
    const server = this.#server;
    this.#server = null;
    if (server?.pid === undefined) return;
    server.kill("SIGTERM");
    const force = setTimeout(() => server.kill("SIGKILL"), 5000);
    await exited(server);
    clearTimeout(force);
  }

  /**
   * Starts the server anew on the deploy queue `queue`. The server reads the queue's file only as it
   * starts, and then drops a hub whose session has no board, so the sessions are added first.
   *
   * @param {object} queue as the file holds it
   * @param {object} [readings] what was read of GitHub, as its file holds it
   * @param {object} [lines] what the hub was told of those readings, as its file holds it
   */
  async restartWithDeployQueue(queue, readings, lines) {
    await this.stopServer();
    this.#writePrivate("deploy-queue.json", { version: 1, queue });
    if (readings)
      this.#writePrivate("deploy-readings.json", { version: 1, readings });
    if (lines) this.#writePrivate("deploy-lines.json", { version: 1, lines });
    await this.startServer();
    await this.#untilTitled();
  }

  /**
   * Puts sessions on the board, listed in the order given, and waits until the server shows them.
   *
   * @param {Record<string, Session>} sessions by sid
   * @param {number} [now] what their times are counted back from
   */
  async addSessions(sessions, now = Date.now()) {
    for (const [sid, session] of Object.entries(sessions))
      await this.#seed(sid, session, now);

    // Writes are stamped with the real time, and the tabs are ordered by it.
    Object.keys(sessions).forEach((sid, index) => {
      const file = this.#boardFile(sid);
      const board = JSON.parse(fs.readFileSync(file, "utf8"));
      board.session.updatedAt = minutesBefore(
        now,
        sessions[sid].updated ?? index + 1,
      );
      writeFile(file, JSON.stringify(board));
    });

    for (const [sid, session] of Object.entries(sessions))
      this.#titles.set(sid, session.title);
    await this.#untilTitled();
  }

  async #untilTitled() {
    await until("the sessions' titles", async () => {
      const board = await this.request("api/board");
      const titles = new Map(
        board.sessions.map((session) => [session.id, session.displayedTitle]),
      );
      return [...this.#titles].every(
        ([sid, title]) => titles.get(sid) === title,
      );
    });
  }

  /**
   * Writes the plan of a session that was added with one anew.
   *
   * @param {string} sid
   * @param {NonNullable<Session["initiative"]>} initiative
   */
  changeInitiative(sid, initiative) {
    const plan = this.#planDirectory(sid);
    const { mtimeMs } = fs.statSync(path.join(plan, "PHASES.json"));
    writePlan(plan, initiative, new Date(mtimeMs + 1000));
  }

  /**
   * Breaks the plan of a session that was added with one, after the server has read it, so that the
   * last good reading is what it still shows.
   *
   * @param {string} sid
   */
  async damagePlan(sid) {
    await this.request(`api/sessions/${sid}/initiative`);
    const file = path.join(this.#planDirectory(sid), "PHASES.json");
    const changed = new Date(fs.statSync(file).mtimeMs + 1000);
    writeFile(file, '{"initiative": ');
    fs.utimesSync(file, changed, changed);
  }

  /**
   * A session whose board file is not JSON.
   *
   * @param {string} sid
   */
  addDamagedSession(sid) {
    writeFile(this.#boardFile(sid), '{"version": 1, "session": {');
  }

  /**
   * Takes a session off the board as if it had never been there.
   *
   * @param {string} sid
   */
  async removeSession(sid) {
    await this.#lifelines.get(sid)?.();
    this.#lifelines.delete(sid);
    this.#titles.delete(sid);
    await until(`the end of ${sid}`, async () => {
      for (const file of [
        this.#boardFile(sid),
        this.#lifelineFile(sid),
        this.#transcriptFile(sid),
      ])
        fs.rmSync(file, { force: true });
      const board = await this.request("api/board");
      return !board.sessions.some((session) => session.id === sid);
    });
  }

  /**
   * Asks the server, with a POST when there is a body.
   *
   * @param {string} route
   * @param {object} [body]
   * @returns {Promise<any>}
   */
  async request(route, body) {
    const response = await fetch(this.address + route, {
      method: body ? "POST" : "GET",
      headers: body ? { "Content-Type": "application/json" } : {},
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(10000),
    });
    const reply = await response.json();
    if (!response.ok)
      throw new Error(`${route}: ${response.status} ${reply.error}`);
    return reply;
  }

  /**
   * Runs the board's own command line against this board.
   *
   * @param {...string} args
   * @returns {Promise<string>}
   */
  cli(...args) {
    return runProgram(this.#binary, args, { env: this.#env, cwd: this.#root });
  }

  #writePrivate(name, content) {
    const file = path.join(this.#root, "private", name);
    writeFile(file, JSON.stringify(content));
    fs.chmodSync(file, 0o600);
  }

  #boardFile(sid) {
    return path.join(this.#root, "state", "boards", `${sid}.json`);
  }

  #lifelineFile(sid) {
    return path.join(this.#root, "state", "lifelines", sid);
  }

  #transcriptFile(sid) {
    return path.join(this.#root, "projects", "library", `${sid}.jsonl`);
  }

  #planDirectory(sid) {
    return path.join(this.#root, "plans", sid);
  }

  /* Holds the session's lifeline for as long as this program runs, and returns the holder's pid. */
  #holdLifeline(sid) {
    const file = this.#lifelineFile(sid);
    writeFile(file, "");
    // `cat` ends, and the lock with it, when its input closes, however this program ends.
    const holder = spawn("flock", ["--exclusive", file, "cat"], {
      stdio: ["pipe", "ignore", "ignore"],
    });
    const release = async () => {
      holder.stdin.end();
      await exited(holder);
    };
    this.#lifelines.set(sid, release);
    this.#run.onEnd(release);
    return holder.pid;
  }

  async #seed(sid, session, now) {
    const link = {
      name: sid,
      programPid: session.ended ? process.pid : this.#holdLifeline(sid),
      location: "host",
      cwd: "/srv/lending-library",
      ...session.link,
    };
    writeFile(
      this.#boardFile(sid),
      JSON.stringify({
        version: 1,
        session: {
          archived: false,
          updatedAt: minutesBefore(now, 0),
          views: session.views,
        },
        items: {},
        deliveries: {},
        link,
        ...(session.waits && { deploymentWaits: session.waits }),
      }),
    );
    writeFile(
      this.#transcriptFile(sid),
      `${JSON.stringify({ type: "custom-title", customTitle: session.title, sessionId: sid })}\n`,
    );

    for (const [id, item] of Object.entries(session.items ?? {}))
      await this.cli("item", "--session", sid, id, JSON.stringify(item));
    if (session.initiative) {
      const plan = this.#planDirectory(sid);
      writePlan(plan, session.initiative, new Date(minutesBefore(now, 3)));
      await this.cli("initiative", plan, "--session", sid);
    }
    for (const event of session.events ?? [])
      await this.#sendEvent(sid, event, now);
    if (session.turn && !session.ended)
      await this.#sendTurn(sid, session.turn, now);
  }

  async #sendTurn(sid, turn, now) {
    const { state, minutes, description } = turn;
    const prompt = { event: "UserPromptSubmit", minutes: minutes + 1 };
    await this.#sendEvent(sid, prompt, now);
    const last =
      state === "stopped"
        ? { event: "Stop", minutes }
        : { event: "PreToolUse", minutes, tool: "Bash", description };
    await this.#sendEvent(sid, last, now);
  }

  async #sendEvent(sid, { event, minutes, ...fields }, now) {
    const { result } = await this.request(`api/sessions/${sid}/events`, {
      name: sid,
      event,
      at: minutesBefore(now, minutes),
      ...fields,
    });
    if (result !== "taken")
      throw new Error(`the ${event} event of ${sid} was ${result}`);
  }
}

/* Every file of the plan says that it was last changed at `changed`, but the tasks of a phase that
   says when it was completed: they were last changed then. */
function writePlan(plan, { name, phases }, changed) {
  const index = path.join(plan, "PHASES.json");
  const files = new Map([[index, changed]]);
  const listed = phases.map(
    ({ tasks, splitStartedAt, now, ...phase }, index) => {
      const id = index + 1;
      const dir = `phase-${id}`;
      fs.mkdirSync(path.join(plan, dir), { recursive: true });
      if (tasks || splitStartedAt || now) {
        const file = path.join(plan, dir, "TASKS.json");
        const content = { splitStartedAt, now, tasks: tasks ?? [] };
        writeFile(file, JSON.stringify(content));
        const { completedAt } = phase;
        files.set(file, completedAt ? new Date(completedAt) : changed);
      }
      return { id, dir, blockedBy: [], upstreamGate: "none", ...phase };
    },
  );
  writeFile(index, JSON.stringify({ initiative: name, phases: listed }));
  for (const [file, at] of files) fs.utimesSync(file, at, at);
}
