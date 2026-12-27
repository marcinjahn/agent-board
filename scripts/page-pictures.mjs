#!/usr/bin/env node
// Starts a throwaway board with made-up sessions and takes pictures of the page, with the Playwright
// package and the browser of the page's own tests in `web/`. `--serve` needs neither. Everything the
// board and the browser write goes into a temporary directory that is removed at the end.

import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import {
  DEPLOY_OWNER,
  startBoard,
  ThrowawayRun,
  writeFile,
} from "./lib/throwaway-board.mjs";

const REPOSITORY = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);
const WEB = path.join(REPOSITORY, "web");

const USAGE = `usage: node scripts/page-pictures.mjs --out <directory> [options]
       node scripts/page-pictures.mjs --serve [--scene <name>] [--binary <path>]

  --binary <path>       the board binary (default target/debug/agent-board)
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

const report = {
  kind: "report",
  title: "What the renewal form will ask of a member",
  body: [
    "The form asks for the **member number** and nothing else; the loans come with it.",
    "",
    "- A book that another member has reserved is not offered for renewal.",
    "- A loan can be renewed twice.",
    "",
    "| Loan | Renewable until |",
    "| --- | --- |",
    "| Books | the due date |",
    "| Films | two days before it |",
  ].join("\n"),
  order: 8,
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

/* A recorded time of a plan, whole days, hours and minutes before the pictures are taken. */
function ago({ days = 0, hours = 0, minutes = 0 }) {
  return new Date(
    Date.now() - ((days * 24 + hours) * 60 + minutes) * 60000,
  ).toISOString();
}

/* One phase for each thing a phase's row can say that needs no answer from GitHub. Some of them, as
   in a plan that was begun before times were recorded, have no times and no description. */
const PHASES = [
  {
    title: "Member records",
    status: "completed",
    startedAt: ago({ days: 4, hours: 6 }),
    completedAt: ago({ days: 3, hours: 2 }),
    description:
      "Every member's record is in the catalogue, with the address and the card number.",
    tasks: [
      task(1, "Import", "completed", {
        startedAt: ago({ days: 4, hours: 5 }),
        completedAt: ago({ days: 4, hours: 3, minutes: 40 }),
      }),
    ],
  },
  {
    title: "Printed catalogue",
    status: "completed",
    startedAt: ago({ hours: 9, minutes: 10 }),
    completedAt: ago({ hours: 7, minutes: 50 }),
  },
  {
    title: "Loan history",
    status: "completed",
    tasks: [task(1, "Import", "completed"), task(2, "Check totals", "pending")],
  },
  {
    title: "Card index",
    status: "in_progress",
    startedAt: ago({ hours: 5, minutes: 5 }),
    description:
      "The catalogue finds what so far only the card index knows. The notes in the margins can " +
      "be read beside each record, and the cards that nobody can read are listed for the volunteers.",
    tasks: [
      task(1, "Scan the cards", "completed", {
        startedAt: ago({ hours: 5 }),
        completedAt: ago({ hours: 3, minutes: 10 }),
        description: "A picture of every card, sorted by drawer.",
      }),
      task(2, LONG_TITLE, "in_progress", {
        startedAt: ago({ minutes: 12 }),
        description:
          "The records are moved drawer by drawer, so that the card index can be used until the " +
          "last one is done.",
      }),
      task(3, "Review the import", "pending", {
        type: "verification",
        blockedBy: [1, 2],
      }),
    ],
  },
  {
    id: 45,
    title: "Shelf labels",
    status: "in_progress",
    startedAt: ago({ days: 2 }),
    tasks: [
      task(1, "Choose the label size", "pending", {
        type: "user",
        model: undefined,
      }),
    ],
  },
  {
    id: 126,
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
    id: 74,
    title: "Public search",
    status: "pending",
    blockedBy: [4],
    upstreamGate: "merged",
    description: "Anyone can search the catalogue without a member card.",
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

/* A start of a real session is what gives one a notice about its window. */
const START_NOTICE = {
  windowNotice:
    "This session's window opened on workspace 3 of DP-1, not on a new workspace; it was left there",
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

const BOARDS = {
  main: {
    loans: {
      title: "Lending desk: renewals",
      turn: { state: "stopped", minutes: 4 },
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
      turn: { state: "stopped", minutes: 25 },
      deployments: DEPLOYMENTS,
    },
    reminders: {
      title: "Reminder e-mails",
      turn: { state: "stopped", minutes: 7 },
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
      turn: { state: "stopped", minutes: 6 },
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
  working: {
    loans: {
      title: "Lending desk: renewals",
      turn: {
        state: "working",
        minutes: 2,
        description: "Writing the renewal form",
      },
      items: { "loan-period": decision, "renewal-notes": report },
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
  {
    name: "working-waiting",
    board: "working",
    hash: "loans",
    ready: "#session h1",
  },
  {
    name: "start-notice",
    board: "main",
    hash: "newsletter",
    ready: ".window-notice",
    added: { sessions: { newsletter: START_NOTICE } },
  },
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
    window: true,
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
    window: true,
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
    window: true,
  },
  {
    name: "phone-panel",
    board: "main",
    hash: "loans",
    ready: "#session h1",
    answers: ADDRESS_ANSWERS,
    // A phone has nothing to scan the code with, so only a desk's picture has the panel.
    steps: [{ click: ".open-on-phone", ifShown: true }],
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

/* Starts the made-up board `name`, its times counted back from `now`, and returns its address. */
async function startMadeUpBoard(run, binary, name, now) {
  const board = await startBoard(run, { binary, name });
  await board.addSessions(BOARDS[name], now);
  if (name === "main") board.addDamagedSession(DAMAGED);
  return board.address;
}

/* ---------- the browser ---------- */

/* Takes the picture `job` describes and returns the computed styles it asks for. */
async function takePicture(browser, job) {
  const context = await browser.newContext({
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
    await tab.routeWebSocket(/\/api\/(sessions|start)\/[^/]+\/terminal$/, (socket) => {
      const size = (cols, rows) =>
        socket.send(JSON.stringify({ type: "size", cols, rows }));
      socket.send(JSON.stringify({ type: "reset" }));
      size(80, 24);
      socket.send(JSON.stringify({ type: "responder", responder: true }));
      // Terminal output goes in binary frames.
      socket.send(Buffer.from(TERMINAL.output, "utf8"));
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
        const folds = "#app button:is(.view-fold, .fold, .group-head)";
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

function loadPlaywright() {
  try {
    return createRequire(path.join(WEB, "package.json"))("@playwright/test");
  } catch (error) {
    if (error.code !== "MODULE_NOT_FOUND") throw error;
    throw new Error(
      `The Playwright package is not installed: run "npm ci --ignore-scripts" in ${WEB}.`,
    );
  }
}

/* A browser with a home of its own, which ends with `run`. */
async function openBrowser(run) {
  const { chromium } = loadPlaywright();
  const home = path.join(run.directory, "browser", "home");
  const temporary = path.join(run.directory, "browser", "tmp");
  for (const directory of [home, temporary])
    fs.mkdirSync(directory, { recursive: true });
  // Playwright keeps the browser's profile there, and an interrupted run ends before it is removed.
  process.env.TMPDIR = temporary;
  const browser = await chromium
    .launch({
      // Without these, the browser does not lay out and draw the same page the same way every time.
      args: [
        "--disable-font-subpixel-positioning",
        "--disable-partial-raster",
        "--num-raster-threads=1",
      ],
      env: {
        PATH: "/usr/bin:/bin",
        LANG: "C.UTF-8",
        HOME: home,
        TMPDIR: temporary,
      },
      // The handlers of `main` close it, and Playwright's own would end the program before them.
      handleSIGINT: false,
      handleSIGTERM: false,
      handleSIGHUP: false,
    })
    .catch((error) => {
      if (!error.message.includes("Executable doesn't exist")) throw error;
      throw new Error(
        `Playwright's browser is not installed: run "npx playwright install --only-shell chromium" in ${WEB}.`,
      );
    });
  run.onEnd(() => browser.close());
  return browser;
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
      values.binary ?? path.join(REPOSITORY, "target/debug/agent-board"),
    ),
    scenes,
    sizes,
    themes: values.theme ? [values.theme] : ["light", "dark"],
    page:
      values.page === undefined ? null : fs.readFileSync(values.page, "utf8"),
  };
}

async function serve(run, options, now) {
  const scene = options.scene ? options.scenes[0] : SCENES[0];
  const address = await startMadeUpBoard(
    run,
    options.binary,
    scene.board,
    now,
  );
  console.log(`${address}#${scene.hash}`);
  console.log("Press Ctrl+C to stop.");
  // The signal handlers end the program; the timer keeps it running until then.
  await new Promise(() => setInterval(() => {}, 60000));
}

async function takePictures(run, options, now) {
  const out = path.resolve(options.out);
  fs.mkdirSync(out, { recursive: true });
  const browser = await openBrowser(run);
  const boards = new Map();
  let failed = 0;
  for (const scene of options.scenes) {
    if (!boards.has(scene.board))
      boards.set(
        scene.board,
        await startMadeUpBoard(run, options.binary, scene.board, now),
      );
    for (const viewport of options.sizes)
      for (const theme of options.themes) {
        const size = `${viewport.width}x${viewport.height}${options.phone ? "-phone" : ""}`;
        const name = `${scene.name}-${size}-${theme}`;
        try {
          const { styles } = await takePicture(browser, {
            url: `${boards.get(scene.board)}#${scene.hash}`,
            scene,
            viewport,
            theme,
            phone: options.phone,
            page: options.page,
            styles: options.styles,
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
          if (!browser.isConnected()) throw new Error("the browser has ended");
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

  const run = new ThrowawayRun("page-pictures");
  for (const [signal, status] of [
    ["SIGINT", 130],
    ["SIGTERM", 143],
    ["SIGHUP", 129],
  ])
    process.on(signal, () => run.end().finally(() => process.exit(status)));
  // Times on the page are relative, so with the browser's clock stopped here every run shows the
  // same ones.
  const now = Date.now();
  try {
    await (options.serve
      ? serve(run, options, now)
      : takePictures(run, options, now));
  } finally {
    await run.end();
  }
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
