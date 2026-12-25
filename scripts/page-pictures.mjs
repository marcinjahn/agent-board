#!/usr/bin/env node
// Starts a throwaway board with made-up sessions and takes pictures of the page, with no Node
// package: the browser is driven through the `playwright-cli` program on PATH. Everything the board
// and the browser write goes into a temporary directory that is removed at the end.

import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const REPOSITORY = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
const LIVE_PORT = 7433;
const BROWSER_SESSION = `page-pictures-${process.pid}`;
const DEPLOY_OWNER = "example-org";
/* What the server would otherwise ask this computer about. */
const FAILING_PROGRAMS = [
  "alacritty",
  "claude",
  "claude-cage",
  "gh",
  "podman",
  "systemctl",
  "systemd-run",
  "umbriel",
];

const USAGE = `usage: node scripts/page-pictures.mjs --out <directory> [options]
       node scripts/page-pictures.mjs --serve [--scene <name>] [--binary <path>]

  --binary <path>       the board binary (default target/debug/session-board)
  --out <directory>     where the pictures go
  --scene <name>        a scene to take, repeatable (default all)
  --size <W>x<H>        a window size, repeatable (default 1400x900, with --phone 390x844)
  --theme light|dark    one theme (default both)
  --phone               a coarse pointer, touch and device scale 2
  --page <file>         what the browser gets for / instead of the served page
  --styles              write the computed styles of every element beside each picture
  --serve               start the board, print its address and wait until interrupted`;

/* ---------- the made-up sessions ---------- */

const decision = {
  kind: "decision",
  title: "How long may a member keep a borrowed book?",
  why: "The reminder schedule and the overdue report both depend on the loan period.",
  unblocks: "Reminder e-mails",
  options: [
    {
      label: "Three weeks",
      detail: "What the printed rules of the library say today.",
    },
    {
      label: "Four weeks",
      detail: "Fewer renewals at the desk, longer waits for popular titles.",
    },
  ],
  recommended: "Three weeks",
  order: 1,
};

const action = {
  kind: "action",
  title: "Apply the new shelf codes to the catalogue",
  why: "The import runs against the library's own database, which the session cannot reach.",
  commands: [
    {
      label: "Check first",
      text: "catalogue import --dry-run shelf-codes.csv",
    },
    { label: "Apply", text: "catalogue import shelf-codes.csv" },
  ],
  order: 2,
};

const LOAN_ITEMS = {
  "loan-period": decision,
  "shelf-codes": action,
  "renewal-pr": {
    kind: "pr",
    title: "Let members renew a loan online",
    url: `https://github.com/${DEPLOY_OWNER}/lending-library/pull/41`,
    order: 3,
  },
  "barcode-supplier": {
    kind: "waiting",
    title: "The supplier's barcode labels",
    why: "Ordered for the new returns shelf; the delivery date is not confirmed.",
    order: 4,
  },
  "fine-table": {
    kind: "action",
    title: "Confirm the fine table",
    status: "done",
    note: "Taken from the signed rules instead.",
    order: 5,
  },
  "card-format": {
    kind: "decision",
    title: "Which format do member cards use?",
    status: "done",
    options: [{ label: "Numbers only" }, { label: "Letters and numbers" }],
    order: 6,
  },
  "paper-slips": {
    kind: "action",
    title: "Print paper loan slips",
    status: "dropped",
    order: 7,
  },
};

const LONG_TITLE =
  "Move every record of the old card index into the catalogue, keeping the notes that the " +
  "volunteers wrote in the margins and marking the ones nobody can read any more";

function task(id, title, status, more = {}) {
  return {
    id,
    title,
    status,
    type: "implementation",
    model: "opus",
    blockedBy: [],
    ...more,
  };
}

/* One phase for each thing a phase's row can say that needs no answer from GitHub. */
const PHASES = [
  {
    title: "Member records",
    status: "completed",
    tasks: [task(1, "Import", "completed")],
  },
  {
    title: "Loan history",
    status: "completed",
    tasks: [task(1, "Import", "completed"), task(2, "Check totals", "pending")],
  },
  {
    title: "Card index",
    status: "in_progress",
    tasks: [
      task(1, "Scan the cards", "completed"),
      task(2, LONG_TITLE, "in_progress"),
      task(3, "Review the import", "pending", {
        type: "verification",
        blockedBy: [1, 2],
      }),
    ],
  },
  {
    title: "Shelf labels",
    status: "in_progress",
    tasks: [
      task(1, "Choose the label size", "pending", {
        type: "user",
        model: undefined,
      }),
    ],
  },
  {
    title: "Returns desk",
    status: "in_progress",
    tasks: [
      task(1, "Draw the screen", "completed", {
        type: "verification",
        review: { outcome: "issues_found", decision: "pending" },
      }),
    ],
  },
  { title: "Opening hours", status: "in_progress" },
  {
    title: "Holds queue",
    status: "in_progress",
    tasks: [
      task(1, "Store holds", "completed"),
      task(2, "Notify the next member", "pending"),
    ],
  },
  {
    title: "Overdue report",
    status: "in_progress",
    tasks: [task(1, "Write the report", "completed")],
  },
  {
    title: "Public search",
    status: "pending",
    blockedBy: [3],
    upstreamGate: "merged",
  },
  { title: "Self-service kiosk", status: "pending" },
  { title: "Branch transfers", status: "on_hold" },
  { title: "Fax notices", status: "dropped" },
];

const DEPLOYMENTS = [
  { number: 31, title: "Show the due date on receipts", state: "succeeded" },
  { number: 32, title: "Send a reminder two days before", state: "failed" },
  {
    number: 33,
    title: "Search the catalogue by shelf code",
    state: "deploying",
    run: { number: 7001, state: "running", label: "Build", stage: "staging" },
  },
  { number: 34, title: "Let members place a hold", state: "needs_you" },
  { number: 35, title: "Export the loan statistics", state: "queued" },
];

const EXCERPT =
  "The reminder e-mail now lists every book that is due, oldest first.\n\n" +
  "Shall I also send it to members who only have reservations?";

/* What the server says of a session with open dialogs and with answers on their way. */
const DIALOGS = {
  mirroredItems: [
    {
      id: "ask-reminder",
      kind: "question",
      questions: [
        {
          question: "Should a renewed loan be reminded of again?",
          options: [
            { label: "Yes", description: "One reminder for each due date." },
            { label: "No", description: "The first reminder is enough." },
          ],
        },
      ],
    },
    {
      id: "run-import",
      kind: "permission",
      tool: "Bash",
      description: "Count the loans that end this week",
      subagent: true,
    },
    {
      id: "plan-renewal",
      kind: "plan",
      ended: { how: "approved" },
    },
  ],
  items: {
    "loan-period": {
      user: { answer: "Four weeks" },
      pending: true,
      typed: "failed",
    },
    "shelf-codes": { user: { done: true }, pending: true, typed: "delivered" },
    "renewal-pr": { prState: "open", checks: "failing" },
  },
};

const STARTING = { name: "returns-shelf", directory: "/srv/returns-shelf" };

const START_ANSWERS = {
  "api/start": {
    GET: {
      body: {
        available: true,
        home: "/srv",
        recentDirectories: ["/srv/lending-library", "/srv/reading-room"],
        cageModes: ["default", "offline", "read-only"],
        defaultCageMode: "default",
      },
    },
    POST: {
      status: 500,
      body: {
        error: "The session ended before it was ready",
        output: "reading-room: loading the settings\nerror: no such directory",
      },
    },
  },
  "api/directories": {
    GET: {
      body: {
        path: "/srv",
        parent: "/",
        directories: ["archive", "lending-library", "reading-room"],
      },
    },
  },
};

const QR_CODE =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" ' +
  'fill="#fff"/><path d="M1 1h3v3h-3zM6 1h3v3h-3zM1 6h3v3h-3zM6 6h1v1h-1zM8 8h1v1h-1z"/></svg>';

const ADDRESS_ANSWERS = {
  "api/addresses": {
    GET: {
      body: {
        addresses: [
          {
            address: "192.0.2.7",
            kind: "address",
            class: "private",
            url: "http://192.0.2.7:7000/",
            listening: true,
            phoneLink: true,
            qrCode: "made-up-code",
          },
          {
            address: "192.0.2.80",
            kind: "address",
            class: "tailnet",
            url: "http://192.0.2.80:7000/",
            listening: true,
            qrCode: "made-up-code",
          },
        ],
      },
    },
  },
  "made-up-code": { GET: { type: "image/svg+xml", body: QR_CODE } },
};

/* A session is `items` and what its hooks last said (`turn`); `ended` leaves its lifeline free. */
const BOARDS = {
  main: {
    loans: {
      title: "Lending desk: renewals",
      turn: {
        state: "stopped",
        minutes: 4,
        excerpt: "Two things need you before I go on.",
      },
      items: LOAN_ITEMS,
    },
    catalogue: {
      title: "Catalogue migration",
      turn: {
        state: "working",
        minutes: 2,
        description: "Reading the card index scans",
      },
      initiative: { name: "catalogue-migration", phases: PHASES },
    },
    releases: {
      title: "Library releases",
      turn: {
        state: "stopped",
        minutes: 25,
        excerpt: "Watching the deployment of the search.",
      },
      deployments: DEPLOYMENTS,
    },
    reminders: {
      title: "Reminder e-mails",
      turn: { state: "stopped", minutes: 7, excerpt: EXCERPT },
    },
    inventory: {
      title: "Yearly inventory",
      ended: true,
      items: {
        "count-sheets": {
          kind: "action",
          title: "File the count sheets",
          order: 1,
        },
        "missing-list": {
          kind: "action",
          title: "Publish the missing list",
          status: "done",
        },
      },
    },
    newsletter: { title: "Newsletter draft" },
  },
  busy: {
    everything: {
      title: "Catalogue and lending desk",
      turn: {
        state: "stopped",
        minutes: 6,
        excerpt: "The import waits for the shelf codes.",
      },
      items: {
        ...LOAN_ITEMS,
        "scanner-repair": {
          kind: "waiting",
          title: "The repair of the hand scanner at the returns desk",
          why: "The workshop has it since Monday.",
          order: 8,
        },
        "branch-list": {
          kind: "waiting",
          title: "The list of branches that take part",
          order: 9,
        },
      },
      initiative: { name: "catalogue-migration", phases: PHASES },
    },
  },
  none: {},
  over: {
    inventory: { title: "Yearly inventory", ended: true },
    "old-rota": { title: "Volunteer rota of last year", ended: true },
  },
  many: Object.fromEntries(
    [
      "Acquisitions",
      "Reading room bookings",
      "Story hour sign-up",
      "Donation intake",
      "Inter-library loans",
      "Volunteer rota",
      "Printer quotas",
      "Local history archive",
      "Audio book licences",
      "Summer reading challenge",
      "Accessibility review of the public catalogue terminals",
      "Opening hours page",
      "Damaged book repairs",
      "Member card design",
      "Annual report",
    ].map((title, index) => [
      `desk-${String(index + 1).padStart(2, "0")}`,
      {
        title,
        turn: { state: index % 3 ? "stopped" : "working", minutes: index + 1 },
        items: index % 4 === 1 ? { "loan-period": decision } : {},
        ended: index % 7 === 6,
      },
    ]),
  ),
};

/* The board file of this session is not JSON, on the board named `main`. */
const DAMAGED = "damaged";

const TERMINAL = {
  output: [
    "\x1b[1;36m>\x1b[0m Add online renewals to the lending desk",
    "",
    "\x1b[32m●\x1b[0m I will look at how loans are stored first.",
    "",
    "\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(loans/record.py)",
    "  \x1b[2m⎿  Read 84 lines\x1b[0m",
    "",
    "\x1b[32m●\x1b[0m \x1b[1mBash\x1b[0m(python -m pytest loans)",
    "  \x1b[2m⎿\x1b[0m  \x1b[32m12 passed\x1b[0m, \x1b[33m1 skipped\x1b[0m",
    "",
    "\x1b[33m✻\x1b[0m Waiting for your answer about the loan period.",
    "",
    "\x1b[2m────────────────────────────────────────────────────────────────\x1b[0m",
    "> ",
  ].join("\r\n"),
};

/* ---------- scenes ---------- */

/* `board` is the made-up board a scene is taken on, `hash` the address on it, `ready` what has to
   be on the page before anything else happens, and `steps` what is then done, in order.
   `window` pictures the window alone, for a view that is fitted to it. `atEnd` shows the end of the
   column that scrolls by itself, where the page has one, instead of its beginning.
   What a throwaway board cannot get into is told to the page alone: `added` is what `GET /api/board`
   answers besides (`starting`, and by session fields and items), `answers` what other addresses
   answer, and `silent` those that never do. The step `lose` cuts the page off the board. */
const SCENES = [
  { name: "waiting", board: "main", hash: "loans", ready: "#session h1" },
  {
    name: "waiting-finished",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    steps: [{ openFinished: true }],
    atEnd: true,
  },
  {
    name: "search",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    steps: [{ fill: "#q", text: "shelf" }],
  },
  {
    name: "archive-confirm",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    steps: [{ click: "#archive" }],
    atEnd: true,
  },
  {
    name: "initiative",
    board: "main",
    hash: "catalogue",
    ready: "#session h1",
  },
  {
    name: "initiative-open",
    board: "main",
    hash: "catalogue",
    ready: "#session h1",
    steps: [{ unfold: true }],
  },
  {
    name: "deployments",
    board: "main",
    hash: "releases",
    ready: "#session h1",
  },
  { name: "your-turn", board: "main", hash: "reminders", ready: "#session h1" },
  { name: "ended", board: "main", hash: "inventory", ready: "#session h1" },
  { name: "empty", board: "main", hash: "newsletter", ready: "#session h1" },
  {
    name: "unreadable",
    board: "main",
    hash: "damaged",
    ready: "#session .state-line",
  },
  {
    name: "dialogs",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    added: { sessions: { loans: DIALOGS } },
  },
  { name: "busy", board: "busy", hash: "everything", ready: "#session h1" },
  {
    name: "starting",
    board: "main",
    hash: "starting:returns-shelf",
    ready: "#terminal-frame .xterm-rows",
    added: { starting: [STARTING] },
    window: true,
  },
  {
    name: "start-form",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    answers: START_ANSWERS,
    steps: [{ click: "#sessions-switch", ifShown: true }, { click: "#start-open" }],
  },
  {
    name: "start-browse",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    answers: START_ANSWERS,
    steps: [
      { click: "#sessions-switch", ifShown: true },
      { click: "#start-open" },
      { click: ".start-directory button" },
    ],
  },
  {
    name: "start-failed",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    answers: START_ANSWERS,
    steps: [
      { click: "#sessions-switch", ifShown: true },
      { click: "#start-open" },
      { fill: "#start-directory", text: "/srv/reading-room" },
      { click: "#start-submit" },
    ],
  },
  {
    name: "phone-panel",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    answers: ADDRESS_ANSWERS,
    steps: [{ click: ".open-on-phone" }],
  },
  { name: "no-sessions", board: "none", hash: "", ready: "#app .blank" },
  { name: "all-ended", board: "over", hash: "", ready: "#app .blank" },
  {
    name: "loading",
    board: "main",
    hash: "loans",
    ready: "#app .blank",
    silent: ["api/board"],
  },
  {
    name: "server-lost",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    steps: [{ lose: true }],
  },
  { name: "many", board: "many", hash: "desk-01", ready: "#session h1" },
  {
    name: "control",
    board: "main",
    hash: "loans/control",
    ready: "#terminal-frame .xterm-rows",
    window: true,
  },
  {
    name: "sessions",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    // Only a phone keeps the sessions on a page of their own.
    steps: [{ click: "#sessions-switch", ifShown: true }],
    window: true,
  },
  {
    name: "control-menu",
    board: "main",
    hash: "loans/control",
    ready: "#terminal-frame .xterm-rows",
    steps: [{ click: "#control-menu", ifShown: true }],
    window: true,
  },
  {
    name: "terminal-closed",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    steps: [{ click: "#terminal-close", ifShown: true }],
  },
  {
    name: "control-end",
    board: "main",
    hash: "loans/control",
    ready: "#terminal-frame .xterm-rows",
    window: true,
    // The compact view keeps the control in the session menu.
    steps: [
      { click: "#control-menu", ifShown: true },
      { click: "#end-session" },
    ],
  },
];

/* ---------- processes and files ---------- */

/* What has to be stopped at the end, the latest first. */
const stops = [];
let directory = null;
let cleaning = null;

function cleanUp() {
  cleaning ??= (async () => {
    for (const stop of stops.reverse())
      await stop().catch((error) => console.error(error.message));
    if (directory)
      fs.rmSync(directory, { recursive: true, force: true, maxRetries: 10 });
  })();
  return cleaning;
}

function exited(child) {
  if (child.exitCode !== null || child.signalCode !== null)
    return Promise.resolve();
  return new Promise((resolve) => child.once("exit", resolve));
}

/* The output of a program, or an error that says what it wrote. */
function run(program, args, options) {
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

function writeFile(file, text) {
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

/* The environment of everything this starts: nothing of the caller's is passed on. */
function boardEnvironment(root, port) {
  const bin = path.join(directory, "bin");
  for (const name of FAILING_PROGRAMS) {
    const program = path.join(bin, name);
    writeFile(program, "#!/bin/sh\nexit 1\n");
    fs.chmodSync(program, 0o755);
  }
  return {
    PATH: [bin, "/usr/bin", "/bin"].join(path.delimiter),
    LANG: "C.UTF-8",
    HOME: path.join(root, "home"),
    SESSION_BOARD_STATE: path.join(root, "state"),
    SESSION_BOARD_PORT: String(port),
    SESSION_BOARD_RUNTIME_DIR: path.join(root, "run"),
    SESSION_BOARD_PROJECTS_DIR: path.join(root, "projects"),
    SESSION_BOARD_DEPLOY_OWNERS: DEPLOY_OWNER,
  };
}

/* ---------- a board ---------- */

/* Starts a board server holding the sessions of `BOARDS[name]`, their times counted back from
   `now`, and returns its address. */
async function startBoard(binary, name, now) {
  const root = path.join(directory, name);
  const port = await freePort();
  const env = boardEnvironment(root, port);
  for (const part of ["home", "state", "run", "projects"])
    fs.mkdirSync(path.join(root, part), { recursive: true, mode: 0o700 });
  const address = `http://127.0.0.1:${port}/`;

  const server = spawn(binary, ["serve"], {
    env,
    stdio: ["ignore", "ignore", "pipe"],
  });
  let log = "";
  server.stderr
    .setEncoding("utf8")
    .on("data", (text) => (log = (log + text).slice(-4000)));
  server.on("error", (error) => (log = error.message));
  stops.push(async () => {
    if (server.pid === undefined) return;
    server.kill("SIGTERM");
    const force = setTimeout(() => server.kill("SIGKILL"), 5000);
    await exited(server);
    clearTimeout(force);
  });
  await until("the board server", async () => {
    if (server.pid === undefined || server.exitCode !== null)
      throw new Error("the server has ended");
    return (await request(address, "health")).service === "session-board";
  }).catch((error) => {
    throw new Error(`${error.message}\n${log}`);
  });

  const sessions = BOARDS[name];
  const cli = (...args) => run(binary, args, { env, cwd: root });
  for (const [sid, session] of Object.entries(sessions))
    await seed({ sid, session, root, address, cli, now });
  if (name === "main")
    writeFile(boardFile(root, DAMAGED), '{"version": 1, "session": {');

  // Writes are stamped with the real time, and the tabs are ordered by it.
  Object.keys(sessions).forEach((sid, index) => {
    const file = boardFile(root, sid);
    const board = JSON.parse(fs.readFileSync(file, "utf8"));
    board.session.updatedAt = minutesBefore(now, index + 1);
    writeFile(file, JSON.stringify(board));
  });

  await until("the sessions' titles", async () => {
    const board = await request(address, "api/board");
    const titles = board.sessions.map((session) => session.displayedTitle);
    return Object.values(sessions).every((session) =>
      titles.includes(session.title),
    );
  });
  return address;
}

async function request(address, route, body) {
  const response = await fetch(address + route, {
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

function boardFile(root, sid) {
  return path.join(root, "state", "boards", `${sid}.json`);
}

function minutesBefore(now, minutes) {
  return new Date(now - minutes * 60000).toISOString();
}

/* Holds the session's lifeline for as long as this program runs, and returns the holder's pid. */
function holdLifeline(root, sid) {
  const file = path.join(root, "state", "lifelines", sid);
  writeFile(file, "");
  // `cat` ends, and the lock with it, when its input closes, however this program ends.
  const holder = spawn("flock", ["--exclusive", file, "cat"], {
    stdio: ["pipe", "ignore", "ignore"],
  });
  stops.push(async () => {
    holder.stdin.end();
    await exited(holder);
  });
  return holder.pid;
}

async function seed({ sid, session, root, address, cli, now }) {
  const link = {
    name: sid,
    programPid: session.ended ? process.pid : holdLifeline(root, sid),
    location: "host",
    cwd: "/srv/lending-library",
  };
  writeFile(
    boardFile(root, sid),
    JSON.stringify({
      version: 1,
      session: { archived: false, updatedAt: minutesBefore(now, 0) },
      items: {},
      deliveries: {},
      link,
    }),
  );
  writeFile(
    path.join(root, "projects", "library", `${sid}.jsonl`),
    `${JSON.stringify({ type: "custom-title", customTitle: session.title, sessionId: sid })}\n`,
  );

  for (const [id, item] of Object.entries(session.items ?? {}))
    await cli("item", "--session", sid, id, JSON.stringify(item));
  if (session.deployments) await seedDeployments(sid, session.deployments, cli);
  if (session.initiative) {
    const plan = writePlan(path.join(root, "plan"), session.initiative, now);
    await cli("initiative", plan, "--session", sid);
  }
  if (session.turn && !session.ended)
    await sendTurn(address, sid, session.turn, now);
}

async function seedDeployments(sid, deployments, cli) {
  await cli("deployment", "hub", "--session", sid);
  for (const { number, title, state, run: workflow } of deployments) {
    const repository = `https://github.com/${DEPLOY_OWNER}/lending-library`;
    const row = `deploy-lending-library-${number}`;
    await cli(
      "deployment",
      "add",
      "--session",
      sid,
      `${repository}/pull/${number}`,
      "--title",
      title,
    );
    await cli("deployment", "state", "--session", sid, row, state);
    if (workflow)
      await cli(
        "deployment",
        "run",
        "--session",
        sid,
        row,
        `${repository}/actions/runs/${workflow.number}`,
        workflow.state,
        "--label",
        workflow.label,
        "--stage",
        workflow.stage,
      );
  }
}

function writePlan(plan, { name, phases }, now) {
  const files = [path.join(plan, "PHASES.json")];
  const listed = phases.map(({ tasks, ...phase }, index) => {
    const id = index + 1;
    const dir = `phase-${id}`;
    fs.mkdirSync(path.join(plan, dir), { recursive: true });
    if (tasks) {
      const file = path.join(plan, dir, "TASKS.json");
      writeFile(file, JSON.stringify({ tasks }));
      files.push(file);
    }
    return { id, dir, blockedBy: [], upstreamGate: "none", ...phase };
  });
  writeFile(files[0], JSON.stringify({ initiative: name, phases: listed }));
  const changed = new Date(now - 3 * 60000);
  for (const file of files) fs.utimesSync(file, changed, changed);
  return plan;
}

async function sendTurn(address, sid, turn, now) {
  const send = async (event, minutes, fields) => {
    const { result } = await request(address, `api/sessions/${sid}/events`, {
      name: sid,
      event,
      at: minutesBefore(now, minutes),
      ...fields,
    });
    if (result !== "taken")
      throw new Error(`the ${event} event of ${sid} was ${result}`);
  };
  await send("UserPromptSubmit", turn.minutes + 1);
  if (turn.state === "stopped")
    await send("Stop", turn.minutes, { excerpt: turn.excerpt });
  else
    await send("PreToolUse", turn.minutes, {
      tool: "Read",
      description: turn.description,
    });
}

/* ---------- the browser ---------- */

/* Runs inside `playwright-cli run-code`, so it uses nothing but its arguments. */
async function takeInBrowser(page, job) {
  const context = await page
    .context()
    .browser()
    .newContext({
      viewport: job.viewport,
      deviceScaleFactor: job.phone ? 2 : 1,
      hasTouch: job.phone,
      isMobile: job.phone,
      colorScheme: job.theme,
      reducedMotion: "reduce",
      locale: "en-GB",
      timezoneId: "UTC",
    });
  try {
    const tab = await context.newPage();
    const errors = [];
    const isAt = (address) => (url) => url.pathname === `/${address}`;
    tab.on("pageerror", (error) => errors.push(error.message));
    await tab.clock.setFixedTime(job.now);
    if (job.page !== null)
      await tab.route(
        (url) => url.pathname === "/",
        (route) =>
          route.fulfill({
            contentType: "text/html; charset=utf-8",
            body: job.page,
          }),
      );
    // Terminal output goes in binary frames, and `run-code` has no `Buffer` global.
    const { constructor: Buffer } = await tab.screenshot();
    await tab.routeWebSocket(/\/api\/(sessions|start)\/[^/]+\/terminal$/, (socket) => {
      const size = (cols, rows) =>
        socket.send(JSON.stringify({ type: "size", cols, rows }));
      socket.send(JSON.stringify({ type: "reset" }));
      size(80, 24);
      socket.send(JSON.stringify({ type: "responder", responder: true }));
      socket.send(Buffer.from(job.terminal.output, "utf8"));
      // The session takes the size the page has room for.
      socket.onMessage((message) => {
        if (typeof message !== "string") return;
        const { type, cols, rows } = JSON.parse(message);
        if (type === "fit") size(cols, rows);
      });
    });
    const { added, answers = {}, silent = [] } = job.scene;
    if (added)
      await tab.route(isAt("api/board"), async (route) => {
        const response = await route.fetch();
        const board = await response.json();
        board.starting.push(...(added.starting || []));
        for (const session of board.sessions) {
          const { items = {}, ...fields } = added.sessions?.[session.id] || {};
          Object.assign(session, fields);
          for (const item of session.items) Object.assign(item, items[item.id]);
        }
        await route.fulfill({ response, json: board });
      });
    for (const [address, byMethod] of Object.entries(answers))
      await tab.route(isAt(address), (route) => {
        const answer = byMethod[route.request().method()];
        return route.fulfill({
          status: answer.status || 200,
          contentType: answer.type || "application/json",
          body: answer.type ? answer.body : JSON.stringify(answer.body),
        });
      });
    for (const address of silent) await tab.route(isAt(address), () => {});
    await tab.goto(job.url);

    const settle = async () => {
      if (!silent.length) await tab.waitForLoadState("networkidle");
      await tab.evaluate(() => document.fonts.ready.then(() => true));
      await tab.waitForTimeout(400);
    };
    const find = async (selector) => {
      const found = tab.locator(selector).first();
      try {
        await found.waitFor({ state: "visible", timeout: 5000 });
      } catch {
        throw new Error(`no control ${selector} is shown`);
      }
      return found;
    };

    await find(job.scene.ready);
    await settle();
    for (const step of job.scene.steps || []) {
      if (step.click) {
        if (!step.ifShown || (await tab.locator(step.click).isVisible()))
          await (await find(step.click)).click();
      } else if (step.fill) {
        await (await find(step.fill)).fill(step.text);
      } else if (step.lose) {
        await tab.route(isAt("api/board"), (route) => route.abort());
        await find("#note:not(:empty)");
      } else if (step.openFinished) {
        await find("#app summary");
        for (const summary of await tab
          .locator("#app details:not([open]) > summary")
          .all())
          await summary.click();
      } else if (step.unfold) {
        const folds = "#app button:is(.view-fold, .fold)";
        const folded = tab.locator(`${folds}[aria-expanded="false"]`);
        await find(folds);
        // Unfolding one row can bring further folded rows, some only after the server's answer.
        for (let left = 100; left && (await folded.count()); left -= 1) {
          await folded.first().click();
          await settle();
        }
      }
      await settle();
    }
    // What was pressed last is not drawn as hovered or focused.
    await tab.mouse.move(0, 0);
    // Scrolled to the top, so that what sticks to the window stays in its place in the picture.
    // The column that scrolls by itself is not shown in full, so its end can be asked for.
    await tab.evaluate((atEnd) => {
      document.activeElement?.blur();
      window.scrollTo(0, 0);
      const column = document.getElementById("main-scroll");
      column?.scrollTo(0, atEnd ? column.scrollHeight : 0);
    }, !!job.scene.atEnd);
    // Whether the page has been told of the window's size by now is a matter of timing on a phone.
    await tab.evaluate(() => {
      window.visualViewport.dispatchEvent(new Event("resize"));
    });
    await settle();

    const styles = job.styles
      ? await tab.evaluate(() => {
          const known = new Map();
          const elements = [];
          const indexOf = (style) => {
            const text = Array.from(
              style,
              (name) => `${name}: ${style.getPropertyValue(name)}`,
            )
              .sort()
              .join("\n");
            if (!known.has(text)) known.set(text, known.size);
            return known.get(text);
          };
          const visit = (element, place) => {
            elements.push([place, indexOf(getComputedStyle(element))]);
            for (const pseudo of [
              "::before",
              "::after",
              "::placeholder",
              "::marker",
            ]) {
              const style = getComputedStyle(element, pseudo);
              if (
                pseudo === "::placeholder"
                  ? element.hasAttribute("placeholder")
                  : pseudo === "::marker"
                    ? element.matches("li, summary")
                    : style.content !== "none"
              )
                elements.push([place + pseudo, indexOf(style)]);
            }
            const seen = {};
            for (const child of element.children) {
              // How the page brings its styles and scripts is no part of its look.
              if (["HEAD", "LINK", "SCRIPT", "STYLE"].includes(child.tagName))
                continue;
              const tag = child.tagName.toLowerCase();
              seen[tag] = (seen[tag] || 0) + 1;
              const id = child.id ? `#${child.id}` : "";
              visit(child, `${place} > ${tag}${id}:${seen[tag]}`);
            }
          };
          visit(document.documentElement, "html");
          return {
            elements,
            styles: Array.from(known.keys(), (text) => text.split("\n")),
          };
        })
      : null;
    await tab.screenshot({
      path: job.picture,
      fullPage: !job.scene.window,
      animations: "disabled",
    });
    if (errors.length) throw new Error(`the page failed: ${errors.join("; ")}`);
    return { styles };
  } finally {
    await context.close();
  }
}

function findProgram(name) {
  const found = (process.env.PATH ?? "")
    .split(path.delimiter)
    .map((entry) => path.resolve(entry, name))
    .find((file) => {
      try {
        fs.accessSync(file, fs.constants.X_OK);
        return fs.statSync(file).isFile();
      } catch {
        return false;
      }
    });
  if (!found)
    throw new Error(
      `${name} is not on PATH; it drives the browser that takes the pictures`,
    );
  return found;
}

/* A browser of its own, in a session and a home of its own. */
async function openBrowser() {
  const program = findProgram("playwright-cli");
  const root = path.join(directory, "browser");
  for (const part of ["home", "tmp", "sessions"])
    fs.mkdirSync(path.join(root, part), { recursive: true });
  const env = {
    // Its first line asks `env` for `node`, which has to be the one running this.
    PATH: [path.dirname(process.execPath), "/usr/bin", "/bin"].join(
      path.delimiter,
    ),
    LANG: "C.UTF-8",
    HOME: path.join(root, "home"),
    TMPDIR: path.join(root, "tmp"),
    PLAYWRIGHT_DAEMON_SESSION_DIR: path.join(root, "sessions"),
  };
  const cli = (...args) =>
    run(program, [`-s=${BROWSER_SESSION}`, ...args], { env, cwd: root });
  stops.push(() => cli("close"));
  // Without these, Chrome does not lay out and draw the same page the same way every time.
  const config = path.join(root, "config.json");
  const args = [
    "--disable-font-subpixel-positioning",
    "--disable-partial-raster",
    "--num-raster-threads=1",
  ];
  writeFile(config, JSON.stringify({ browser: { launchOptions: { args } } }));
  await cli("open", "--browser=chrome", `--config=${config}`);

  return async function take(job) {
    const file = path.join(root, "job.js");
    writeFile(
      file,
      `async page => (${takeInBrowser})(page, ${JSON.stringify(job)})`,
    );
    const reply = await cli("--raw", "run-code", `--filename=${file}`);
    try {
      return JSON.parse(reply);
    } catch {
      // A failure is reported in place of the result, with a status of success.
      throw new Error(reply.trim());
    }
  };
}

/* ---------- the run ---------- */

function parseOptions() {
  const { values } = parseArgs({
    options: {
      binary: { type: "string" },
      out: { type: "string" },
      scene: { type: "string", multiple: true },
      size: { type: "string", multiple: true },
      theme: { type: "string" },
      phone: { type: "boolean", default: false },
      page: { type: "string" },
      styles: { type: "boolean", default: false },
      serve: { type: "boolean", default: false },
      help: { type: "boolean", default: false },
    },
  });
  if (values.help) return { help: true };

  const scenes = (values.scene ?? SCENES.map((scene) => scene.name)).map(
    (name) => {
      const scene = SCENES.find((candidate) => candidate.name === name);
      if (!scene)
        throw new Error(
          `no scene ${name}; the scenes are ${SCENES.map((known) => known.name).join(", ")}`,
        );
      return scene;
    },
  );
  const sizes = (values.size ?? [values.phone ? "390x844" : "1400x900"]).map(
    (size) => {
      const parts = /^([1-9]\d*)x([1-9]\d*)$/.exec(size);
      if (!parts) throw new Error(`a size is <W>x<H>, not ${size}`);
      return { width: Number(parts[1]), height: Number(parts[2]) };
    },
  );
  if (values.theme && !["light", "dark"].includes(values.theme))
    throw new Error(`a theme is light or dark, not ${values.theme}`);
  if (!values.serve && !values.out)
    throw new Error("give --out <directory> or --serve");

  return {
    ...values,
    binary: path.resolve(
      values.binary ?? path.join(REPOSITORY, "target/debug/session-board"),
    ),
    scenes,
    sizes,
    themes: values.theme ? [values.theme] : ["light", "dark"],
    page:
      values.page === undefined ? null : fs.readFileSync(values.page, "utf8"),
  };
}

async function serve(options, now) {
  const scene = options.scene ? options.scenes[0] : SCENES[0];
  const address = await startBoard(options.binary, scene.board, now);
  console.log(`${address}#${scene.hash}`);
  console.log("Press Ctrl+C to stop.");
  // The signal handlers end the program; the timer keeps it running until then.
  await new Promise(() => setInterval(() => {}, 60000));
}

async function takePictures(options, now) {
  const out = path.resolve(options.out);
  fs.mkdirSync(out, { recursive: true });
  const take = await openBrowser();
  const boards = new Map();
  let failed = 0;
  for (const scene of options.scenes) {
    if (!boards.has(scene.board))
      boards.set(
        scene.board,
        await startBoard(options.binary, scene.board, now),
      );
    for (const viewport of options.sizes)
      for (const theme of options.themes) {
        const size = `${viewport.width}x${viewport.height}${options.phone ? "-phone" : ""}`;
        const name = `${scene.name}-${size}-${theme}`;
        try {
          const { styles } = await take({
            url: `${boards.get(scene.board)}#${scene.hash}`,
            scene,
            viewport,
            theme,
            phone: options.phone,
            page: options.page,
            styles: options.styles,
            terminal: TERMINAL,
            now,
            picture: path.join(out, `${name}.png`),
          });
          if (styles)
            writeFile(
              path.join(out, `${name}.styles.json`),
              JSON.stringify(styles),
            );
          console.log(name);
        } catch (error) {
          failed += 1;
          console.error(`${name}: ${error.message}`);
        }
      }
  }
  if (failed) throw new Error(`${failed} pictures were not taken`);
}

async function main() {
  const options = parseOptions();
  if (options.help) return console.log(USAGE);
  fs.accessSync(options.binary, fs.constants.X_OK);

  for (const [signal, status] of [
    ["SIGINT", 130],
    ["SIGTERM", 143],
    ["SIGHUP", 129],
  ])
    process.on(signal, () => cleanUp().finally(() => process.exit(status)));
  directory = fs.mkdtempSync(path.join(os.tmpdir(), "page-pictures-"));
  // Times on the page are relative, so with the browser's clock stopped here every run shows the
  // same ones.
  const now = Date.now();
  try {
    await (options.serve ? serve(options, now) : takePictures(options, now));
  } finally {
    await cleanUp();
  }
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
