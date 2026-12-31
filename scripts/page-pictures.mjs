#!/usr/bin/env node
// Starts a throwaway board with made-up sessions and takes pictures of the page, with the Playwright
// package and the browser of the page's own tests in `web/`. `--serve` needs neither. Everything the
// board and the browser write goes into a temporary directory that is removed at the end.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { PhoneKeyboard } from "../web/tests/browser/phone-keyboard.ts";
import {
  checkSuiteFont,
  writeFontConfiguration,
} from "../web/tests/browser/support/suite-font.ts";
import { openBrowser, routeTerminals } from "./lib/browser.mjs";
import { decision, MANY_BOARD, MANY_SHOWN } from "./lib/many-board.mjs";
import {
  DEPLOY_OWNER,
  endAtSignals,
  startBoard,
  ThrowawayRun,
  writeFile,
} from "./lib/throwaway-board.mjs";
import {
  fullAccounts,
  leastUsedActive,
  machineOf,
  MEASURING_MACHINE,
  NO_READING,
  OLD_READING,
  ONE_ACTIVE,
  SIGN_IN_NEEDED,
  TINTED,
  TWO_ACCOUNTS,
  TWO_ACTIVE,
} from "./lib/usage-answers.mjs";

const REPOSITORY = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

const USAGE = `usage: node scripts/page-pictures.mjs --out <directory> [options]
       node scripts/page-pictures.mjs --readme [--binary <path>]
       node scripts/page-pictures.mjs --serve [--scene <name>] [--binary <path>]

  --binary <path>       the board binary (default target/debug/agent-board)
  --out <directory>     where the pictures go
  --readme              take the pictures that README.md shows, into docs/images/
  --scene <name>        a scene to take, repeatable (default all); among them are the places and
                        the sessions list with every kind of row, the menus, the states of the
                        sheets, the bar of places when solid, a phone's keyboard, and the message
                        button and its box, with stills of the box's motion (a file for each time)
  --size <W>x<H>        a window size, repeatable (default 1400x900, with --phone 390x844)
  --theme light|dark    one theme (default both)
  --corners soft|square how corners are (default soft)
  --phone              a coarse pointer, touch and device scale 2
  --font <name>         draw in this font, "DejaVu Sans" or "Noto Sans", as the browser suite does
                        with BROWSER_SUITE_FONT (default the machine's fonts)
  --page <file>         what the browser gets for / instead of the served page
  --styles              write the computed styles of every element beside each picture
  --serve               start the board, print its address and wait until interrupted`;

/* ---------- the made-up sessions ---------- */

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

/* A plan of whose phases the server says long sentences, the first of them also in the header. */
const LONG_SENTENCE_PHASES = [
  {
    title: "Card index",
    status: "in_progress",
    startedAt: ago({ hours: 3 }),
    now: {
      text: "waits for the bookbinder: the cards of drawers 7 to 12 come back on Thursday",
      since: ago({ hours: 1 }),
    },
    tasks: [
      task(1, "Scan the first drawers", "completed", {
        startedAt: ago({ hours: 3 }),
        completedAt: ago({ hours: 1, minutes: 40 }),
      }),
      task(2, "Scan the last drawers", "pending"),
      task(3, "Move the records", "pending"),
      task(4, "List the unreadable cards", "pending"),
      task(5, "Check the totals", "pending", { blockedBy: [2, 3, 4] }),
    ],
  },
  {
    title: "Shelf labels",
    status: "in_progress",
    blockedBy: [1, 4],
    tasks: [task(1, "Print the labels", "pending")],
  },
  {
    title: "Loan history",
    status: "completed",
    tasks: [
      task(1, "Import", "completed"),
      task(2, "Check the totals", "pending"),
      task(3, "Remove the duplicates", "pending"),
    ],
  },
  {
    title: "Overdue report",
    status: "in_progress",
    tasks: [
      task(1, "Write the report for the lending desk", "completed", {
        startedAt: ago({ hours: 2 }),
        completedAt: ago({ hours: 1, minutes: 5 }),
      }),
    ],
  },
  {
    title: "Public search",
    status: "pending",
    blockedBy: [1, 2, 4],
    upstreamGate: "merged",
    splitStartedAt: ago({ days: 2 }),
  },
];

/* ---------- the work done for a task and a phase, as answered ---------- */

/* The plan of the session whose sheets are pictured, its times counted back from the call. */
const workPhases = () => [
  {
    title: "Card index",
    status: "in_progress",
    startedAt: ago({ hours: 3 }),
    tasks: [
      task(1, "Scan the drawers", "completed", {
        startedAt: ago({ hours: 3 }),
        completedAt: ago({ hours: 1, minutes: 40 }),
        description:
          "A picture of every card, front and back, named by its drawer and its place there.",
        result:
          "Every drawer is scanned. Of the 1,204 cards, 17 cannot be read and are listed for the volunteers.",
      }),
      task(2, "Move the records", "in_progress", {
        startedAt: ago({ minutes: 42 }),
        description:
          "Each card becomes a record of the catalogue. A card that cannot be read is left out and counted.",
      }),
      task(3, "Check the totals", "pending"),
    ],
  },
];

const WORK_PHASES = workPhases();

/* What the hooks of that session say of the agent that does its second task. */
const MOVER = "a1b2c3d4e5f600718";
const MOVER_WORKSPACE =
  "/srv/.jj-workspaces/lending-library/card-index-phase-1-task-2";

const editing = (path) => ({
  tool: "Edit",
  file: { inWorkspace: { directory: MOVER_WORKSPACE, path } },
  workspaces: [{ directory: MOVER_WORKSPACE, how: "edited" }],
});

const running = (description, text) => ({
  tool: "Bash",
  description,
  command: { text },
});

/* The events of one call that began `minutes` ago: its start, its own end `end`, and the batch that
   ends with it. */
function callEvents(callId, minutes, call, end, agentId = MOVER) {
  const { tool } = call;
  const of = { agentId, callId };
  return [
    { event: "PreToolUse", minutes, ...of, ...call },
    { minutes: minutes - 0.2, ...of, tool, durationMs: 12000, ...end },
    {
      event: "PostToolBatch",
      minutes: minutes - 0.3,
      agentId,
      batch: [{ ...call, callId, failed: end.event === "PostToolUseFailure" }],
    },
  ];
}

const DONE = { event: "PostToolUse" };

/* A call of the agent that began `minutes` ago and has not ended. */
const stillRunning = (callId, minutes, description, text) => ({
  event: "PreToolUse",
  minutes,
  agentId: MOVER,
  callId,
  ...running(description, text),
});

/* The events of an agent launched `minutes` ago, up to its entering its task's workspace. */
function agentInWorkspace(agentId, directory, minutes, description) {
  const callId = `launch-${agentId}`;
  return [
    {
      event: "PreToolUse",
      minutes: minutes + 0.1,
      callId,
      tool: "Agent",
      description,
    },
    { event: "SubagentStart", minutes, agentId },
    {
      event: "PostToolUse",
      minutes: minutes - 0.1,
      callId,
      tool: "Agent",
      launched: { agentId, status: "async_launched" },
    },
    ...callEvents(
      `enter-${agentId}`,
      minutes - 1,
      {
        ...running("Enter the workspace", "workspace.sh enter"),
        workspaces: [{ directory, how: "entered" }],
      },
      { ...DONE, entered: true },
      agentId,
    ),
  ];
}

const MOVER_EVENTS = [
  ...agentInWorkspace(MOVER, MOVER_WORKSPACE, 41, "Move the records"),
  ...callEvents("read-1", 36, { tool: "Read" }, DONE),
  ...callEvents("read-2", 35, { tool: "Read" }, DONE),
  ...callEvents("edit-1", 31, editing("src/cards.py"), DONE),
  ...callEvents("types", 22, running("Check the types", "python -m mypy src"), {
    event: "PostToolUseFailure",
  }),
  ...callEvents("edit-2", 12, editing("tests/test_cards.py"), DONE),
  /* The post of its own end was lost, so its batch alone says that it is over. */
  ...callEvents(
    "count",
    8,
    running("Count the cards of drawer 3", "cards count --drawer 3"),
    DONE,
  ).filter(({ event }) => event !== "PostToolUse"),
  stillRunning("tests", 3, "Run the tests", "python -m pytest"),
];

/* Its one call is described at a length that takes a task's row two lines. */
const LONG_CALL_EVENTS = [
  ...agentInWorkspace(MOVER, MOVER_WORKSPACE, 41, "Move the records"),
  stillRunning(
    "importer-tests",
    6,
    "Run the tests of the importer against every drawer of the card index, with the margin notes " +
      "and the unreadable cards, and count the records of each one",
    "python -m pytest --every-drawer",
  ),
];

/* A phase with a task for each thing its row can say of its time: the finished ones ran minutes,
   hours, or for a time that was not recorded. The sixth is the one `DURATION_EVENTS` tell of. */
const durationPhases = () => [
  {
    title: "Card index",
    status: "in_progress",
    startedAt: ago({ hours: 8 }),
    tasks: [
      task(1, "Scan the drawers", "completed", {
        startedAt: ago({ hours: 2, minutes: 14 }),
        completedAt: ago({ hours: 2 }),
        model: "sonnet",
      }),
      task(2, "Match the card numbers", "completed", {
        startedAt: ago({ hours: 4, minutes: 5 }),
        completedAt: ago({ hours: 3 }),
      }),
      task(
        3,
        "Read the margin notes of every drawer again and add them to their records",
        "completed",
        {
          startedAt: ago({ hours: 6, minutes: 35 }),
          completedAt: ago({ hours: 5, minutes: 30 }),
          type: "verification",
          model: "sonnet",
          review: { outcome: "approved", decision: "accepted" },
        },
      ),
      task(4, "List the unreadable cards", "completed", {
        completedAt: ago({ hours: 1 }),
      }),
      task(5, "Sort the loose cards", "completed"),
      task(6, "Move the records", "in_progress", {
        startedAt: ago({ minutes: 42 }),
      }),
      task(7, "Check the totals", "pending", { blockedBy: [6] }),
    ],
  },
];

const DURATION_EVENTS = [
  ...agentInWorkspace(
    MOVER,
    "/srv/.jj-workspaces/lending-library/card-index-phase-1-task-6",
    41,
    "Move the records",
  ),
  stillRunning("tests", 3, "Run the tests", "python -m pytest"),
];

function line(minutes, kind, text, more = {}) {
  return { kind, at: ago({ minutes }), text, marks: [], ...more };
}

function timeline(more) {
  return {
    stamp: "made-up",
    reports: true,
    setting: "full",
    tied: true,
    now: null,
    lastEventAt: ago({ minutes: 1 }),
    waitsOn: null,
    calls: { edits: 0, commands: 0, readsAndSearches: 0, others: 0 },
    launches: 0,
    agents: { helpers: 0, sum: 0, atLeast: [], taskAgents: 1 },
    lines: [],
    callsNotKept: 0,
    earlier: null,
    ...more,
  };
}

const WORK_DONE = {
  calls: { edits: 3, commands: 2, readsAndSearches: 4, others: 0 },
  agents: { helpers: 0, sum: 1, atLeast: [], taskAgents: 1 },
};

const TIMELINE_IN_WORK = timeline({
  ...WORK_DONE,
  waitsOn: {
    kind: "permission",
    since: ago({ minutes: 3 }),
    tool: "Bash",
    description: "Count the cards of drawer 3",
  },
  lines: [
    line(40, "reads", "read 4 files", { count: 4 }),
    line(31, "edit", "edited a file", { file: "src/cards.py", count: 2 }),
    line(22, "command", "Check the types", {
      command: { text: "python -m mypy src" },
      durationMs: 9000,
      marks: ["failed"],
    }),
    line(12, "edit", "edited a file", { file: "tests/test_cards.py" }),
    line(2, "command", "Run the tests", {
      command: { text: "python -m pytest" },
      marks: ["running"],
    }),
  ],
});

const TIMELINE_LONG = timeline({
  calls: { edits: 0, commands: 10, readsAndSearches: 50, others: 0 },
  lines: Array.from({ length: 60 }, (_, index) =>
    index % 6 === 1
      ? line(60 - index, "command", `Count drawer ${index}`, {
          command: {
            text: [
              `cards count --drawer ${index} \\`,
              "  --with-margin-notes \\",
              "  --list-unreadable",
            ].join("\n"),
          },
          durationMs: 4000,
        })
      : line(60 - index, "reads", `read card ${index + 1} of the index`),
  ),
});

/* Helpers of helpers, which show as lines and in the count. */
const TIMELINE_HELPERS = timeline({
  calls: { edits: 0, commands: 0, readsAndSearches: 6, others: 0 },
  launches: 3,
  agents: {
    helpers: 3,
    sum: 4,
    atLeast: ["startNotSeen"],
    taskAgents: 1,
  },
  lines: [
    line(20, "launch", "Scan the drawers one by one", { agent: "a" }),
    line(19, "helper", "Scan the drawers one by one", { agent: "b" }),
    line(18, "launch", "Read the margin notes", { agent: "b" }),
    line(17, "helper", "", { agent: "c" }),
    line(14, "launch", "Compare the card numbers", { agent: "c" }),
    line(13, "helper", "", { agent: "d", launchedBy: "c" }),
    line(9, "reads", "read 6 files", { agent: "d", count: 6 }),
  ],
});

const TIMELINE_FINISHED = timeline({
  ...WORK_DONE,
  lastEventAt: ago({ hours: 1, minutes: 40 }),
  lines: [
    line(170, "reads", "read 4 files", { count: 4 }),
    line(130, "edit", "edited a file", { file: "src/cards.py" }),
    line(101, "command", "Run the tests", {
      command: { text: "python -m pytest" },
      durationMs: 41000,
    }),
  ],
});

const TIMELINE_OFF = timeline({
  ...WORK_DONE,
  setting: "off",
  lines: [
    line(31, "edit", "edited a file"),
    line(22, "command", "used Bash", { durationMs: 9000 }),
  ],
});

const COMMIT_URL = `https://github.com/${DEPLOY_OWNER}/lending-library/commit/${"5c1e07ab".repeat(5)}`;

const CARDS_FILE = {
  path: "src/cards.py",
  change: "modified",
  added: 3,
  removed: 1,
  diff: {
    state: "shown",
    text: [
      "@@ -1,3 +1,5 @@",
      " def move(card):",
      "-    return card.text",
      "+    if card.unreadable:",
      "+        return None",
      "+    return card.text.strip()",
      " ",
      "",
    ].join("\n"),
  },
};

const CHANGED_FILES = [
  CARDS_FILE,
  {
    path: "docs/drawers.md",
    oldPath: "docs/boxes.md",
    change: "renamed",
    added: 0,
    removed: 0,
    diff: { state: "shown", text: "" },
  },
  {
    path: "scans/card-0007.png",
    change: "modified",
    diff: { state: "binary", before: 18211, after: 20480 },
  },
  {
    path: "data/card-index.csv",
    change: "added",
    added: 48000,
    removed: 0,
    diff: { state: "tooLarge" },
  },
  {
    path: ".env",
    change: "modified",
    added: 1,
    removed: 1,
    diff: { state: "notShown", reason: "denied" },
  },
];

const CHANGED_SUM = { files: 5, added: 48004, removed: 2, uncounted: 1 };

const IMPORTS_FILE = {
  path: "src/imports.py",
  change: "modified",
  added: 2,
  removed: 2,
  diff: { state: "onRequest" },
};

const TASK_CHANGES = {
  changes: {
    files: CHANGED_FILES,
    moreFiles: 0,
    sum: CHANGED_SUM,
    from: "commit",
    subject: "Move the first drawers",
    url: COMMIT_URL,
  },
};

const PHASE_CHANGES = {
  changes: {
    files: [...CHANGED_FILES, IMPORTS_FILE],
    moreFiles: 0,
    sum: { files: 6, added: 48006, removed: 4, uncounted: 1 },
    endsAt: "Tidy the imports",
    tasks: [
      {
        task: "1",
        subject: "Move the first drawers",
        url: COMMIT_URL,
        files: CHANGED_FILES,
        moreFiles: 0,
        sum: CHANGED_SUM,
      },
      {
        subject: "Tidy the imports",
        files: [IMPORTS_FILE],
        moreFiles: 0,
        sum: { files: 1, added: 2, removed: 2, uncounted: 0 },
      },
    ],
  },
};

const PHASE_AGENTS = {
  stamp: "made-up",
  sum: 6,
  helpers: 3,
  atLeast: [],
  coordinatingAgents: 1,
  agentsOfTasks: 2,
};

/* One for each text that says why there are no changes. */
const UNAVAILABLE = [
  { kind: "notStarted" },
  { kind: "timedOut" },
  { kind: "failed" },
  { kind: "cannotBeRead" },
  { kind: "notRecorded" },
  { kind: "hasConflict" },
  { kind: "switchedOff" },
  { kind: "busy" },
  { kind: "cannotBeRead", reason: "gitTooOld" },
  { kind: "cannotBeRead", reason: "privateDirectoryOpen" },
  { kind: "notRecorded", reason: "nothingKnown" },
  { kind: "notRecorded", reason: "commitNotFound" },
  { kind: "notRecorded", reason: "commitAmbiguous" },
  { kind: "notRecorded", reason: "baseNotRecorded" },
  { kind: "notRecorded", reason: "baseDoesNotFit" },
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

const START_OFFER = {
  available: true,
  home: "/srv",
  recentDirectories: ["/srv/lending-library", "/srv/reading-room"],
  locations: ["cage", "host"],
  cageModes: ["default", "offline", "read-only"],
  defaultCageMode: "default",
  openWindow: true,
  withoutWindow: { available: true, reason: null },
};

const START_ANSWERS = {
  "api/start": {
    GET: { body: START_OFFER },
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

/* ---------- the made-up plan of every row the Initiative place can draw ---------- */

/* 300 characters, the most the server takes. */
const OWN_TEXT =
  "waits for the bookbinder, who has the cards of drawers 7 to 9 until Thursday; the records of " +
  "the first six drawers are compared with the printed catalogue meanwhile, the margin notes that " +
  "nobody can read are photographed again, and the volunteers were asked to look for the two cards " +
  "lost in the move";

/* `total` tasks of which the first `completed` are done. */
function countedTasks(completed, total) {
  return Array.from({ length: total }, (_, index) =>
    task(
      index + 1,
      `Move drawer ${index + 1}`,
      index < completed ? "completed" : "pending",
    ),
  );
}

const inProgressSince = (hours, title) => ({
  title,
  status: "in_progress",
  startedAt: ago({ hours }),
});

const FIGURE_PHASES = [
  {
    ...inProgressSince(3, "Member records"),
    tasks: [
      task(1, "Import", "completed"),
      task(2, "Match the card numbers", "in_progress", {
        startedAt: ago({ minutes: 20 }),
      }),
      task(3, "Check the totals", "pending"),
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
    ...inProgressSince(3, "Card index"),
    now: { text: OWN_TEXT, since: ago({ minutes: 5 }) },
    tasks: [
      task(1, "Scan the drawers", "in_progress", {
        startedAt: ago({ minutes: 30 }),
      }),
      task(2, "Move the records", "pending"),
    ],
  },
  {
    ...inProgressSince(2, "Overdue report"),
    tasks: [
      task(1, "Write the report", "in_progress", {
        startedAt: ago({ minutes: 50 }),
      }),
    ],
  },
  { ...inProgressSince(1, "Opening hours") },
  {
    title: "Holds queue",
    status: "pending",
    splitStartedAt: ago({ hours: 2 }),
  },
  {
    title: "Public search",
    status: "pending",
    blockedBy: [1],
    upstreamGate: "merged",
  },
  {
    title: "Self-service kiosk",
    status: "pending",
    blockedBy: [2],
    upstreamGate: "deployed",
  },
  {
    title: "Branch launch",
    status: "pending",
    blockedBy: [1, 2, 3, 4, 5, 6, 7, 8],
  },
  {
    title: "Printed catalogue",
    status: "completed",
    startedAt: ago({ days: 3 }),
    completedAt: ago({ days: 2 }),
    tasks: countedTasks(3, 3),
  },
  {
    id: 126,
    title: "Returns desk",
    status: "in_progress",
    tasks: countedTasks(104, 130),
  },
];

/* As `countedTasks`, with the first task left in progress for `hours`. */
function tasksUnderWay(completed, total, hours) {
  return countedTasks(completed, total).map((counted, index) =>
    index === completed
      ? { ...counted, status: "in_progress", startedAt: ago({ hours }) }
      : counted,
  );
}

/* The first `completed` of `total` tasks are done and the next one is the user's to do. */
function tasksForUser(completed, total) {
  return countedTasks(completed, total).map((counted, index) =>
    index === completed
      ? { ...counted, type: "user", model: undefined }
      : counted,
  );
}

/* Phases at every share of done tasks, written in another order than their rows stand in. */
const PROGRESS_PHASES = [
  {
    title: "Printed catalogue",
    status: "completed",
    tasks: countedTasks(3, 3),
  },
  { title: "Opening hours", status: "in_progress", tasks: countedTasks(0, 5) },
  { title: "Shelf survey", status: "in_progress", tasks: countedTasks(1, 2) },
  {
    ...inProgressSince(2, "Loan history"),
    tasks: tasksUnderWay(9, 16, 2),
  },
  { title: "Card index", status: "in_progress", tasks: countedTasks(1, 12) },
  {
    title: "Member records",
    status: "in_progress",
    commitUrl: COMMIT_URL,
    tasks: countedTasks(6, 6),
  },
  {
    ...inProgressSince(3, "Returns desk"),
    now: {
      text: "waits for the bookbinder: the cards of drawers 7 to 12 come back on Thursday",
      since: ago({ minutes: 5 }),
    },
    tasks: countedTasks(3, 7),
  },
  {
    title: "Holds queue",
    status: "in_progress",
    splitStartedAt: ago({ minutes: 4 }),
  },
  { title: "Overdue report", status: "in_progress", tasks: countedTasks(2, 4) },
  {
    ...inProgressSince(1, LONG_TITLE),
    tasks: tasksUnderWay(5, 6, 1),
  },
  { title: "Shelf labels", status: "in_progress", tasks: tasksForUser(1, 4) },
  {
    title: "Branch transfers",
    status: "in_progress",
    tasks: tasksForUser(3, 4),
  },
  { title: "Fine receipts", status: "completed", tasks: countedTasks(1, 3) },
  {
    title: "Public search",
    status: "pending",
    blockedBy: [4],
    tasks: countedTasks(0, 4),
  },
  { title: "Self-service kiosk", status: "pending", blockedBy: [14] },
  {
    title: "Lending terms",
    status: "completed",
    tasks: countedTasks(2, 2),
  },
];

const workspaceOf = (name) => `/srv/.jj-workspaces/lending-library/${name}`;

/* Its agent was last heard of 25 minutes ago, while the session goes on. */
const UNHEARD_EVENTS = agentInWorkspace(
  "b2c3d4e5f60071829",
  workspaceOf("reading-room-phase-4-task-1"),
  26,
  "Write the report",
);

/* Its agent was last heard of 40 minutes ago, and the session stopped without it. */
const IDLE_EVENTS = agentInWorkspace(
  "c3d4e5f6007182930",
  workspaceOf("shelf-survey-phase-1-task-1"),
  41,
  "Survey the shelves",
);

/* ---------- the made-up sessions of every kind ---------- */

const BLOCKED_EVENTS = [
  { event: "UserPromptSubmit", minutes: 6 },
  {
    event: "PermissionRequest",
    minutes: 5,
    tool: "Bash",
    description: "Count the returned books",
    callId: "call-1",
  },
];

const FAILED_EVENTS = [
  { event: "UserPromptSubmit", minutes: 8 },
  { event: "StopFailure", minutes: 7 },
];

const stopped = (minutes) => ({ state: "stopped", minutes });
const working = (minutes, description) => ({
  state: "working",
  minutes,
  description,
});

/* ---------- the made-up sessions that stopped on an API error ---------- */

const stoppedOnError = (errorKind, minutes) => [
  { event: "UserPromptSubmit", minutes: minutes + 1 },
  { event: "StopFailure", minutes, errorKind },
];

const ERROR_BOARD = {
  fines: {
    title: "Overdue fines",
    events: stoppedOnError("rate_limit", 3),
  },
  renewals: {
    title: "Online renewals",
    events: stoppedOnError("oauth_org_not_allowed", 6),
    items: { "loan-period": decision, "shelf-codes": action },
  },
  imports: {
    title: "Member import",
    events: stoppedOnError(undefined, 9),
  },
  holds: { title: "Holds queue", events: stoppedOnError("server_error", 14) },
  donations: {
    title: "Donated books",
    events: stoppedOnError("billing_error", 20),
  },
  rota: { title: "Volunteer rota", turn: stopped(25) },
};

const KINDS_BOARD = {
  cards: {
    title: "Card index migration",
    turn: working(2, "Moving the records"),
    initiative: { name: "card-index", phases: WORK_PHASES },
  },
  renewals: {
    title: "Online renewals",
    turn: working(2, "Writing the renewal form"),
  },
  shelves: {
    title: "Shelf count",
    turn: working(45, "Counting the shelves"),
    updated: 45,
  },
  barcodes: { title: "Barcode import", events: BLOCKED_EVENTS },
  loans: {
    title: "Catalogue migration",
    turn: stopped(4),
    items: { "loan-period": decision, "shelf-codes": action },
    initiative: { name: "catalogue-migration", phases: PHASES },
  },
  desk: {
    title: "Lending desk",
    turn: stopped(5),
    items: { "loan-period": decision },
  },
  reports: {
    title: "Stock report",
    turn: stopped(6),
    items: { "renewal-notes": report },
  },
  rota: { title: "Volunteer rota", turn: stopped(9) },
  imports: { title: "Member import", events: FAILED_EVENTS },
  reminders: { title: "Reminder e-mails", turn: stopped(7) },
  newsletter: { title: "Newsletter draft" },
  inventory: {
    title: "Yearly inventory",
    ended: true,
    items: { "count-sheets": action },
  },
};

const LONG_SESSION_TITLE =
  "Let members renew a loan online: the form, the reminder two days before the due date, the limit " +
  "of two renewals and the books that are reserved";

/* Rows with and without a session tag, in the order of the list: waiting, working, ended. The first
   and the last row are tagged. */
const TAGS_BOARD = {
  holds: {
    title: "Holds queue",
    turn: stopped(3),
    items: { "loan-period": decision, "shelf-codes": action },
  },
  desk: {
    title: "Lending desk",
    turn: stopped(5),
    items: { "loan-period": decision },
  },
  renewals: {
    title: LONG_SESSION_TITLE,
    turn: stopped(6),
    items: { "shelf-codes": action },
  },
  newsletter: {
    title: "Newsletter draft",
    turn: working(2, "Writing the opening"),
  },
  loans: {
    title: "Online renewals",
    turn: working(2, "Writing the renewal form"),
  },
  catalogue: {
    title: "Catalogue migration",
    turn: working(4, "Reading the card index scans"),
  },
  shelves: {
    title: "Shelf count",
    turn: working(8, "Counting the shelves"),
  },
  inventory: { title: "Yearly inventory", ended: true },
  rota: { title: "Volunteer rota", ended: true },
};

/* The session tag of each tagged session of TAGS_BOARD. */
const BOARD_TAGS = {
  holds: "sky",
  renewals: "teal",
  loans: "lime",
  shelves: "pink",
  rota: "purple",
};

/* ---------- rows with a count ---------- */

/* In the order of the list: waiting, running, paused, ended. */
const COUNTED_BOARD = {
  renewals: {
    title: LONG_SESSION_TITLE,
    turn: working(2, "Writing the renewal form"),
    items: {
      "loan-period": decision,
      "shelf-codes": action,
      "renewal-notes": report,
    },
    initiative: { name: "card-index", phases: WORK_PHASES },
  },
  desk: {
    title: "Lending desk",
    turn: stopped(5),
    items: { "loan-period": decision },
  },
  barcodes: { title: "Barcode import", events: BLOCKED_EVENTS },
  labels: { title: "Shelf labels", events: BLOCKED_EVENTS },
  imports: {
    title: "Member import",
    events: FAILED_EVENTS,
    items: { "renewal-notes": report },
  },
  holds: {
    title: "Holds queue",
    turn: stopped(8),
    items: { "shelf-codes": action },
  },
  kiosk: { title: "Self-service kiosk", events: BLOCKED_EVENTS },
  donations: {
    title: "Donated books",
    turn: stopped(9),
    items: { "shelf-codes": action },
  },
  catalogue: {
    title: "Catalogue migration",
    turn: working(4, "Reading the card index scans"),
  },
  rota: { title: "Volunteer rota", turn: stopped(12) },
  inventory: { title: "Yearly inventory", ended: true },
};

/* ---------- read reports ---------- */

const readReport = (title, body = "Checked against the lending rules.") => ({
  kind: "report",
  title,
  body,
  status: "done",
});

const RENEWAL_REPORT_TEXT = [
  report.body,
  "",
  "## What the form leaves out",
  "",
  ...[
    "The form does not ask for a branch, as a loan can be renewed from any of them.",
    "A member with an unpaid fine can still renew; the desk asks for the fine at the next visit.",
    "The reminder goes out two days before the due date and links to the form.",
    "Where a renewal is refused, the form says which book and why, so that nobody has to ring up.",
  ].flatMap((paragraph) => [paragraph, ""]),
  "## Still to decide",
  "",
  "1. Whether a film can be renewed on its due date.",
  "2. Whether the form also lists the loans of a member's children.",
].join("\n");

const READ_BOARD = {
  renewals: {
    title: "Online renewals",
    turn: stopped(4),
    items: {
      "renewal-notes": readReport(report.title, RENEWAL_REPORT_TEXT),
      "card-index": readReport(LONG_TITLE),
      "reminder-wording": readReport("The wording of the reminder"),
      "reserved-books": readReport("How reserved books are told apart"),
      "fine-rules": readReport("What the fine rules say of renewals"),
      "desk-hours": readReport("When the desk is busiest"),
      "old-form": readReport("What the paper form asked"),
      "shelf-codes": { ...action, status: "done" },
      "fine-table": LOAN_ITEMS["fine-table"],
      "paper-slips": LOAN_ITEMS["paper-slips"],
      "renewal-pr": { ...LOAN_ITEMS["renewal-pr"], status: "done" },
      "reminder-pr": {
        kind: "pr",
        title: "Send the reminder two days before the due date",
        url: `https://github.com/${DEPLOY_OWNER}/lending-library/pull/42`,
        status: "done",
      },
    },
  },
  receipts: {
    title: "Receipts",
    turn: stopped(9),
    items: {
      "printer-check": readReport("What the receipt printer can do"),
      "paper-use": readReport("How much paper a month of loans takes"),
      "mail-receipts": readReport("Who asks for a receipt by e-mail"),
    },
  },
  holds: {
    title: "Holds queue",
    ended: true,
    items: {
      "queue-order": readReport("In which order holds are served"),
      "pickup-shelf": readReport("How long a held book waits on the shelf"),
      "count-sheets": { ...action, status: "done" },
    },
  },
};

/* A throwaway board closes its items as it starts, so when each report of READ_BOARD was read, and
   the one reply, are told to the page alone. */
const READ_AT = {
  renewals: {
    "renewal-notes": {
      resolvedAt: ago({ minutes: 5 }),
      user: { answer: "Two renewals is fine.", at: ago({ minutes: 6 }) },
      typed: "delivered",
    },
    "card-index": { resolvedAt: ago({ minutes: 20 }) },
    "reminder-wording": { resolvedAt: ago({ minutes: 45 }) },
    "reserved-books": { resolvedAt: ago({ days: 1 }) },
    "fine-rules": { resolvedAt: ago({ days: 3 }) },
    "desk-hours": { resolvedAt: ago({ days: 12 }) },
    "old-form": { resolvedAt: ago({ days: 40 }) },
  },
  receipts: {
    "printer-check": { resolvedAt: ago({ minutes: 30 }) },
    "paper-use": { resolvedAt: ago({ days: 2 }) },
    "mail-receipts": { resolvedAt: ago({ days: 9 }) },
  },
  holds: {
    "queue-order": { resolvedAt: ago({ days: 4 }) },
    "pickup-shelf": { resolvedAt: ago({ days: 5 }) },
  },
};

/* ---------- folded ends of a session's items ---------- */

const openAction = (title) => ({ kind: "action", title });
const doneAction = (title) => ({ ...openAction(title), status: "done" });
const closedPr = (number, title) => ({
  kind: "pr",
  title,
  url: `https://github.com/${DEPLOY_OWNER}/lending-library/pull/${number}`,
  status: "done",
});

/* The open items of `overdue` are many, so that the folds are reached only by scrolling. */
const FOLDS_BOARD = {
  overdue: {
    title: "Overdue loans",
    turn: stopped(5),
    items: {
      "fine-cap": {
        kind: "decision",
        title: "Is there a highest fine per loan?",
        options: [{ label: "Yes" }, { label: "No" }],
      },
      "grace-days": {
        kind: "decision",
        title: "How many days pass before the first fine?",
        options: [{ label: "Two" }, { label: "Five" }],
      },
      "desk-sign": openAction("Put up the new sign at the desk"),
      "letter-paper": openAction("Order paper for the letters"),
      "address-check": openAction("Check the addresses that came back"),
      "volunteer-rota": openAction("Name who makes the calls on Friday"),
      "fine-table": openAction("Sign the fine table"),
      "film-shelf": openAction("Count the films that are out"),
      "branch-hours": openAction("Confirm the opening hours of each branch"),
      "returns-box": openAction("Empty the returns box before the count"),
      "lost-books": openAction("Mark the books that are given up as lost"),
      "member-notes": openAction("Read the notes on blocked members"),
      "due-slips": {
        kind: "pr",
        title: "Print the due date on the loan slip",
        url: `https://github.com/${DEPLOY_OWNER}/lending-library/pull/51`,
      },
      "letter-printer": {
        kind: "waiting",
        title: "The repair of the letter printer",
      },
      "bank-answer": {
        kind: "waiting",
        title: "The bank's answer about card payments",
      },
      "long-overdue": readReport("Which loans are more than a month late"),
      "card-notes": readReport(LONG_TITLE),
      "reminder-times": readReport("When a reminder is read soonest"),
      "reminder-replies": readReport("What members answer to a reminder"),
      "fine-history": readReport("How the fines have changed"),
      "other-libraries": readReport("What other libraries charge"),
      "old-letters": readReport("What the old letters said"),
      "reminder-draft": doneAction("Write the first reminder"),
      "export-loans": doneAction("Export the list of late loans"),
      "call-list": doneAction("Draw up the list of members to call"),
      "old-stamps": {
        ...openAction("Order new date stamps"),
        status: "dropped",
      },
      "letter-language": {
        kind: "decision",
        title: "Which language are the letters in?",
        status: "done",
        options: [{ label: "One" }, { label: "Both" }],
      },
      "count-days": closedPr(48, "Count only the days the library is open"),
      "block-renewals": closedPr(49, "Refuse a renewal while a fine is unpaid"),
    },
  },
  donations: {
    title: "Book donations",
    turn: stopped(12),
    items: {
      "what-arrives": readReport("What arrives in the donation boxes"),
      "shelf-space": readReport("How much shelf space is left"),
    },
  },
  stocktake: {
    title: "Stocktake of the reading room",
    turn: stopped(18),
    items: {
      "label-shelves": doneAction("Label the shelves"),
      "borrow-scanner": doneAction("Borrow a second scanner"),
    },
  },
};

/* When each closed item of FOLDS_BOARD was closed, which is told to the page alone as in READ_AT. */
const FOLDS_CLOSED_AT = Object.fromEntries(
  Object.entries({
    overdue: {
      "long-overdue": { minutes: 10 },
      "card-notes": { minutes: 40 },
      "reminder-times": { hours: 3 },
      "reminder-replies": { days: 1 },
      "fine-history": { days: 4 },
      "other-libraries": { days: 11 },
      "old-letters": { days: 35 },
      "reminder-draft": { minutes: 25 },
      "export-loans": { hours: 2 },
      "call-list": { days: 1 },
      "old-stamps": { days: 6 },
      "letter-language": { days: 14 },
      "count-days": { hours: 1 },
      "block-renewals": { days: 3 },
    },
    donations: {
      "what-arrives": { minutes: 50 },
      "shelf-space": { days: 2 },
    },
    stocktake: {
      "label-shelves": { hours: 4 },
      "borrow-scanner": { days: 5 },
    },
  }).map(([sid, items]) => [
    sid,
    Object.fromEntries(
      Object.entries(items).map(([id, before]) => [
        id,
        { resolvedAt: ago(before) },
      ]),
    ),
  ]),
);

/* ---------- the deploys ---------- */

const deployUrl = (repo, number) =>
  `https://github.com/${DEPLOY_OWNER}/${repo}/pull/${number}`;
const deployId = (repo, number) => `deploy-${DEPLOY_OWNER}-${repo}-${number}`;

/* A pull request that its session offers for a deploy. */
const offeredPr = (repo, number, title) => ({
  kind: "pr",
  title,
  url: deployUrl(repo, number),
  deployReady: true,
});

const HUB_SESSION = {
  title: "Night deploys",
  turn: stopped(5),
  views: ["deployments"],
  link: { takesDeliveries: true, location: "cage" },
};

const DEPLOY_SESSIONS = {
  loans: {
    title: "Loan reminders",
    turn: stopped(4),
    items: {
      "renewal-pr": offeredPr(
        "lending-library",
        41,
        "Let a loan be renewed online",
      ),
    },
  },
  catalogue: {
    title: "Catalogue search",
    turn: stopped(12),
    items: {
      "shelf-pr": offeredPr(
        "catalogue-search",
        58,
        "Search the catalogue by shelf code",
      ),
    },
  },
};

const HUB_BOARD = { hub: HUB_SESSION, ...DEPLOY_SESSIONS };

const before = (now, minutes) => new Date(now - minutes * 60000).toISOString();

/* An entry of the queue as its file holds it, its times `minutes` before `now`. One that the hub
   has was typed to it and confirmed, so that nothing is typed while the pictures are taken. */
function queueEntry(now, order, minutes, fields) {
  const { repo, number, state, requestedBy = "owner" } = fields;
  const at = before(now, minutes);
  const taken = requestedBy === "owner" && state !== "requested";
  const finished = state === "succeeded" || state === "cancelled";
  return {
    id: deployId(repo, number),
    url: deployUrl(repo, number),
    owner: DEPLOY_OWNER,
    order,
    requestedBy,
    requestedAt: at,
    ...(finished && { finishedAt: at }),
    signals: [],
    runs: [],
    lines: taken
      ? [
          {
            kind: "requested",
            at,
            ref: order,
            sid: "hub",
            sentAt: at,
            progress: "confirmed",
          },
        ]
      : [],
    stateSince: at,
    updatedAt: at,
    seq: order,
    ...fields,
  };
}

const workflowRun = (repo, number, state, stage) => ({
  url: `https://github.com/${DEPLOY_OWNER}/${repo}/actions/runs/${number}`,
  state,
  label: "Deploy",
  stage,
});

const deployedEntries = (now, count) =>
  [
    "Show the due date on receipts",
    "Print the branch on the card",
    "Let a member change the address",
    "Count the loans of a month",
    "Sort the holds by their date",
    "Name the shelf on the slip",
  ]
    .slice(0, count)
    .map((title, index) =>
      queueEntry(now, 20 + index, (index + 1) * 26 * 60, {
        repo: "lending-library",
        number: 30 - index,
        title,
        state: "succeeded",
      }),
    );

const heldEntry = (now) =>
  queueEntry(now, 1, 50, {
    repo: "lending-library",
    number: 38,
    title: "Send a reminder two days before a loan ends",
    state: "needs_you",
    note: {
      text: "stop before the production deploy and wait for my signal",
      at: before(now, 50),
    },
    hold: { before: "the production deploy", since: before(now, 6) },
    signals: [{ at: before(now, 24), before: "the merge" }],
    runs: [workflowRun("lending-library", 7001, "succeeded", "staging")],
    hubNote: "Staging is up and its smoke test passed.",
  });

const queuedEntry = (now, order, repo, number, title, fields) =>
  queueEntry(now, order, 40 - order, {
    repo,
    number,
    title,
    state: "queued",
    ...fields,
  });

const acceptedHub = (now, minutes, fields) => ({
  sid: "hub",
  readsNotes: true,
  declared: true,
  since: before(now, minutes),
  ...fields,
});

const deployQueue = ({ hub = null, declared = [], entries = [] }) => ({
  seq: 100,
  hub,
  lastHub: hub && hub.sid,
  declared,
  entries,
});

const runningQueue = (now) =>
  deployQueue({
    hub: acceptedHub(now, 90),
    entries: [
      heldEntry(now),
      queuedEntry(now, 2, "shelf-map", 12, "Draw the map of the new shelves"),
      ...deployedEntries(now, 2),
    ],
  });

/* By board, the queue the server is started on. */
const DEPLOY_QUEUES = {
  "deploys-full": (now) =>
    deployQueue({
      declared: [{ sid: "hub", readsNotes: true, since: before(now, 3) }],
      entries: [
        heldEntry(now),
        queueEntry(now, 2, 45, {
          repo: "lending-library",
          number: 36,
          title: "Export the loan statistics",
          state: "failed",
          runs: [workflowRun("lending-library", 7002, "failed", "staging")],
          hubNote: "The smoke test of staging failed twice.",
        }),
        queuedEntry(
          now,
          3,
          "shelf-map",
          12,
          "Draw the map of the new shelves",
          {
            note: {
              text: "after the catalogue one, not before",
              at: before(now, 30),
            },
          },
        ),
        queueEntry(now, 4, 20, {
          repo: "lending-library",
          number: 40,
          title: "Let members place a hold",
          state: "merging",
          requestedBy: "hub",
        }),
        queuedEntry(now, 5, "catalogue-search", 57, "Find a book by its ISBN"),
        ...deployedEntries(now, 6),
      ],
    }),
  "deploys-running": runningQueue,
  "deploys-quiet": (now) =>
    deployQueue({
      hub: acceptedHub(now, 90),
      entries: [
        queuedEntry(now, 1, "shelf-map", 12, "Draw the map of the new shelves"),
        queuedEntry(now, 2, "lending-library", 40, "Let members place a hold"),
      ],
    }),
  "deploys-unread": (now) =>
    deployQueue({
      hub: acceptedHub(now, 90, { readsNotes: false }),
      entries: [
        queueEntry(now, 1, 8, {
          repo: "lending-library",
          number: 38,
          title: "Send a reminder two days before a loan ends",
          state: "requested",
          note: {
            text: "stop before the production deploy and wait for my signal",
            at: before(now, 8),
          },
        }),
      ],
    }),
  "deploys-hub-none": (now) =>
    deployQueue({ entries: deployedEntries(now, 1) }),
  "deploys-hub-needing": (now) =>
    deployQueue({
      entries: [
        queuedEntry(now, 1, "shelf-map", 12, "Draw the map of the new shelves"),
        queuedEntry(now, 2, "lending-library", 40, "Let members place a hold"),
      ],
    }),
  // The server gives a hub it did not start a few minutes to come up, counted from `since`.
  "deploys-hub-starting": (now) =>
    deployQueue({ hub: acceptedHub(now, 0, { declared: false }) }),
  "deploys-hub-declared": (now) =>
    deployQueue({
      declared: [{ sid: "hub", readsNotes: true, since: before(now, 3) }],
    }),
  "deploys-hub-failed": (now) =>
    deployQueue({
      hub: acceptedHub(now, 10, { declared: false }),
      entries: [
        queuedEntry(now, 1, "shelf-map", 12, "Draw the map of the new shelves"),
      ],
    }),
  "deploys-hub-cannot": (now) =>
    deployQueue({ entries: deployedEntries(now, 1) }),
};

/* ---------- the deploys as GitHub has them ---------- */

/* A followed deployment is an entry of the queue with what was read of it from GitHub: `pull`,
   `runs` with how each was attached, and further fields of its reading. */

const repositoryNamed = (name) => ({ owner: DEPLOY_OWNER, name });
const commitOf = (number) => number.toString(16).padStart(2, "0").repeat(20);

/* A job that started, and ended, `minutes` before `now`. */
function readJob(now, id, name, state, [started, ended] = [], fields) {
  return {
    id,
    name,
    state,
    ...(started !== undefined && { startedAt: before(now, started) }),
    ...(ended !== undefined && { finishedAt: before(now, ended) }),
    hasRun: started !== undefined,
    hasWaited: false,
    ...fields,
  };
}

/* A run of the commit `commit`, created `created` minutes before `now`. */
function readRun(now, repo, id, fields) {
  const { created, finished, attachedBy = "commit", ...rest } = fields;
  const hasEnded = finished !== undefined;
  return {
    attachedBy,
    run: {
      key: { repository: repositoryNamed(repo), id },
      event: "push",
      branch: "main",
      attempt: 1,
      createdAt: before(now, created),
      startedAt: before(now, created),
      ...(hasEnded && { finishedAt: before(now, finished) }),
      jobsAreFinal: hasEnded,
      gates: [],
      hasWaited: false,
      ...rest,
    },
  };
}

/* The pull request of a followed deployment, merged `minutes` before `now`. */
const mergedPull = (now, number, minutes) => ({
  state: "merged",
  base: "main",
  merge: { commit: commitOf(number), at: before(now, minutes) },
});

const followed = (now, order, minutes, entry, reading) => ({
  entry: queueEntry(now, order, minutes, entry),
  ...reading,
});

/* One before the merge, one running with expected steps, one at a gate, one failed at a job, one
   with three runs of which one is a guess, and one done. */
function followedRows(now) {
  const run = (repo, id, fields) => readRun(now, repo, id, fields);
  const step = (...fields) => readJob(now, ...fields);
  return [
    followed(
      now,
      1,
      25,
      {
        repo: "lending-library",
        number: 44,
        title: "Renew a loan from the shelf page",
        state: "queued",
      },
      { pull: { state: "open", base: "main" }, runs: [] },
    ),
    followed(
      now,
      2,
      20,
      {
        repo: "lending-library",
        number: 43,
        title: "Send the overdue notice by post",
        state: "deploying",
      },
      {
        pull: mergedPull(now, 43, 5),
        runs: [
          run("lending-library", 8001, {
            workflow: 11,
            name: "Release",
            commit: commitOf(43),
            state: "running",
            created: 5,
            jobs: [
              step(101, "Build", "succeeded", [5, 4]),
              step(102, "Test", "succeeded", [4, 2]),
              step(103, "Deploy to staging", "running", [2]),
            ],
          }),
        ],
      },
    ),
    followed(
      now,
      3,
      35,
      {
        repo: "catalogue-search",
        number: 61,
        title: "Index the shelf codes",
        state: "deploying",
      },
      {
        pull: mergedPull(now, 61, 14),
        runs: [
          run("catalogue-search", 8101, {
            workflow: 21,
            name: "Deploy",
            commit: commitOf(61),
            state: "waiting_approval",
            created: 14,
            gates: ["production"],
            hasWaited: true,
            jobs: [
              step(201, "Build", "succeeded", [14, 11]),
              step(202, "Deploy to production", "waiting_approval", [], {
                environment: "production",
                hasWaited: true,
              }),
            ],
          }),
        ],
      },
    ),
    followed(
      now,
      4,
      55,
      {
        repo: "shelf-map",
        number: 15,
        title: "Colour the map by floor",
        state: "failed",
      },
      {
        pull: mergedPull(now, 15, 32),
        runs: [
          run("shelf-map", 8201, {
            workflow: 31,
            name: "Release",
            commit: commitOf(15),
            state: "failed",
            created: 32,
            finished: 27,
            jobs: [
              step(301, "Build", "succeeded", [32, 30]),
              step(302, "Migrate the data", "failed", [30, 27], {
                step: "Apply the changes",
              }),
              step(303, "Deploy", "skipped"),
            ],
          }),
        ],
      },
    ),
    followed(
      now,
      5,
      45,
      {
        repo: "lending-library",
        number: 42,
        title: "Print slips for loans between libraries",
        state: "deploying",
      },
      {
        pull: mergedPull(now, 42, 18),
        runs: [
          run("lending-library", 8002, {
            workflow: 11,
            name: "Release",
            commit: commitOf(42),
            state: "succeeded",
            created: 18,
            finished: 9,
            jobs: [
              step(111, "Build", "succeeded", [18, 17]),
              step(112, "Test", "succeeded", [17, 15]),
              step(113, "Deploy to staging", "succeeded", [15, 9]),
            ],
          }),
          run("lending-library", 8003, {
            workflow: 12,
            name: "Publish the guide",
            commit: commitOf(42),
            state: "succeeded",
            created: 18,
            finished: 16,
            jobs: [step(121, "Publish", "succeeded", [18, 16])],
          }),
          run("lending-library", 8004, {
            workflow: 13,
            name: "Shelf screens",
            event: "workflow_dispatch",
            commit: commitOf(42),
            attachedBy: "guess",
            state: "running",
            created: 8,
            jobs: [step(131, "Build the screens", "running", [8])],
          }),
        ],
      },
    ),
    followed(
      now,
      6,
      30,
      {
        repo: "lending-library",
        number: 39,
        title: "Let a hold be called off",
        state: "succeeded",
      },
      {
        pull: mergedPull(now, 39, 52),
        runs: [
          run("lending-library", 8005, {
            workflow: 11,
            name: "Release",
            commit: commitOf(39),
            state: "succeeded",
            created: 52,
            finished: 34,
            jobs: [
              step(141, "Build", "succeeded", [52, 51]),
              step(142, "Test", "succeeded", [51, 49]),
              step(143, "Deploy to staging", "succeeded", [49, 44]),
              step(144, "Smoke test", "succeeded", [44, 43]),
              step(145, "Deploy to production", "succeeded", [37, 34]),
            ],
          }),
        ],
      },
    ),
  ];
}

/* Two entries of which GitHub has said otherwise than the hub for long enough to show. */
function followedAgainstTheHub(now) {
  const run = (repo, id, fields) => readRun(now, repo, id, fields);
  const step = (...fields) => readJob(now, ...fields);
  const reading = (number, merged, state, jobs, finished) => ({
    pull: mergedPull(now, number, merged),
    differsSince: before(now, 6),
    runs: [
      run("lending-library", 8300 + number, {
        workflow: 11,
        name: "Release",
        commit: commitOf(number),
        state,
        created: merged,
        finished,
        jobs,
      }),
    ],
  });
  return [
    followed(
      now,
      1,
      40,
      {
        repo: "lending-library",
        number: 37,
        title: "Show the queue of holds",
        state: "deploying",
      },
      reading(
        37,
        22,
        "succeeded",
        [
          step(401, "Build", "succeeded", [22, 20]),
          step(402, "Deploy to production", "succeeded", [20, 12]),
        ],
        12,
      ),
    ),
    followed(
      now,
      2,
      28,
      {
        repo: "lending-library",
        number: 35,
        title: "Charge no fee on a holiday",
        state: "succeeded",
      },
      reading(
        35,
        48,
        "failed",
        [
          step(411, "Build", "succeeded", [48, 46]),
          step(412, "Smoke test", "failed", [46, 41]),
        ],
        41,
      ),
    ),
  ];
}

/* What the hub calls finished: one that is, and one that GitHub says failed. */
function followedDeployed(now) {
  const finished = ({ entry }) => entry.state === "succeeded";
  return [...followedRows(now), ...followedAgainstTheHub(now)].filter(finished);
}

/* Entries whose sheets are opened: two runs of which one failed, a job with a long name, and a
   first deployment. */
function followedToOpen(now) {
  const run = (repo, id, fields) => readRun(now, repo, id, fields);
  const step = (...fields) => readJob(now, ...fields);
  return [
    followed(
      now,
      1,
      50,
      {
        repo: "shelf-map",
        number: 16,
        title: "Mark the shelves that are closed",
        state: "deploying",
      },
      {
        pull: mergedPull(now, 16, 24),
        runs: [
          run("shelf-map", 8401, {
            workflow: 31,
            name: "Release",
            commit: commitOf(16),
            state: "succeeded",
            created: 24,
            finished: 15,
            jobs: [
              step(501, "Build", "succeeded", [24, 22]),
              step(502, "Deploy to production", "succeeded", [22, 15]),
            ],
          }),
          run("shelf-map", 8402, {
            workflow: 32,
            name: "Check the site",
            commit: commitOf(16),
            state: "failed",
            created: 24,
            finished: 19,
            jobs: [
              step(511, "Read every page", "failed", [24, 19], {
                step: "Follow the links",
              }),
              step(512, "Send the report", "skipped"),
            ],
          }),
        ],
      },
    ),
    followed(
      now,
      2,
      30,
      {
        repo: "catalogue-search",
        number: 62,
        title: "Rebuild the search index",
        state: "deploying",
      },
      {
        pull: mergedPull(now, 62, 9),
        runs: [
          run("catalogue-search", 8501, {
            workflow: 22,
            name: "Rebuild the index of the whole catalogue",
            commit: commitOf(62),
            state: "running",
            created: 9,
            jobs: [
              step(601, "Build", "succeeded", [9, 7]),
              step(
                602,
                "Rebuild the index of every branch library and compare it with the card index (production, europe)",
                "running",
                [7],
              ),
            ],
          }),
        ],
      },
    ),
    followed(
      now,
      3,
      15,
      {
        repo: "opening-hours",
        number: 3,
        title: "Publish the hours of each branch",
        state: "deploying",
      },
      {
        pull: mergedPull(now, 3, 4),
        isFirst: true,
        runs: [
          run("opening-hours", 8601, {
            workflow: 41,
            name: "Release",
            commit: commitOf(3),
            state: "running",
            created: 4,
            jobs: [
              step(701, "Build", "succeeded", [4, 2]),
              step(702, "Deploy to production", "running", [2]),
            ],
          }),
        ],
      },
    ),
  ];
}

/* What the workflows of the last deployments were made of: their jobs, with seconds each. */
function runTemplates(now) {
  const template = (repo, workflow, jobs) => ({
    repository: repositoryNamed(repo),
    workflow,
    jobs: jobs.map(([name, seconds], wave) => ({
      name,
      seconds,
      wave,
      hasGate: false,
    })),
    usedAt: before(now, 60),
  });
  return [
    template("lending-library", 11, [
      ["Build", 60],
      ["Test", 120],
      ["Deploy to staging", 300],
      ["Smoke test", 60],
      ["Deploy to production", 180],
    ]),
    template("lending-library", 13, [
      ["Build the screens", 600],
      ["Switch the screens over", 60],
    ]),
  ];
}

/* The queue and the file of the readings that say what `deployments` says. `counts` is what the
   last answers said was left of the hourly limit. */
function followedQueue(now, deployments) {
  return deployQueue({
    hub: acceptedHub(now, 90),
    entries: deployments.map(({ entry }) => entry),
  });
}

function followedReadings(now, deployments, counts = []) {
  const entries = deployments.map(({ entry, runs, ...reading }) => [
    entry.id,
    {
      repository: repositoryNamed(entry.repo),
      number: entry.number,
      requestedAt: entry.requestedAt,
      runs: runs.map(({ run: { key }, attachedBy }) => ({ key, attachedBy })),
      questions: { nextRuns: [], contains: [] },
      contains: {},
      grewAt: before(now, 10),
      lookedAt: before(now, 0.1),
      readAt: before(now, 0.1),
      isAmbiguous: false,
      hasTaught: false,
      ...reading,
    },
  ]);
  return {
    entries: Object.fromEntries(entries),
    runs: deployments.flatMap(({ runs }) => runs.map(({ run }) => run)),
    templates: runTemplates(now),
    marks: [],
    counts,
  };
}

/* By board, what its deployments are and which stand-in it has for `gh`. */
const FOLLOWED_BOARDS = {
  "deploys-followed": { of: followedRows, github: "silent" },
  "deploys-followed-disagrees": { of: followedAgainstTheHub, github: "silent" },
  "deploys-followed-deployed": { of: followedDeployed, github: "silent" },
  "deploys-followed-entries": { of: followedToOpen, github: "silent" },
  // Too little is left of the hourly limit, so the server asks nothing until the reset.
  "deploys-followed-limit": {
    of: followedRows,
    github: "silent",
    counts: (now) => [{ remaining: 120, reset: before(now, -40) }],
  },
  "deploys-followed-no-login": { of: followedRows, github: "no-login" },
  // A hub that takes the lines about GitHub, and sessions that wait.
  "deploys-told": {
    of: followedToOpen,
    outside: waitedOutsideTheQueue,
    lines: toldLines,
    github: "silent",
  },
};

/* A followed pull request that the queue does not hold, so that only its reading is of use. */
function waitedOutsideTheQueue(now) {
  const run = (repo, id, fields) => readRun(now, repo, id, fields);
  const step = (...fields) => readJob(now, ...fields);
  return [
    followed(
      now,
      4,
      15,
      { repo: "lending-library", number: 37, state: "deploying" },
      {
        pull: mergedPull(now, 37, 6),
        runs: [
          run("lending-library", 7301, {
            workflow: 11,
            name: "Deploy",
            commit: commitOf(37),
            state: "running",
            created: 6,
            jobs: [
              step(801, "Build", "succeeded", [6, 5]),
              step(802, "Deploy to staging", "running", [5]),
            ],
          }),
        ],
      },
    ),
  ];
}

/* A line typed to the hub `minutes` before `now`. One that is only "sent" was never confirmed. */
const toldLine = (now, minutes, ref, progress, kind) => ({
  kind,
  at: before(now, minutes),
  ref,
  sid: "hub",
  sentAt: before(now, minutes),
  progress,
});

/* The file of the lines for the entry of `followedToOpen` whose run failed: one line the hub has,
   and one about what still stands that it never confirmed, so that it can be sent again. */
function toldLines(now) {
  const [{ entry, runs }] = followedToOpen(now);
  const failed = runs[1].run;
  const record = (line) => ({
    entry: entry.id,
    requested: entry.requestedAt,
    hub: "hub",
    line,
  });
  return {
    declared: ["hub"],
    ready: {},
    records: [
      record(
        toldLine(now, 40, 11, "confirmed", {
          ready_to_merge: { since: before(now, 40) },
        }),
      ),
      record(
        toldLine(now, 18, 12, "sent", {
          run_failed: {
            run: `https://github.com/${DEPLOY_OWNER}/shelf-map/actions/runs/${failed.key.id}`,
            attempt: failed.attempt,
          },
        }),
      ),
    ],
  };
}

/* A pull request that became ready to merge while there is no hub. */
function needsHubQueue(now) {
  return deployQueue({
    entries: [
      queueEntry(now, 1, 30, {
        repo: "lending-library",
        number: 39,
        title: "Show the waiting list of a book",
        state: "queued",
        lines: [],
      }),
      ...deployedEntries(now, 2),
    ],
  });
}

/* The file of the lines as a server without a hub writes it: what became ready has its line, due
   until there is a hub to type it to. */
function needsHubLines(now) {
  const [entry] = needsHubQueue(now).entries;
  const since = before(now, 12);
  return {
    declared: [],
    ready: { [entry.url]: since },
    records: [
      {
        entry: entry.id,
        requested: entry.requestedAt,
        line: {
          kind: { ready_to_merge: { since } },
          at: since,
          progress: "due",
        },
      },
    ],
  };
}

const waitFor = (now, minutes, repo, number, title) => ({
  url: deployUrl(repo, number),
  for: "deployed",
  since: before(now, minutes),
  merged: true,
  title,
});

/* The sessions of `deploys-told`: two wait for an entry of the queue, one for a pull request the
   queue does not hold. */
function toldBoard(now = Date.now()) {
  const closedShelves = (minutes) =>
    waitFor(now, minutes, "shelf-map", 16, "Mark the shelves that are closed");
  return {
    ...HUB_BOARD,
    loans: {
      ...HUB_BOARD.loans,
      waits: [
        closedShelves(20),
        waitFor(now, 8, "lending-library", 37, "Lend a book for a week"),
      ],
    },
    catalogue: { ...HUB_BOARD.catalogue, waits: [closedShelves(14)] },
  };
}

for (const [name, { of }] of Object.entries(FOLLOWED_BOARDS))
  DEPLOY_QUEUES[name] = (now) => followedQueue(now, of(now));
// The queue of `deploys-full`, to be compared with its pictures from before GitHub was read.
DEPLOY_QUEUES["deploys-followed-off"] = DEPLOY_QUEUES["deploys-full"];
DEPLOY_QUEUES["deploys-needs-hub"] = needsHubQueue;

/* By board, the file of the lines the server is started on. */
const DEPLOY_LINES = {
  "deploys-needs-hub": needsHubLines,
  ...Object.fromEntries(
    Object.entries(FOLLOWED_BOARDS)
      .filter(([, { lines }]) => lines)
      .map(([name, { lines }]) => [name, lines]),
  ),
};

/* The boards whose server offers to start a deploy hub. No scene presses it. */
const STARTS_A_HUB = new Set([
  ...Object.keys(DEPLOY_QUEUES).filter((name) => name !== "deploys-hub-cannot"),
  "deploys-empty",
]);

const OTHER_OWNER = "example-other";
const otherPr = (number, title, fields) => ({
  kind: "pr",
  title,
  url: `https://github.com/${OTHER_OWNER}/reading-room/pull/${number}`,
  ...fields,
});

const DEPLOY_BOARDS = {
  "deploys-full": HUB_BOARD,
  "deploys-running": HUB_BOARD,
  "deploys-unread": HUB_BOARD,
  "deploys-quiet": {
    hub: HUB_SESSION,
    loans: { title: "Loan reminders", turn: stopped(4) },
  },
  "deploys-empty": { loans: { title: "Loan reminders", turn: stopped(4) } },
  "deploys-hub-none": DEPLOY_SESSIONS,
  "deploys-hub-needing": DEPLOY_SESSIONS,
  // Started anew for each picture, so that the hub has not been coming up for too long.
  "deploys-hub-starting": () => HUB_BOARD,
  "deploys-hub-declared": HUB_BOARD,
  "deploys-hub-failed": {
    ...DEPLOY_SESSIONS,
    // A session that cannot be typed into yet.
    hub: { ...HUB_SESSION, views: [], link: { location: "cage" } },
  },
  "deploys-hub-cannot": DEPLOY_SESSIONS,
  // Started anew for each picture: a silent `gh` holds the seeded readings for a few seconds only.
  ...Object.fromEntries(
    Object.keys(FOLLOWED_BOARDS).map((name) => [name, () => HUB_BOARD]),
  ),
  "deploys-followed-off": HUB_BOARD,
  // Started anew for each picture, as its sessions have waited since before the picture.
  "deploys-told": () => toldBoard(),
  "deploys-needs-hub": DEPLOY_SESSIONS,
  // No queue and no offer: the pull requests are of an owner whose repositories are not deployed
  // from the board. A server of before the deploys were a place takes this board too.
  "deploys-unchanged": {
    loans: {
      title: "Reading room",
      turn: stopped(4),
      items: {
        "seat-pr": otherPr(7, "Book a seat in the reading room"),
        "lamp-pr": otherPr(8, "Report a broken lamp", { status: "done" }),
        "seat-count": {
          kind: "action",
          title: "Count the seats of the new room",
        },
      },
    },
  },
};

/* A board defined as a function is started anew for each picture: its times and the page's fixed
   clock are then both the moment of that start. */
const BOARDS = {
  ...DEPLOY_BOARDS,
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
        "renewal-notes": report,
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
  /* The four groups of the sessions list, with every mark a row can have. PAUSED_SESSIONS adds
     what a browser is told of their pauses and silences. */
  groups: {
    asking: {
      title: "Lending desk: renewals",
      turn: { state: "stopped", minutes: 4 },
      items: { "loan-period": decision, "shelf-codes": action },
    },
    cards: { title: "Card index scans" },
    catalogue: {
      title: "Catalogue migration",
      turn: {
        state: "working",
        minutes: 2,
        description: "Reading the card index scans",
      },
    },
    rota: {
      title: "Volunteer rota",
      turn: { state: "stopped", minutes: 9 },
    },
    reminders: {
      title: "Reminder e-mails",
      turn: { state: "stopped", minutes: 7 },
    },
    newsletter: { title: "Newsletter draft" },
    inventory: { title: "Yearly inventory", ended: true },
    holds: { title: "Holds queue", turn: stopped(21) },
    shelving: {
      title: "Shelf labels",
      turn: working(3, "Printing the labels"),
    },
    kiosk: { title: "Self-service kiosk", turn: working(1, "Drawing screens") },
    receipts: { title: "Receipt printer", ended: true },
    overdue: { title: "Overdue notices", ended: true },
    interlibrary: { title: "Interlibrary loans", ended: true },
    purchases: {
      title: "Purchase requests",
      turn: stopped(12),
      items: { "loan-period": decision },
    },
    donations: {
      title: "Donated books",
      turn: stopped(15),
      items: { "shelf-codes": action },
    },
    binding: {
      title: "Book binding orders",
      turn: working(5, "Comparing the offers"),
    },
  },
  work: {
    shelving: {
      title: "Card index migration",
      turn: {
        state: "working",
        minutes: 2,
        description: "Moving the records",
      },
      initiative: { name: "card-index", phases: WORK_PHASES },
    },
  },
  /* The same plan, whose second task the session's hooks have told of. */
  reported: () => ({
    shelving: {
      title: "Card index migration",
      events: MOVER_EVENTS,
      turn: {
        state: "working",
        minutes: 2,
        description: "Moving the records",
      },
      initiative: { name: "card-index", phases: workPhases() },
    },
  }),
  durations: () => ({
    shelving: {
      title: "Card index migration",
      events: DURATION_EVENTS,
      turn: working(2, "Moving the records"),
      initiative: { name: "card-index", phases: durationPhases() },
    },
  }),
  called: {
    shelving: {
      title: "Card index migration",
      events: LONG_CALL_EVENTS,
      turn: working(2, "Moving the records"),
      initiative: { name: "card-index", phases: WORK_PHASES },
    },
  },
  /* A task whose call still runs, described in more words than one line of a phone holds, beside
     one whose agent is long silent. */
  underway: {
    shelving: {
      title: "Card index migration",
      events: [
        ...agentInWorkspace(MOVER, MOVER_WORKSPACE, 41, "Move the records"),
        stillRunning(
          "head-case",
          1,
          "Run the head case thirty-two times",
          "python -m pytest head_case.py --count 32",
        ),
        ...agentInWorkspace(
          "b2c3d4e5f60718293",
          "/srv/.jj-workspaces/lending-library/card-index-phase-1-task-3",
          41,
          "Check the totals",
        ),
      ],
      turn: working(2, "Moving the records"),
      initiative: {
        name: "card-index",
        phases: [
          {
            title: "Card index",
            status: "in_progress",
            startedAt: ago({ hours: 5 }),
            tasks: [
              task(1, "Scan the cards", "completed", {
                startedAt: ago({ hours: 5 }),
                completedAt: ago({ hours: 4 }),
              }),
              task(2, "Move the records", "in_progress", {
                startedAt: ago({ hours: 4 }),
              }),
              task(3, "Check the totals", "in_progress", {
                startedAt: ago({ hours: 4 }),
              }),
            ],
          },
        ],
      },
    },
  },
  titled: {
    renewals: {
      title: LONG_SESSION_TITLE,
      turn: stopped(4),
      items: { "loan-period": decision, "shelf-codes": action },
    },
  },
  sentences: {
    catalogue: {
      title: "Catalogue migration",
      turn: {
        state: "working",
        minutes: 2,
        description: "Reading the card index scans",
      },
      initiative: {
        name: "catalogue-migration",
        phases: LONG_SENTENCE_PHASES,
      },
    },
  },
  /* A session with both places of the reading view, each with something that waits, and one with
     Inbox alone. */
  places: {
    bookings: {
      title: "Reading room bookings",
      turn: stopped(5),
      items: { "loan-period": decision, "shelf-codes": action },
      initiative: {
        name: "reading-room-bookings",
        phases: [
          {
            title: "Seat plan",
            status: "completed",
            startedAt: ago({ days: 3 }),
            completedAt: ago({ days: 2 }),
          },
          {
            ...inProgressSince(6, "Booking form"),
            tasks: [
              task(1, "Choose the opening hours", "pending", {
                type: "user",
                model: undefined,
              }),
            ],
          },
          { title: "Reminders", status: "pending" },
        ],
      },
    },
    periodicals: {
      title: "Periodicals shelf",
      turn: stopped(8),
      items: { "shelf-codes": action },
    },
  },
  /* Tasks that wait, each saying why or since when it could have started. A phase that an open item
     names and a session that is idle keep other tasks from saying that the plan gives no reason, so
     these are apart. */
  waits: () => ({
    drawers: {
      title: "Card drawers",
      turn: working(2, "Sorting the cards"),
      items: {
        "printer-ribbon": {
          kind: "action",
          title: "Put a new ribbon into the label printer",
          why: "The session cannot reach the printer.",
          phase: "2",
          task: "2",
        },
      },
      initiative: {
        name: "card-drawers",
        phases: [
          {
            ...inProgressSince(5, "Rebinding"),
            now: {
              text: "waits for the bookbinder, who has the cards of drawer 7",
              since: ago({ minutes: 20 }),
            },
            tasks: [
              task(1, "Sort the loose cards", "completed", {
                startedAt: ago({ hours: 2 }),
                completedAt: ago({ minutes: 40 }),
              }),
              task(2, "Return the cards to drawer 7", "pending", {
                blockedBy: [1],
              }),
              task(3, "Count drawer 7", "pending", { blockedBy: [2] }),
            ],
          },
          {
            ...inProgressSince(4, "Drawer labels"),
            tasks: [
              task(1, "Write the label texts", "completed", {
                startedAt: ago({ hours: 1 }),
                completedAt: ago({ minutes: 30 }),
              }),
              task(2, "Print the labels", "pending", { blockedBy: [1] }),
              task(3, "List the drawers without a label", "pending", {
                blockedBy: [1],
              }),
            ],
          },
          {
            ...inProgressSince(3, "Shelf list"),
            tasks: [
              task(1, "Walk the shelves", "completed", {
                startedAt: ago({ hours: 2, minutes: 10 }),
                completedAt: ago({ minutes: 59 }),
              }),
              task(2, "Type the shelf list", "pending", { blockedBy: [1] }),
            ],
          },
        ],
      },
    },
    atlases: {
      title: "Atlas cabinet",
      turn: stopped(30),
      initiative: {
        name: "atlas-cabinet",
        phases: [
          {
            ...inProgressSince(2, "Flat drawers"),
            tasks: [
              task(1, "Measure the atlases", "completed", {
                startedAt: ago({ hours: 1, minutes: 30 }),
                completedAt: ago({ minutes: 50 }),
              }),
              task(2, "Plan the drawers", "pending", { blockedBy: [1] }),
            ],
          },
        ],
      },
    },
  }),
  none: {},
  errors: ERROR_BOARD,
  over: {
    inventory: { title: "Yearly inventory", ended: true },
    "old-rota": { title: "Volunteer rota of last year", ended: true },
  },
  many: MANY_BOARD,
  kinds: KINDS_BOARD,
  tags: TAGS_BOARD,
  counted: COUNTED_BOARD,
  figures: {
    survey: {
      title: "Reading room",
      events: UNHEARD_EVENTS,
      turn: working(2, "Matching the card numbers"),
      initiative: { name: "reading-room", phases: FIGURE_PHASES },
    },
    quiet: {
      title: "Shelf survey",
      events: IDLE_EVENTS,
      turn: stopped(30),
      initiative: {
        name: "shelf-survey",
        phases: [
          {
            ...inProgressSince(3, "Survey"),
            tasks: [
              task(1, "Survey the shelves", "in_progress", {
                startedAt: ago({ hours: 3 }),
              }),
            ],
          },
        ],
      },
    },
  },
  /* Plans whose phases are all in one group. */
  edges: {
    "to-come": {
      title: "Self-service kiosk",
      turn: stopped(3),
      initiative: {
        name: "kiosk",
        phases: [
          { title: "Draw the screens", status: "pending" },
          { title: "Lend at the kiosk", status: "pending", blockedBy: [1] },
        ],
      },
    },
    "all-done": {
      title: "Receipts",
      turn: stopped(9),
      initiative: {
        name: "receipts",
        phases: ["Print the due date", "Send by e-mail"].map((title) => ({
          title,
          status: "completed",
          tasks: countedTasks(2, 2),
        })),
      },
    },
  },
  /* Plans of which the header has something to say. */
  plans: {
    warned: {
      title: "Loan history",
      turn: stopped(3),
      initiative: {
        name: "loan-history",
        phases: ["Import the loans", "Check the totals"].map((title) => ({
          title,
          status: "completed",
          tasks: countedTasks(1, 2),
        })),
      },
    },
    "damaged-plan": {
      title: "Holds queue",
      turn: stopped(5),
      initiative: {
        name: "holds-queue",
        phases: [{ title: "Store the holds", status: "pending" }],
      },
    },
  },
  /* A plan of many phases in progress, for how far each of them is. */
  progress: {
    shelving: {
      title: "Card index migration",
      turn: { state: "working", minutes: 2, description: "Moving the records" },
      initiative: { name: "card-index", phases: PROGRESS_PHASES },
    },
  },
  read: READ_BOARD,
  folds: FOLDS_BOARD,
};

/* By board, the sessions whose board file is not JSON. */
const UNREADABLE = {
  main: ["damaged"],
  groups: ["cards"],
  kinds: ["damaged"],
};

/* By board, what the sessions that finished their work said of it. */
const FINISHED = {
  groups: { rota: "The rota of next month is published" },
  kinds: { rota: "The rota of next month is published" },
  errors: { rota: "The rota of next month is published" },
};

/* By board, the sessions whose plan breaks after it has been read. */
const DAMAGED_PLANS = { plans: ["damaged-plan"] };

/* A host without push notifications, so that a switch that is on subscribes nothing. */
const NO_PUSH_ANSWERS = {
  "api/push": {
    GET: {
      body: {
        on: false,
        reason: "it is set to off",
        maySubscribe: false,
        reasonNot: "push notifications are off",
      },
    },
  },
};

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

/* `text` in lines of at most `width` characters, broken between words. */
function wrapped(text, width) {
  const lines = [""];
  for (const word of text.split(" ")) {
    const line = lines.at(-1);
    if (!line) lines[lines.length - 1] = word;
    else if (line.length + 1 + word.length <= width)
      lines[lines.length - 1] = `${line} ${word}`;
    else lines.push(word);
  }
  return lines;
}

/* What an agent's program shows in a terminal of `cols` columns: every paragraph wrapped under its
   mark and a rule as wide as the terminal, so that a picture shows the columns it has and no line
   that the page wrapped or cut. */
function drawnScreen(cols) {
  const paragraph = (mark, indent, text) =>
    wrapped(text, cols - indent).map(
      (line, index) => (index ? " ".repeat(indent) : mark) + line,
    );
  const said = (text) => paragraph("\x1b[32m●\x1b[0m ", 2, text);
  const answered = (text) => paragraph("  \x1b[2m⎿\x1b[0m  ", 5, text);
  return [
    ...paragraph(
      "\x1b[1;36m>\x1b[0m ",
      2,
      "Add online renewals to the lending desk, for every member whose book nobody else has asked for",
    ),
    "",
    ...said(
      "I will look at how loans are stored first, and at what the desk does today when a member asks for one more week.",
    ),
    "",
    ...said("\x1b[1mRead\x1b[0m(loans/record.py)"),
    ...answered("Read 84 lines"),
    "",
    ...said("\x1b[1mBash\x1b[0m(python -m pytest loans)"),
    ...answered("12 passed, 1 skipped"),
    "",
    ...paragraph(
      "\x1b[33m✻\x1b[0m ",
      2,
      "Waiting for your answer about the loan period.",
    ),
    "",
    `\x1b[2m${"─".repeat(cols)}\x1b[0m`,
    "> ",
  ].join("\r\n");
}

const DRAWN_TERMINAL = { output: drawnScreen };

/* ---------- the states of a task's and a phase's sheet ---------- */

const WORKING_CHANGES = {
  changes: {
    files: CHANGED_FILES,
    moreFiles: 0,
    sum: CHANGED_SUM,
    from: "workingFiles",
  },
};

const NO_CHANGES = {
  changes: {
    files: [],
    moreFiles: 0,
    sum: { files: 0, added: 0, removed: 0, uncounted: 0 },
    from: "commit",
    subject: "Check the drawer list",
  },
};

const MORE_CHANGES = {
  changes: {
    ...TASK_CHANGES.changes,
    moreFiles: 12,
    sum: { files: 17, added: 48231, removed: 63, uncounted: 1 },
  },
};

const withheld = (path, reason, change = "modified") => ({
  path,
  change,
  diff: { state: "notShown", reason },
});

const WITHHELD_CHANGES = {
  changes: {
    ...TASK_CHANGES.changes,
    files: [
      withheld("data/covers.psd", "filtered"),
      withheld("vendor/marc-records", "submodule"),
      withheld("src/loans.py", "conflict"),
      withheld("scans/drawer-3", "directory", "added"),
      withheld("data/members.db", "notRead"),
      {
        path: "src/boxes.py",
        change: "deleted",
        added: 0,
        removed: 2,
        diff: {
          state: "shown",
          text: "@@ -1,2 +0,0 @@\n-def boxes():\n-    return []\n",
        },
      },
      {
        path: "docs/current",
        change: "typeChanged",
        added: 1,
        removed: 1,
        diff: { state: "onRequest" },
      },
    ],
    sum: { files: 7, added: 1, removed: 3, uncounted: 5 },
  },
};

/* What the timeline says once one more file has been edited. */
const TIMELINE_EDITED_SINCE = {
  ...TIMELINE_IN_WORK,
  stamp: "made-up-later",
  lines: [
    ...TIMELINE_IN_WORK.lines,
    line(0, "edit", "edited a file", { file: "src/totals.py" }),
  ],
};

/* The task's agent while its last call only reads, and once that is over. A command that ends counts
   as a change of the files, which the sheet would say instead of when they were read. */
const TIMELINE_READING = {
  ...TIMELINE_IN_WORK,
  lines: [
    ...TIMELINE_IN_WORK.lines.slice(0, -1),
    line(2, "reads", "read the totals", { marks: ["running"] }),
  ],
};
const TIMELINE_READ = {
  ...TIMELINE_READING,
  stamp: "made-up-later",
  waitsOn: null,
  lines: TIMELINE_READING.lines.map((known) => ({
    ...known,
    marks: known.marks.filter((mark) => mark !== "running"),
  })),
};

const TIMELINE_WITH_EARLIER = timeline({
  ...WORK_DONE,
  lines: TIMELINE_IN_WORK.lines,
  earlier: "made-up-cursor",
});

const TIMELINE_NOT_KEPT = timeline({
  ...WORK_DONE,
  lines: TIMELINE_IN_WORK.lines,
  callsNotKept: 40,
});

const TIMELINE_MARKS = timeline({
  calls: { edits: 1, commands: 3, readsAndSearches: 0, others: 0 },
  lines: [
    line(12, "command", "Count the cards of every drawer", {
      command: { text: "cards count --all" },
      marks: ["interrupted"],
    }),
    line(9, "command", "Remove the old index", {
      command: { text: "rm -r index.old" },
      marks: ["denied"],
    }),
    line(6, "edit", "edited a file", {
      file: "src/cards.py",
      marks: ["refused"],
    }),
  ],
});

const NO_AGENTS = {
  stamp: "made-up",
  sum: 0,
  helpers: 0,
  atLeast: [],
  coordinatingAgents: 0,
  agentsOfTasks: 0,
};

/* The plan of `WORK_PHASES` with its second task done. */
const WORK_PHASES_MOVED = [
  {
    ...WORK_PHASES[0],
    tasks: WORK_PHASES[0].tasks.map((known) =>
      known.id === 2
        ? { ...known, status: "completed", completedAt: ago({ minutes: 1 }) }
        : known,
    ),
  },
];

/* ---------- scenes ---------- */

/* `board` is the made-up board a scene is taken on, `hash` the address on it, `ready` what has to
   be on the page before anything else happens, and `steps` what is then done, in order.
   The page is arranged as `desk` in a window from 900 px wide, else as `phone`. A scene with
   `arrangements` is taken only in those, and a step with `in` is done only in those, a step with
   `ifShown` only where what it clicks is shown; anything else that is missing fails the picture.
   The step `show` only waits for what it names.
   `window` pictures the window alone, for a view that is fitted to it. `atEnd` shows the end of
   what scrolls by itself, the column of the desk or the pane of a phone, instead of its beginning.
   With a phone's arrangement the document is as long as the window, so a picture shows one window
   of the pane: its beginning, its end with `atEnd`, or with `scrolled` that share of the way down.
   With `centred` it is instead scrolled until what that names stands in its middle, which holds at
   any size.
   What a throwaway board cannot get into is told to the page alone: `added` is what `GET /api/board`
   answers besides (`starting`, and by session fields and items), `answers` what other addresses
   answer (a list is answered in turn, its last entry from then on, and `never` leaves a request
   waiting), `silent` those that never answer, and `cutOff` those that cannot be reached. With
   `keptFor` the device holds the board as it was read that many minutes ago, and `withoutScript`
   leaves the page as it is before its script runs. The step `lose` cuts the page off the board. The
   step `reveal` brings what it names to the top of what scrolls around it, `rewind` scrolls a box
   that scrolls by itself to its beginning, and `scroll` scrolls what scrolls what it names by
   `share` of the way. The step `ask` has the page ask again as one that comes back into sight does,
   `plan` writes a session's plan anew, and `keyboard` leaves what a phone's on-screen keyboard would
   of the window, after which `focused` keeps the focus where the steps left it. It is given as the
   visible viewport's `height` and `top`, as the pixels it `covers` (a number, or one by the window)
   with that `top`, or as what a stand-in keyboard does next: `scrollsTo`, `scrollsDocumentTo`,
   `movesSilentlyAfter` milliseconds to `top`, or `closes`.
   A scene with `standIn` is pictured as its steps left it: nothing is scrolled back and the page is
   not told of the window's size again, either of which would move what the keyboard left behind.
   Where the visible viewport, the sheet and its field are is printed with each of its pictures.
   `stored` is what the browser has stored before the page loads, or what gives it for the window's
   size, `properties` the custom properties set on the page's root, `permission` what it says of
   notifications, and `contrast` how much contrast it asks for. `hover` names what the pointer
   rests on in the picture; without it the pointer is over nothing that was pressed.
   The step `hold` presses what it names and moves it `by` pixels to the side without letting go;
   the picture is then taken with the pointer still down. With `ifShown`, a `click` or `hold` is left
   out where what it names is not shown. The step `hangUp` loses the terminal's connection, refuses
   every further one and waits until the page holds what it names, shown or not.
   A scene's `terminal` has the `output` of routeTerminals() and, where it keeps one, its `size`. */
const TO_THE_LIST = { click: "#sessions-back", in: ["phone"] };
/* A desk too narrow for three panes starts with the sessions as a rail. */
const OPEN_THE_SESSIONS = { click: "#sessions-open", ifShown: true };
/* The bar names the session where it stands, the header elsewhere. */
const SESSION_SHOWN = "#bar-name:visible, #session h1:visible";
/* What says that the host is away: a desk's note, or a line of a phone's bar. */
const AWAY_SHOWN =
  "#note:not(:empty):visible, #bar-note:visible, #bar-away:visible";
const SILENCED_SHOWN =
  '#phone-bar [aria-label="silenced"]:visible, #session h1 [aria-label="silenced"]:visible';

const WORK_ADDRESS = "api/sessions/shelving/initiative/phases/1";
const ACTIVITY_BLOCK = '#opened-row .step-work:has(h3:text-is("Activity"))';
const TIMELINE_BLOCK = '#opened-row .step-work:has(h3:has-text("Timeline"))';
const TIMELINE_BOX = "#opened-row .timeline-box";
const CHANGES_HEAD = "#opened-row .changes-head";

/* The group of the completed phases, where it is folded. */
const OPEN_THE_COMPLETED = {
  click: '#initiative-completed-toggle[aria-expanded="false"]',
  ifShown: true,
};

/* In a window 1400 px wide the two halves share 1118 px: the window less the sessions list's
   264 px and two handles of 9 px. The Overview's 380 px are 0.3399 of that. */
const NARROW_PANE = { "agent-board.split": "0.3399" };

/* A share that no window gives whole, so the divider stands as far as it goes. */
const NARROW_TERMINAL = { "agent-board.split": "0.95" };

/* The split that leaves the Control pane about `control` pixels, in a window where the sessions
   list is open at its width without a stored one. */
const splitFor =
  (control) =>
  ({ width }) => {
    const sessions = width >= 1300 ? 264 : 236;
    const halves = width - sessions - 2 * 9;
    return { "agent-board.split": ((halves - control) / halves).toFixed(4) };
  };

/* A live session with items, an initiative and its terminal beside them, at a desk. */
const terminalPaneScene = (
  name,
  { stored, properties, place = "", steps = [] },
) => ({
  name,
  board: "kinds",
  hash: `loans${place}`,
  ready: SESSION_SHOWN,
  stored,
  properties,
  terminal: DRAWN_TERMINAL,
  arrangements: ["desk"],
  steps: [
    { show: "#terminal-frame .xterm-rows" },
    { show: '.message-box[data-place="control"] .message-text' },
    ...steps,
  ],
  window: true,
});

const TERMINAL_PANE_SCENES = [
  terminalPaneScene("narrow-terminal", { stored: NARROW_TERMINAL }),
  terminalPaneScene("narrow-terminal-initiative", {
    stored: NARROW_TERMINAL,
    place: "/initiative",
  }),
  terminalPaneScene("narrow-terminal-item-sheet", {
    stored: NARROW_TERMINAL,
    steps: [{ click: "#it-loan-period" }],
  }),
  terminalPaneScene("narrow-terminal-phase-sheet", {
    stored: NARROW_TERMINAL,
    place: "/initiative",
    steps: [{ click: '[data-step$="/phase/4"]' }],
  }),
  terminalPaneScene("narrow-terminal-no-sessions", {
    stored: { ...NARROW_TERMINAL, "agent-board.sessions-pane": "closed" },
  }),
  terminalPaneScene("default-terminal", {}),
  terminalPaneScene("default-terminal-no-sessions", {
    stored: { "agent-board.sessions-pane": "closed" },
  }),
  terminalPaneScene("terminal-500", { stored: splitFor(500) }),
  terminalPaneScene("terminal-650", { stored: splitFor(650) }),
  terminalPaneScene("narrow-terminal-large-text", {
    stored: NARROW_TERMINAL,
    properties: { "--term-size": "16px" },
  }),
  terminalPaneScene("narrow-terminal-held", {
    steps: [{ hold: "#divider", by: 160 }],
  }),
];

const answered = (body) => ({ GET: { body } });
const OUT_OF_ORDER = { status: 500, body: { error: "out of order" } };

const taskAnswers = (number, told, changes) => ({
  [`${WORK_ADDRESS}/tasks/${number}/timeline`]: answered(told),
  ...(changes && {
    [`${WORK_ADDRESS}/tasks/${number}/changes`]: answered(changes),
  }),
});

const PHASE_ANSWERS = {
  [`${WORK_ADDRESS}/agents`]: answered(PHASE_AGENTS),
  [`${WORK_ADDRESS}/changes`]: answered(PHASE_CHANGES),
};

const OPEN_THE_TASKS = {
  click: '[aria-label="Tasks of phase 1"][aria-expanded="false"]',
  ifShown: true,
};
const openTask = (number) => [
  OPEN_THE_TASKS,
  { click: `[data-step$="/phase/1/task/${number}"]` },
];
const UNFOLD_CHANGES = [
  { click: `${CHANGES_HEAD} button` },
  { reveal: CHANGES_HEAD },
];

/* A sheet of the session with the plan of `WORK_PHASES`. */
const sheetScene = (name, answers, steps) => ({
  name,
  board: "work",
  hash: "shelving/initiative",
  ready: SESSION_SHOWN,
  answers,
  steps,
  window: true,
});

/* A scene that presses a copy control gets a made-up clipboard, put into the page before it loads,
   so that a run writes nothing to the clipboard of the machine it runs on. The two seconds in which
   the control says "Copied" run in real time, so the scene fails where the picture came too late. */
const copyingScene = (scene, control) => ({
  ...scene,
  steps: [...scene.steps, { click: control }],
  standInClipboard: true,
  stillShown: `${control}:has-text("Copied")`,
});

const REFERENCE_CONTROL = "#opened-row .sheet-head > .idc";

/* A task's sheet with its activity, its timeline at its foot, and the sheets of the other states. */
const SHEET_SCENES = [
  sheetScene("task-in-work", taskAnswers(2, TIMELINE_IN_WORK), [
    ...openTask(2),
    { reveal: ACTIVITY_BLOCK },
  ]),
  /* Nothing is answered in the server's place: its timeline comes from the events of the hooks. */
  {
    ...sheetScene("task-reported", {}, [
      ...openTask(2),
      { reveal: ACTIVITY_BLOCK },
    ]),
    board: "reported",
  },
  sheetScene("task-described", taskAnswers(2, TIMELINE_IN_WORK), openTask(2)),
  sheetScene("task-timeline-scrolled", taskAnswers(2, TIMELINE_LONG), [
    ...openTask(2),
    { reveal: TIMELINE_BLOCK },
    { rewind: TIMELINE_BOX },
    { click: `${TIMELINE_BOX} .step-unfold` },
  ]),
  sheetScene("task-helpers", taskAnswers(2, TIMELINE_HELPERS), [
    ...openTask(2),
    { reveal: ACTIVITY_BLOCK },
  ]),
  sheetScene("task-changes", taskAnswers(1, TIMELINE_FINISHED, TASK_CHANGES), [
    ...openTask(1),
    ...UNFOLD_CHANGES,
    { click: '#opened-row .changed-row:has-text("src/cards.py")' },
    { reveal: CHANGES_HEAD },
  ]),
  sheetScene("task-finished", taskAnswers(1, TIMELINE_FINISHED), openTask(1)),
  sheetScene("task-reference", taskAnswers(1, TIMELINE_FINISHED), openTask(1)),
  copyingScene(
    sheetScene(
      "task-reference-copied",
      taskAnswers(1, TIMELINE_FINISHED),
      openTask(1),
    ),
    REFERENCE_CONTROL,
  ),
  sheetScene(
    "task-untied",
    taskAnswers(2, timeline({ tied: false, lastEventAt: undefined })),
    openTask(2),
  ),
  sheetScene(
    "task-not-reporting",
    taskAnswers(
      2,
      timeline({ reports: false, tied: false, lastEventAt: undefined }),
    ),
    openTask(2),
  ),
  sheetScene("task-activity-off", taskAnswers(2, TIMELINE_OFF), [
    ...openTask(2),
    { reveal: ACTIVITY_BLOCK },
  ]),
  sheetScene("phase-agents", PHASE_ANSWERS, [
    { click: '[data-step$="/phase/1"]' },
  ]),
  sheetScene("phase-changes", PHASE_ANSWERS, [
    { click: '[data-step$="/phase/1"]' },
    ...UNFOLD_CHANGES,
  ]),
  sheetScene("phase-changes-by-task", PHASE_ANSWERS, [
    { click: '[data-step$="/phase/1"]' },
    ...UNFOLD_CHANGES,
    { click: "#opened-row .changes-switch" },
    { reveal: CHANGES_HEAD },
  ]),
  /* Its changes are from the working files, so it also says that they are not committed yet. */
  sheetScene(
    "task-changes-changed-since",
    {
      [`${WORK_ADDRESS}/tasks/2/timeline`]: {
        GET: [{ body: TIMELINE_IN_WORK }, { body: TIMELINE_EDITED_SINCE }],
      },
      [`${WORK_ADDRESS}/tasks/2/changes`]: answered(WORKING_CHANGES),
    },
    [
      ...openTask(2),
      ...UNFOLD_CHANGES,
      { ask: true },
      { show: '#opened-row .changes-status:has-text("Changed since")' },
    ],
  ),
  sheetScene(
    "task-changes-read-in-progress",
    {
      [`${WORK_ADDRESS}/tasks/2/timeline`]: {
        GET: [{ body: TIMELINE_READING }, { body: TIMELINE_READ }],
      },
      [`${WORK_ADDRESS}/tasks/2/changes`]: answered(WORKING_CHANGES),
    },
    [
      ...openTask(2),
      ...UNFOLD_CHANGES,
      { plan: { sid: "shelving", phases: WORK_PHASES_MOVED } },
      {
        show: '#opened-row .changes-status:has-text("Read while it was in progress")',
      },
    ],
  ),
  ...[
    ["task-changes-none", NO_CHANGES],
    ["task-changes-more", MORE_CHANGES],
    ["task-changes-withheld", WITHHELD_CHANGES],
  ].map(([name, changes]) =>
    sheetScene(name, taskAnswers(1, TIMELINE_FINISHED, changes), [
      ...openTask(1),
      ...UNFOLD_CHANGES,
    ]),
  ),
  sheetScene(
    "task-changes-failed",
    {
      ...taskAnswers(1, TIMELINE_FINISHED),
      [`${WORK_ADDRESS}/tasks/1/changes`]: { GET: OUT_OF_ORDER },
    },
    [...openTask(1), ...UNFOLD_CHANGES],
  ),
  sheetScene(
    "phase-changes-reading-again",
    {
      ...PHASE_ANSWERS,
      [`${WORK_ADDRESS}/changes`]: {
        GET: [{ body: PHASE_CHANGES }, { never: true }],
      },
    },
    [
      { click: '[data-step$="/phase/1"]' },
      ...UNFOLD_CHANGES,
      { click: "#opened-row .changes-status button" },
      { show: '#opened-row .changes-status:has-text("Reading the changes")' },
    ],
  ),
  sheetScene("task-timeline-earlier", taskAnswers(2, TIMELINE_WITH_EARLIER), [
    ...openTask(2),
    { reveal: TIMELINE_BLOCK },
    { rewind: TIMELINE_BOX },
  ]),
  /* The earlier lines are asked for at the timeline's own address, the second time it is asked. */
  sheetScene(
    "task-timeline-earlier-failed",
    {
      [`${WORK_ADDRESS}/tasks/2/timeline`]: {
        GET: [{ body: TIMELINE_WITH_EARLIER }, OUT_OF_ORDER],
      },
    },
    [
      ...openTask(2),
      { reveal: TIMELINE_BLOCK },
      { rewind: TIMELINE_BOX },
      { click: "#opened-row .timeline-earlier button" },
      { show: '#opened-row :text("The host did not send them")' },
    ],
  ),
  ...[
    ["task-timeline-not-kept", TIMELINE_NOT_KEPT],
    ["task-timeline-marks", TIMELINE_MARKS],
  ].map(([name, told]) =>
    sheetScene(name, taskAnswers(2, told), [
      ...openTask(2),
      { reveal: TIMELINE_BLOCK },
      { rewind: TIMELINE_BOX },
    ]),
  ),
  sheetScene(
    "phase-no-agents",
    { ...PHASE_ANSWERS, [`${WORK_ADDRESS}/agents`]: answered(NO_AGENTS) },
    [{ click: '[data-step$="/phase/1"]' }],
  ),
  sheetScene(
    "phase-changes-off",
    {
      ...PHASE_ANSWERS,
      [`${WORK_ADDRESS}/changes`]: answered({
        unavailable: { kind: "switchedOff" },
      }),
    },
    [{ click: '[data-step$="/phase/1"]' }, ...UNFOLD_CHANGES],
  ),
  {
    name: "phase-completed",
    board: "main",
    hash: "catalogue/initiative",
    ready: SESSION_SHOWN,
    answers: {
      "api/sessions/catalogue/initiative/phases/1/agents":
        answered(PHASE_AGENTS),
      "api/sessions/catalogue/initiative/phases/1/changes":
        answered(PHASE_CHANGES),
    },
    steps: [
      OPEN_THE_COMPLETED,
      { click: '[data-step$="/phase/1"]' },
      ...UNFOLD_CHANGES,
    ],
    window: true,
  },
  ...UNAVAILABLE.map((unavailable) =>
    sheetScene(
      ["unavailable", unavailable.kind, unavailable.reason]
        .filter(Boolean)
        .join("-"),
      taskAnswers(1, TIMELINE_FINISHED, { unavailable }),
      [...openTask(1), ...UNFOLD_CHANGES],
    ),
  ),
];

/* Sentences of the server that are too long for one line of a phone's rows, warnings among them. */
const ROW_SENTENCES = {
  name: "rows-with-sentences",
  board: "sentences",
  hash: "catalogue/initiative",
  ready: SESSION_SHOWN,
  steps: [{ unfold: true }],
};

/* The sessions list with a row of every kind, the ended ones unfolded. */
function kindsScene(name, { steps = [], ...more } = {}) {
  return {
    name,
    board: "kinds",
    hash: "loans",
    ready: SESSION_SHOWN,
    added: { starting: [STARTING] },
    steps: [
      TO_THE_LIST,
      OPEN_THE_SESSIONS,
      { click: "#ended-toggle" },
      { show: "#tabs" },
      ...steps,
    ],
    window: true,
    ...more,
  };
}

/* A scene of TAGS_BOARD, whose sessions have the session tags `tags`. */
function tagScene(name, { hash = "loans", tags = BOARD_TAGS, ...more } = {}) {
  const sessions = Object.fromEntries(
    Object.entries(tags).map(([sid, tag]) => [sid, { tag }]),
  );
  return {
    name,
    board: "tags",
    hash,
    ready: SESSION_SHOWN,
    added: { sessions },
    window: true,
    ...more,
  };
}

/* The sessions list of TAGS_BOARD, the ended sessions unfolded. */
function tagListScene(name, more) {
  return tagScene(name, {
    steps: [
      TO_THE_LIST,
      OPEN_THE_SESSIONS,
      { click: "#ended-toggle" },
      { show: "#tabs" },
    ],
    ...more,
  });
}

const OPEN_THE_MENU = { click: "#control-menu" };
const TAG_CHOICES = '#tag-actions [role="radiogroup"]';

/* What a desktop viewer of a tagged session is sent, as a test of the session host writes it. */
const TAG_EDGE = JSON.parse(
  fs.readFileSync(
    path.join(REPOSITORY, "web/tests/fixtures/tag-edge.json"),
    "utf8",
  ),
);

/* The page's own terminal standing in for a desktop terminal: it shows the bytes of TAG_EDGE at the
   size they were drawn for, so that the line is on its last row. It is no picture of the user's
   terminal. */
function standInScene(sent, tag) {
  return tagScene(`stand-in-tag-${sent}`, {
    hash: "loans/control",
    ready: "#terminal-frame .xterm-rows",
    tags: { ...BOARD_TAGS, loans: tag },
    terminal: {
      output: TAG_EDGE.sent[sent],
      size: { cols: TAG_EDGE.cols, rows: TAG_EDGE.rows },
    },
  });
}

const TAG_SCENES = [
  tagListScene("session-tags"),
  tagListScene("session-tags-narrow", {
    stored: { "agent-board.sessions": "184" },
    arrangements: ["desk"],
  }),
  tagScene("session-tags-rail", {
    stored: { "agent-board.sessions-pane": "closed" },
    arrangements: ["desk"],
  }),
  tagScene("tag-header"),
  tagScene("tag-header-none", { hash: "catalogue" }),
  ...[
    ["tag-menu", "loans"],
    ["tag-menu-none", "catalogue"],
    ["tag-menu-ended", "rota"],
  ].map(([name, hash]) =>
    tagScene(name, { hash, steps: [OPEN_THE_MENU, { show: TAG_CHOICES }] }),
  ),
  tagScene("tag-menu-failed", {
    answers: {
      "api/sessions/loans/tag": {
        POST: { status: 500, body: { error: "the board cannot be written" } },
      },
    },
    steps: [
      OPEN_THE_MENU,
      { click: `${TAG_CHOICES} [role="radio"]:has-text("Pink")` },
      { show: ".tag-reason" },
    ],
  }),
  ...["sky", "teal", "lime", "pink", "purple"].map((tag) =>
    standInScene(tag, tag),
  ),
  standInScene("full-screen", "teal"),
];

/* ---------- paused and silenced sessions ---------- */

/* A pause as the board tells it: asked `minutes` ago and, once it holds, holding since then. */
function madeUpPause(state, words, minutes, more) {
  const since = ago({ minutes });
  return {
    state,
    words,
    forced: false,
    askedAt: since,
    ...(state === "paused" && { pausedAt: since }),
    ...more,
  };
}

const PAUSED_NOT_RUNNING = madeUpPause(
  "paused",
  "Paused, its Claude Code is not running",
  50,
  { notRunning: true },
);

const SILENCED = { since: ago({ hours: 2 }) };

/* What a browser is told of the sessions of the board `groups` besides what the board holds. */
const PAUSED_SESSIONS = {
  holds: {
    pause: madeUpPause("paused", "Paused", 20, { backgroundRunning: 1 }),
  },
  shelving: { pause: madeUpPause("pausing", "Pausing…", 2) },
  kiosk: {
    pause: madeUpPause("paused", "Paused, working again", 40, {
      workingAgain: { since: ago({ minutes: 1 }) },
    }),
  },
  receipts: { pause: PAUSED_NOT_RUNNING },
  overdue: {
    pause: PAUSED_NOT_RUNNING,
    resuming: { name: null, words: "Resuming…" },
  },
  interlibrary: {
    pause: PAUSED_NOT_RUNNING,
    resumeFailed: {
      reason: "its window did not open",
      words: "Could not be resumed: its window did not open",
    },
  },
  purchases: { pause: madeUpPause("paused", "Paused", 10) },
  donations: { silenced: SILENCED },
  binding: { silenced: SILENCED, tag: "teal" },
};

const PAUSABLE = { pausable: true };

const notLive = (more) => ({
  pausable: false,
  why: "not_live",
  resumable: true,
  location: "host",
  locations: ["host", "cage"],
  directory: "/srv/lending-library",
  ...more,
});

const PAUSE_CONTROLS = {
  ...Object.fromEntries(
    [
      "asking",
      "catalogue",
      "rota",
      "reminders",
      "holds",
      "shelving",
      "kiosk",
      "purchases",
      "donations",
      "binding",
    ].map((sid) => [sid, PAUSABLE]),
  ),
  newsletter: { pausable: false, why: "takes_no_messages" },
  inventory: notLive(),
  receipts: notLive(),
  overdue: notLive({ resumable: false, whyNotResumable: "resuming" }),
  interlibrary: notLive(),
};

/* A scene of the board `groups` with its pauses and silences. `sessions` changes what is told of a
   session, and `controls` what can be done with it. */
function pauseScene(
  name,
  { hash = "asking", sessions, controls, answers, ...more } = {},
) {
  return {
    name,
    board: "groups",
    hash,
    ready: SESSION_SHOWN,
    added: { sessions: { ...PAUSED_SESSIONS, ...sessions } },
    answers: {
      "api/session-controls": answered({
        sessions: { ...PAUSE_CONTROLS, ...controls },
      }),
      ...answers,
    },
    window: true,
    ...more,
  };
}

const TO_THE_SESSIONS = [TO_THE_LIST, OPEN_THE_SESSIONS];
const PAUSE_ALL_ASKED = [...TO_THE_SESSIONS, { click: "#pause-all-open" }];

const PAUSE_ALL_REPORT = {
  asked: [
    { sid: "catalogue", title: "Catalogue migration" },
    { sid: "binding", title: "Book binding orders" },
  ],
  held: [{ sid: "asking", title: "Lending desk: renewals" }],
  notReached: [
    {
      sid: "rota",
      title: "Volunteer rota",
      reason: "it did not answer",
      kind: "not_answering",
    },
    {
      sid: "reminders",
      title: "Reminder e-mails",
      reason: "the board cannot be written",
      kind: "not_saved",
    },
  ],
  leftAlone: { idle: 2, alreadyPaused: 4, cannotBePaused: 1, starting: 0 },
};

/* As long as the launcher makes a name from a directory: 60 characters and a suffix. */
const LONGEST_NAME = `${"overdue-notices-".repeat(4).slice(0, 60)}-999`;
const WINDOW_REFUSED =
  "the terminal's program alacritty is not on the desktop's PATH";
const LONG_SESSION_ID = "0b6f4a2e-93c1-4d57-8a0e-5f21c7d9b384";

/* What a browser is told of the sessions of COUNTED_BOARD besides what the board holds. A session
   that is blocked without a mirrored item has no count. */
const COUNTED_SESSIONS = {
  renewals: { tag: "teal" },
  labels: { mirroredItems: [] },
  holds: { pause: madeUpPause("paused", "Paused", 20) },
  kiosk: { mirroredItems: [], pause: madeUpPause("paused", "Paused", 30) },
  donations: { silenced: SILENCED },
  rota: { pause: madeUpPause("paused", "Paused", 10) },
};

function countedScene(name, more) {
  return {
    name,
    board: "counted",
    hash: "renewals",
    ready: SESSION_SHOWN,
    added: { sessions: COUNTED_SESSIONS },
    window: true,
    ...more,
  };
}

const COUNTED_SCENES = [
  countedScene("counted-rows", {
    steps: [...TO_THE_SESSIONS, { show: "#tabs" }],
  }),
  // The same list from its other end, where it is longer than the window.
  countedScene("counted-rows-end", {
    steps: [
      ...TO_THE_SESSIONS,
      { click: "#ended-toggle" },
      { scroll: "#ended-toggle", share: 1 },
    ],
    scrolled: 1,
  }),
  countedScene("counted-rows-rail", {
    stored: { "agent-board.sessions-pane": "closed" },
    arrangements: ["desk"],
  }),
  countedScene("counted-row-open"),
];

function menuScene(name, hash, shown) {
  return pauseScene(name, {
    hash,
    steps: [OPEN_THE_MENU, { show: shown }],
  });
}

/* The menu after a press for a window, which the server answers with `answer`. */
function windowScene(name, answer) {
  return pauseScene(name, {
    hash: "catalogue",
    answers: { "api/sessions/catalogue/window": { POST: answer } },
    steps: [
      OPEN_THE_MENU,
      { click: "#session-window" },
      { show: "#attach-actions [role=status]" },
    ],
  });
}

function headScene(name, hash, shown, more) {
  return pauseScene(name, { hash, steps: [{ show: shown }], ...more });
}

/* The sheet to resume the ended session `inventory`, with the session locations it offers. */
function resumeSheetScene(name, { locations, location, steps = [] }) {
  return pauseScene(name, {
    hash: "inventory",
    controls: { inventory: notLive({ locations, location }) },
    answers: START_ANSWERS,
    steps: [
      OPEN_THE_MENU,
      { click: "#session-resume-in" },
      ...steps,
      { show: "#resume-form" },
    ],
  });
}

const inResumeForm = (name, value) =>
  `#resume-form label:has(input[name="${name}"]${value ? `[value="${value}"]` : ""})`;

const PAUSE_SCENES = [
  pauseScene("session-groups", {
    steps: [...TO_THE_SESSIONS, { click: "#ended-toggle" }, { show: "#tabs" }],
  }),
  // The same list from its other end, where it is longer than the window.
  pauseScene("session-groups-end", {
    steps: [
      ...TO_THE_SESSIONS,
      { click: "#ended-toggle" },
      { scroll: "#ended-toggle", share: 1 },
    ],
    scrolled: 1,
  }),
  pauseScene("session-groups-rail", {
    stored: { "agent-board.sessions-pane": "closed" },
    arrangements: ["desk"],
  }),
  pauseScene("session-groups-narrow", {
    stored: { "agent-board.sessions": "184" },
    arrangements: ["desk"],
  }),
  pauseScene("session-groups-warned", {
    answers: {
      "api/addresses": answered({
        ...ADDRESS_ANSWERS["api/addresses"].GET.body,
        wildcardConfigured: true,
      }),
    },
    steps: [...TO_THE_SESSIONS, { show: "#board-warnings" }],
  }),
  pauseScene("session-groups-no-controls", {
    answers: {
      "api/session-controls": {
        GET: { status: 404, body: { error: "not found" } },
      },
    },
    steps: [...TO_THE_SESSIONS, { show: "#tabs" }],
  }),
  pauseScene("pause-all-asked", {
    steps: [...PAUSE_ALL_ASKED, { show: "#pause-all-question" }],
  }),
  pauseScene("pause-all-report", {
    answers: { "api/pauses": { POST: { body: PAUSE_ALL_REPORT } } },
    steps: [
      ...PAUSE_ALL_ASKED,
      { click: '#pause-all-question button:text-is("Pause")' },
      { show: "#pause-all-report" },
    ],
  }),
  // Every working session is paused already, so there is none left to ask.
  pauseScene("pause-all-none", {
    sessions: {
      catalogue: { pause: madeUpPause("paused", "Paused", 8) },
      binding: { pause: madeUpPause("paused", "Paused", 8) },
    },
    steps: [...TO_THE_SESSIONS, { show: "#pause-all-open" }],
  }),
  menuScene("menu-running", "binding", "#session-pause"),
  menuScene("menu-pausing", "shelving", "#session-force-pause"),
  menuScene("menu-paused", "holds", "#session-resume"),
  menuScene("menu-not-pausable", "newsletter", "#pause-actions p.entry-says"),
  menuScene("menu-ended", "inventory", "#session-resume-in"),
  menuScene("menu-give-up", "receipts", "#end-session"),
  menuScene("menu-attach", "catalogue", "#session-attach"),
  pauseScene("menu-attach-long", {
    hash: "catalogue",
    sessions: { catalogue: { name: LONGEST_NAME } },
    steps: [OPEN_THE_MENU, { show: "#session-attach" }],
  }),
  pauseScene("menu-attach-failed", {
    hash: "catalogue",
    answers: {
      "api/sessions/catalogue/window": {
        POST: { status: 503, body: { error: WINDOW_REFUSED } },
      },
    },
    steps: [
      OPEN_THE_MENU,
      { click: "#session-window" },
      { show: `text=${WINDOW_REFUSED}` },
    ],
  }),
  windowScene("menu-attach-opening", { never: true }),
  windowScene("menu-attach-opened", {
    body: {
      window: {
        outcome: "opened",
        output: "DP-3",
        workspace: "7",
        newWorkspace: true,
        says: "A window opened on workspace 7 of DP-3",
      },
    },
  }),
  windowScene("menu-attach-waiting-window", {
    body: {
      window: {
        outcome: "waiting",
        says: "A window opened, but the monitors are powered off, so it has no workspace of its own; it will appear on the workspace a monitor shows when the monitors come on",
      },
    },
  }),
  windowScene("menu-attach-already-open", {
    body: {
      window: {
        outcome: "alreadyOpen",
        says: "A window the board opened for this session is still open on the desktop; no other was opened",
      },
    },
  }),
  // An id as long as Claude's own, which the made-up ids of the boards are not.
  pauseScene("menu-session-id", {
    hash: LONG_SESSION_ID,
    sessions: { catalogue: { id: LONG_SESSION_ID } },
    controls: { [LONG_SESSION_ID]: PAUSABLE },
    steps: [
      OPEN_THE_MENU,
      { show: "#session-id-actions" },
      // A phone's sheet is taller than its screen, and scrolls by itself.
      { reveal: "#session-id-actions", in: ["phone"] },
    ],
  }),
  headScene("head-paused", "holds", "#head-resume"),
  headScene("head-resuming", "overdue", "#session .state-label"),
  headScene("head-resume-failed", "interlibrary", "#session .state-label"),
  headScene("head-ended", "inventory", "#head-resume"),
  headScene("head-no-record", "inventory", "#session-id-copy", {
    controls: {
      inventory: notLive({ resumable: false, whyNotResumable: "no_record" }),
    },
  }),
  headScene("head-still-running", "inventory", "#session p.no-terminal", {
    controls: {
      inventory: notLive({ resumable: false, whyNotResumable: "running" }),
    },
  }),
  headScene("head-silenced", "donations", SILENCED_SHOWN),
  resumeSheetScene("resume-sheet", {
    locations: ["host", "cage"],
    location: "host",
  }),
  resumeSheetScene("resume-sheet-cage", {
    locations: ["host", "cage"],
    location: "host",
    steps: [
      { click: inResumeForm("resume-location", "cage") },
      { show: inResumeForm("resume-mode") },
    ],
  }),
  resumeSheetScene("resume-sheet-one", {
    locations: ["cage"],
    location: "cage",
  }),
  resumeSheetScene("resume-sheet-no-window", {
    locations: ["host", "cage"],
    location: "host",
    steps: [{ click: "#resume-window" }],
  }),
];

/* A phone's keyboard by its height, a tablet's by its share of the window. */
const usualKeyboard = ({ width, height }) =>
  Math.min(width, height) < 600 ? 260 : Math.round(0.4 * height);
const KEYBOARD_UP = { keyboard: { covers: usualKeyboard, top: 0 } };
const KEYBOARD_CLOSES = { keyboard: { closes: true } };

const ANSWER_TYPED = [
  { click: "#it-loan-period" },
  {
    fill: "#ans-loan-period",
    text: "Five weeks, six in summer, and one renewal more for members who live outside the town",
  },
];

const keyboardScene = (name, steps, more) => ({
  name: `stand-in-keyboard-${name}`,
  board: "main",
  hash: "loans",
  ready: SESSION_SHOWN,
  steps,
  standIn: true,
  window: true,
  ...more,
});

const typingScene = (name, steps, more) =>
  keyboardScene(name, [...ANSWER_TYPED, ...steps], {
    focused: true,
    ...more,
  });

const STAND_IN_KEYBOARD_SCENES = [
  typingScene("before", [], { focused: false }),
  typingScene("top", [KEYBOARD_UP]),
  typingScene("moved", [
    KEYBOARD_UP,
    { keyboard: { scrollsDocumentTo: 100 } },
    { keyboard: { scrollsTo: 100 } },
  ]),
  typingScene("short", [{ keyboard: { height: 300, top: 0 } }]),
  typingScene("low", [{ keyboard: { height: 180, top: 0 } }]),
  typingScene("low-send", [
    { keyboard: { height: 180, top: 0 } },
    { scroll: "#sub-loan-period", share: 1 },
  ]),
  typingScene("floating", []),
  typingScene("closed", [KEYBOARD_UP, KEYBOARD_CLOSES]),
  keyboardScene("list-before", []),
  keyboardScene("list-after", [
    ...ANSWER_TYPED,
    KEYBOARD_UP,
    { keyboard: { movesSilentlyAfter: 100, top: 100 } },
    { keyboard: { scrollsDocumentTo: 100 } },
    { click: "#opened-row .sheet-close" },
    KEYBOARD_CLOSES,
  ]),
  keyboardScene(
    "report",
    [
      { click: "#it-renewal-notes" },
      { click: "#rep-renewal-notes" },
      { fill: "#ans-renewal-notes", text: "Ask for the e-mail address too" },
      KEYBOARD_UP,
    ],
    { board: "working", focused: true },
  ),
  // An action has no field, so its sheet is to stand as it did.
  keyboardScene("action", [{ click: "#it-shelf-codes" }, KEYBOARD_UP]),
];

/* What `added` tells the page of items, given by session and item. */
const addedItems = (bySession) => ({
  sessions: Object.fromEntries(
    Object.entries(bySession).map(([sid, items]) => [sid, { items }]),
  ),
});

/* A scene of READ_BOARD. */
function readScene(name, { hash = "renewals", steps = [], ...more } = {}) {
  return {
    name,
    board: "read",
    hash,
    ready: SESSION_SHOWN,
    added: addedItems(READ_AT),
    steps,
    ...more,
  };
}

const OPEN_THE_READ_REPORTS = { click: "#read-reports-toggle" };
const OPEN_THE_FINISHED_ITEMS = { click: "#finished-items-toggle" };
const OPEN_THE_CLOSED_PRS = { click: "#finished-prs-toggle" };
const SHOW_THE_OLDER_REPORTS = {
  click: '#items-read-reports button:has-text("Show 2 more")',
};

/* The sheet of the report that was replied to, `shows` being what is waited for in it. */
function readSheetScene(name, shows, answers) {
  return readScene(name, {
    answers,
    steps: [
      OPEN_THE_READ_REPORTS,
      { click: "#it-renewal-notes" },
      { show: `#opened-row ${shows}` },
    ],
    window: true,
  });
}

const READ_TEXT_ADDRESS = "api/sessions/renewals/items/renewal-notes";

const READ_SCENES = [
  readScene("read-reports-closed"),
  readScene("read-reports-open", { steps: [OPEN_THE_READ_REPORTS] }),
  readScene("read-reports-all", {
    steps: [OPEN_THE_READ_REPORTS, SHOW_THE_OLDER_REPORTS],
  }),
  readSheetScene("read-report-opened", ".report-text"),
  readSheetScene("read-report-loading", '[role="status"]:has-text("Loading")', {
    [READ_TEXT_ADDRESS]: { GET: { never: true } },
  }),
  readSheetScene("read-report-failed", 'button:has-text("Try again")', {
    [READ_TEXT_ADDRESS]: { GET: OUT_OF_ORDER },
  }),
  readScene("read-reports-ended", {
    hash: "holds",
    steps: [OPEN_THE_READ_REPORTS],
  }),
  readScene("read-reports-only", {
    hash: "receipts",
    steps: [OPEN_THE_READ_REPORTS],
  }),
  readScene("read-reports-only-list", {
    hash: "receipts",
    // Only a phone keeps the sessions on a page of their own.
    arrangements: ["phone"],
    steps: [TO_THE_LIST, OPEN_THE_SESSIONS, { show: "#tabs" }],
    window: true,
  }),
  readScene("read-reports-search", {
    steps: [
      { fill: "#q", text: "beekeeping" },
      { show: "text=The texts of read reports are not searched." },
    ],
  }),
];

const NO_DESKTOP =
  "no desktop session is reachable: the user manager's environment has neither " +
  "WAYLAND_DISPLAY nor DISPLAY";
const NO_DESKTOP_ANSWERS = {
  ...START_ANSWERS,
  "api/start": {
    ...START_ANSWERS["api/start"],
    ...answered({ ...START_OFFER, available: false, reason: NO_DESKTOP }),
  },
};
const SWITCH_THE_WINDOW_OFF = { click: "#start-window" };

function startFormScene(name, { answers = START_ANSWERS, steps = [] } = {}) {
  return {
    name,
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    answers,
    steps: [TO_THE_LIST, { click: "#start-open" }, ...steps],
    window: true,
  };
}

/* A scene of FOLDS_BOARD, by default the end of the session that has all three folds. */
function foldsScene(name, { hash = "overdue", steps = [], ...more } = {}) {
  return {
    name,
    board: "folds",
    hash,
    ready: SESSION_SHOWN,
    added: addedItems(FOLDS_CLOSED_AT),
    steps,
    atEnd: true,
    ...more,
  };
}

const OPEN_ALL_THE_FOLDS = [
  OPEN_THE_READ_REPORTS,
  OPEN_THE_FINISHED_ITEMS,
  OPEN_THE_CLOSED_PRS,
];

const FOLDS_SCENES = [
  foldsScene("finished-folds-closed"),
  foldsScene("finished-folds-reports", { steps: [OPEN_THE_READ_REPORTS] }),
  foldsScene("finished-folds-items", { steps: [OPEN_THE_FINISHED_ITEMS] }),
  foldsScene("finished-folds-prs", { steps: [OPEN_THE_CLOSED_PRS] }),
  foldsScene("finished-folds-two", {
    steps: [OPEN_THE_READ_REPORTS, OPEN_THE_FINISHED_ITEMS],
    centred: "#finished-items-toggle",
  }),
  foldsScene("finished-folds-all", { steps: OPEN_ALL_THE_FOLDS }),
  foldsScene("finished-folds-all-middle", {
    steps: OPEN_ALL_THE_FOLDS,
    centred: "#read-reports-toggle",
  }),
  foldsScene("finished-folds-only-reports", {
    hash: "donations",
    atEnd: false,
  }),
  foldsScene("finished-folds-only-items", {
    hash: "stocktake",
    atEnd: false,
  }),
  foldsScene("finished-folds-search", {
    steps: [{ fill: "#q", text: "reminder" }],
    atEnd: false,
  }),
];

/* A scene of the board `places`. */
const placeScene = (name, hash, more) => ({
  name,
  board: "places",
  hash,
  ready: SESSION_SHOWN,
  ...more,
});

const PLACE_TAB_SCENES = [
  placeScene("place-tabs-items", "bookings"),
  placeScene("place-tabs-initiative", "bookings/initiative"),
  placeScene("place-tabs-control", "bookings/control", {
    ready: "#terminal-frame .xterm-rows",
    window: true,
  }),
  placeScene("place-tabs-silenced", "bookings", {
    ready: SILENCED_SHOWN,
    added: { sessions: { bookings: { silenced: SILENCED } } },
  }),
  placeScene("place-tabs-hovered", "bookings", { hover: "#place-initiative" }),
  placeScene("place-tabs-none", "periodicals"),
];

const OVERVIEW_BOX = '.message-box[data-place="overview"]';
/* A desk has the box of the Overview only while the Control view is closed. */
const CONTROL_CLOSED = { "agent-board.terminal": "closed" };

const messageBoxScene = (name, more) => ({
  name,
  board: "main",
  hash: "loans",
  ready: SESSION_SHOWN,
  stored: CONTROL_CLOSED,
  added: { sessions: { loans: { takesMessages: true } } },
  window: true,
  ...more,
});

/* A scene of what only a phone has: the message button, and the box that it opens. */
const messageRowScene = (name, more) =>
  messageBoxScene(name, { arrangements: ["phone"], ...more });

/* A desk's box stands without being asked for. */
const OPEN_MESSAGE_BOX = { click: "#message-button", in: ["phone"] };
const CLOSE_MESSAGE_BOX = { click: ".message-close", in: ["phone"] };

const typeMessage = (text) => ({
  fill: `${OVERVIEW_BOX} .message-text`,
  text,
});
const SEND_MESSAGE = [
  typeMessage(
    "Count the returns of the week before you close the list, and write down " +
      "which branch still has books of ours that nobody has asked for",
  ),
  { click: `${OVERVIEW_BOX} .message-send` },
];

/* The sent message is then told to be in `state`. */
const sentAs = (state) => ({
  added: {
    sessions: {
      loans: { takesMessages: true, messages: [{ id: "mshown", state }] },
    },
  },
  answers: {
    "api/sessions/loans/messages": { POST: { body: { id: "mshown" } } },
  },
});
const SHOWN_AS = (state) => ({
  show: `li.sent-message[data-state="${state}"]`,
});

/* The row under a list long enough to scroll behind it. */
const longListScene = (name, more) =>
  messageRowScene(name, {
    board: "many",
    hash: MANY_SHOWN,
    added: { sessions: { [MANY_SHOWN]: { takesMessages: true } } },
    ...more,
  });

/* Stills of the motion that a press of `press` starts, at the times `at` in milliseconds. */
const motionScene = (name, press, at, steps = []) =>
  messageRowScene(name, { steps, focused: true, frames: { press, at } });

const MESSAGE_BOX_SCENES = [
  messageBoxScene("message-box"),
  longListScene("message-row-middle", { scrolled: 0.5 }),
  longListScene("message-row-end", { atEnd: true }),
  messageRowScene("message-box-open", {
    steps: [OPEN_MESSAGE_BOX],
    focused: true,
  }),
  // The field has the height of its lines only while the focus is in it.
  messageRowScene("message-box-lines", {
    ...sentAs("sending"),
    steps: [
      OPEN_MESSAGE_BOX,
      ...SEND_MESSAGE,
      SHOWN_AS("sending"),
      typeMessage("List the overdue,\nwho has a note,\nand what to ask"),
    ],
    focused: true,
  }),
  messageBoxScene("message-box-unconfirmed", {
    ...sentAs("unconfirmed"),
    steps: [OPEN_MESSAGE_BOX, ...SEND_MESSAGE, SHOWN_AS("unconfirmed")],
  }),
  messageBoxScene("message-box-keyboard", {
    arrangements: ["phone"],
    steps: [OPEN_MESSAGE_BOX, KEYBOARD_UP],
    standIn: true,
    focused: true,
  }),
  messageRowScene("message-mark-draft", {
    steps: [
      OPEN_MESSAGE_BOX,
      typeMessage("Ask the branches for their counts"),
      CLOSE_MESSAGE_BOX,
    ],
  }),
  messageRowScene("message-mark-failed", {
    answers: {
      "api/sessions/loans/messages": {
        POST: { status: 409, body: { error: "The session did not take it." } },
      },
    },
    steps: [
      OPEN_MESSAGE_BOX,
      ...SEND_MESSAGE,
      SHOWN_AS("failed"),
      CLOSE_MESSAGE_BOX,
    ],
  }),
  messageBoxScene("message-box-sheet", {
    steps: [{ click: "#it-loan-period" }],
  }),
  messageBoxScene("message-box-terminal-open", {
    stored: undefined,
    terminal: DRAWN_TERMINAL,
    arrangements: ["desk"],
    // By touch the key row stands there only while the focus is in the view.
    steps: [{ click: '.message-box[data-place="control"] .message-text' }],
    focused: true,
  }),
  messageBoxScene("message-box-none", {
    added: { sessions: { loans: { takesMessages: false } } },
    steps: [{ show: ".overview-foot-line", in: ["desk"] }],
  }),
  messageRowScene("message-box-none-open", {
    added: { sessions: { loans: { takesMessages: false } } },
    steps: [OPEN_MESSAGE_BOX],
  }),
  motionScene("message-motion-open", "#message-button", [0, 60, 120, 180, 240]),
  motionScene(
    "message-motion-close",
    ".message-close",
    [0, 60, 120, 180],
    [OPEN_MESSAGE_BOX],
  ),
];

const PLACE_SHOWN = "#deploys-hub";
const ITEM_DEPLOY = '#opened-row button:text-is("Deploy")';
const SEND_DEPLOY = '#deploy-form button:text-is("Deploy")';
const LONG_NOTE =
  "Merge after the catalogue one. ".repeat(15) + "Then wait for me.";

/* The sessions list with the row of the deploys. */
function deploysRowScene(name, board, more) {
  return {
    name,
    board,
    hash: "loans",
    ready: SESSION_SHOWN,
    steps: [TO_THE_LIST, OPEN_THE_SESSIONS, { show: "#deploys-row" }],
    window: true,
    ...more,
  };
}

const placeOfDeploys = (name, board, more) => ({
  name,
  board,
  hash: "deploys",
  ready: PLACE_SHOWN,
  ...more,
});

/* The sheet of an offered pull request's item, and what is done in it. */
const pressScene = (name, steps, more) => ({
  name,
  board: "deploys-running",
  hash: "loans",
  ready: SESSION_SHOWN,
  steps: [{ click: "#it-renewal-pr" }, ...steps],
  window: true,
  ...more,
});

const HUB_LINES = [
  "none",
  "needing",
  "starting",
  "running",
  "declared",
  "failed",
  "cannot",
];

const DEPLOYS_SCENES = [
  deploysRowScene("deploys-row", "deploys-full"),
  deploysRowScene("deploys-row-plain", "deploys-quiet"),
  deploysRowScene("deploys-row-chosen", "deploys-full", {
    hash: "deploys",
    ready: PLACE_SHOWN,
  }),
  placeOfDeploys("deploys-full", "deploys-full"),
  ...HUB_LINES.map((state) =>
    placeOfDeploys(
      `deploys-hub-${state}`,
      state === "running" ? "deploys-running" : `deploys-hub-${state}`,
    ),
  ),
  pressScene("deploys-press-item", [{ show: ITEM_DEPLOY }]),
  pressScene("deploys-press-form", [{ click: ITEM_DEPLOY }]),
  pressScene("deploys-press-form-long", [
    { click: ITEM_DEPLOY },
    { fill: "#deploy-form-note", text: LONG_NOTE },
  ]),
  pressScene(
    "deploys-press-refused",
    [{ click: ITEM_DEPLOY }, { click: SEND_DEPLOY }],
    {
      // The board is told nothing, so the scenes after this one find the queue as it was.
      answers: {
        "api/deploy-requests": {
          POST: {
            status: 409,
            body: {
              error:
                "deploy-queue.json in the private directory cannot be used, so nothing can be deployed from the board; the board leaves it as it is and its log says why; mend it or move it away, then restart the board server",
            },
          },
        },
      },
    },
  ),
  {
    name: "deploys-held",
    board: "deploys-running",
    hash: `deploys/${deployId("lending-library", 38)}`,
    ready: "#deploy-entry",
    window: true,
  },
  placeOfDeploys("deploys-note-unread", "deploys-unread"),
  {
    name: "deploys-hub-session",
    board: "deploys-running",
    hash: "hub",
    ready: "#hub-deploys",
  },
  {
    name: "deploys-empty",
    board: "deploys-empty",
    hash: "deploys",
    ready: "#deploys-place .empty:text-is('Nothing is queued')",
  },
  {
    name: "deploys-reading",
    board: "deploys-empty",
    hash: "deploys",
    ready: "#deploys-place .empty:text-is('Reading the deploys…')",
    silent: ["api/deploys"],
  },
  {
    name: "deploys-unchanged",
    board: "deploys-unchanged",
    hash: "loans",
    ready: SESSION_SHOWN,
  },
  placeOfDeploys("deploys-followed-rows", "deploys-followed"),
  placeOfDeploys("deploys-followed-disagrees", "deploys-followed-disagrees"),
  placeOfDeploys("deploys-followed-limit", "deploys-followed-limit"),
  placeOfDeploys("deploys-followed-no-login", "deploys-followed-no-login", {
    ready: "#deploys-place .hint:has-text('no login')",
  }),
  placeOfDeploys("deploys-followed-deployed", "deploys-followed-deployed", {
    steps: [{ click: "#deploys-deployed-toggle" }],
  }),
  ...[
    ["runs", "shelf-map", 16, "deploys-followed-entries"],
    ["long-job", "catalogue-search", 62, "deploys-followed-entries"],
    ["first", "opening-hours", 3, "deploys-followed-entries"],
    ["guess", "lending-library", 42, "deploys-followed"],
  ].map(([what, repo, number, board]) => ({
    name: `deploys-followed-entry-${what}`,
    board,
    hash: `deploys/${deployId(repo, number)}`,
    ready: "#deploy-entry",
    window: true,
  })),
  placeOfDeploys("deploys-followed-off", "deploys-followed-off"),
  {
    name: "deploys-told-entry",
    board: "deploys-told",
    hash: `deploys/${deployId("shelf-map", 16)}`,
    ready: "#deploy-entry",
    steps: [{ reveal: "#deploy-entry li:has-text('Ready to merge')" }],
    window: true,
  },
  placeOfDeploys("deploys-needs-hub", "deploys-needs-hub"),
  placeOfDeploys("deploys-waited-for", "deploys-told", {
    centred: "#deploys-followed",
  }),
];

const CONTROL_FIELD = '.message-box[data-place="control"] .message-text';
/* By touch a desk shows the key row only while the focus is in the Control view. */
const FOCUS_CONTROL_ON_A_DESK = { click: CONTROL_FIELD, in: ["desk"] };

/* The key row in the states that need more than the Control view opened. With a mouse there is no
   row. */
const keyRowScene = (name, more) => ({
  name,
  board: "main",
  hash: "loans/control",
  ready: "#terminal-frame .xterm-rows",
  focused: true,
  window: true,
  ...more,
});

const KEY_ROW_SCENES = [
  keyRowScene("keys-keyboard", {
    steps: [{ click: CONTROL_FIELD }, KEYBOARD_UP],
    standIn: true,
  }),
  keyRowScene("keys-held", {
    steps: [
      FOCUS_CONTROL_ON_A_DESK,
      { hold: '#key-row button[aria-label="Enter"]', by: 0, ifShown: true },
    ],
  }),
  // No key can be pressed while the session is ending, which the unanswered request keeps it at.
  keyRowScene("keys-off", {
    answers: { "api/sessions/loans/ending": { POST: { never: true } } },
    steps: [
      { click: "#control-menu" },
      { click: "#end-session" },
      { click: "#end-confirm" },
      { press: "Escape" },
      // Off the menu's button and into the view. The message box is off too, so by the terminal.
      { click: "#terminal-frame" },
    ],
  }),
  keyRowScene("keys-keyboard-held", {
    steps: [
      { click: CONTROL_FIELD },
      KEYBOARD_UP,
      { hold: '#key-row button[aria-label="Enter"]', by: 0, ifShown: true },
    ],
    standIn: true,
  }),
  // A lost connection leaves the message field usable, so the keyboard stays open.
  keyRowScene("keys-keyboard-off", {
    steps: [
      { click: CONTROL_FIELD },
      KEYBOARD_UP,
      { hangUp: "#key-row button:disabled" },
    ],
    standIn: true,
  }),
];

/* ---------- the usage and the machine ---------- */

/* What the sessions of a board use: CPU percentage and GiB. */
const USE_OF_MAIN = {
  catalogue: [64, 3.2],
  loans: [3, 0.9],
  releases: [12, 1.4],
  reminders: [0, 0.6],
  newsletter: [1, 0.4],
};
const USE_OF_GROUPS = {
  asking: [3, 0.9],
  catalogue: [100, 12],
  holds: [27, 2.1],
  shelving: [8, 1],
  purchases: [100, 1.2],
  binding: [100, 14],
  donations: [0, 0.5],
};
const USE_OF_ERRORS = {
  fines: [2, 1.1],
  renewals: [100, 12.4],
  imports: [1, 0.7],
  holds: [0, 0.6],
  donations: [14, 1.9],
  rota: [3, 0.8],
};

const usageAnswers = (usage, machine = machineOf(USE_OF_MAIN)) => ({
  "api/usage": answered(usage),
  "api/machine": answered(machine),
});

/* What a browser is told of the sessions of the board `errors` besides what the board holds. */
const ERROR_SESSIONS = {
  holds: { pause: madeUpPause("paused", "Paused", 10) },
  donations: { silenced: SILENCED },
};

function errorScene(name, more) {
  return {
    name,
    board: "errors",
    hash: "fines",
    ready: SESSION_SHOWN,
    added: { sessions: ERROR_SESSIONS },
    answers: usageAnswers(ONE_ACTIVE, machineOf(USE_OF_ERRORS)),
    window: true,
    ...more,
  };
}

const ERROR_SCENES = [
  errorScene("error-stops", {
    steps: [...TO_THE_SESSIONS, { show: "#sessions-waiting" }],
  }),
  errorScene("error-stop-open"),
  errorScene("error-stop-longest-kind", { hash: "renewals" }),
];

/* The strip is on every page of a desk, the line on a phone's sessions page only. */
function usageScene(name, usage, { machine, steps = [], ...more } = {}) {
  return {
    name,
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    answers: usageAnswers(usage, machine),
    steps,
    window: true,
    ...more,
  };
}

const OPEN_THE_DETAILS = [
  TO_THE_LIST,
  { click: "#usage-strip", in: ["desk"] },
  { click: "#usage-line", in: ["phone"] },
];
const usageDetailsScene = (name, usage, { steps = [], ...more } = {}) =>
  usageScene(name, usage, {
    steps: [...OPEN_THE_DETAILS, ...steps],
    ...more,
  });

const groupsUsage = () => usageAnswers(TWO_ACTIVE, machineOf(USE_OF_GROUPS));

/* The longest figures, of a session that takes the most room for the rest of its row and head. */
function tightestScene(name, more) {
  const longest = Object.keys(USE_OF_GROUPS).map((sid) => [sid, [100, 99.9]]);
  return pauseScene(name, {
    answers: usageAnswers(TWO_ACTIVE, machineOf(Object.fromEntries(longest))),
    sessions: {
      asking: {
        pause: madeUpPause("paused", "Paused", 20),
        silenced: SILENCED,
        tag: "teal",
      },
    },
    ...more,
  });
}

/* Each form of the usage with `count` subscriptions, with the host reachable and then away, which
   the page learns once it holds their usage. */
const subscriptionScenes = (count, usage) =>
  [false, true].flatMap((isAway) => {
    const name = (form) =>
      `usage-${form}-${count}-subscriptions${isAway ? "-away" : ""}`;
    const away = isAway ? [{ lose: true }] : [];
    return [
      usageScene(name("strip"), usage, {
        arrangements: ["desk"],
        steps: away,
      }),
      usageScene(name("line"), usage, {
        arrangements: ["phone"],
        steps: [TO_THE_LIST, ...away],
      }),
      usageDetailsScene(name("details"), usage, { steps: away }),
    ];
  });

const tintedScenes = Object.entries(TINTED).flatMap(([kind, usage]) => [
  usageScene(`usage-strip-tinted-${kind}`, usage, { arrangements: ["desk"] }),
  usageScene(`usage-line-tinted-${kind}`, usage, {
    arrangements: ["phone"],
    steps: [TO_THE_LIST],
  }),
  usageDetailsScene(`usage-details-tinted-${kind}`, usage),
]);

const USAGE_SCENES = [
  ...tintedScenes,
  ...subscriptionScenes("two", TWO_ACCOUNTS),
  ...subscriptionScenes("three", ONE_ACTIVE),
  ...[3, 5].map((count) =>
    usageScene(`usage-strip-${count}-active`, fullAccounts(count), {
      arrangements: ["desk"],
    }),
  ),
  ...[2, 5].map((count) =>
    usageScene(`usage-line-${count}-accounts`, fullAccounts(count), {
      arrangements: ["phone"],
      steps: [TO_THE_LIST],
    }),
  ),
  /* With the terminal closed the list of a narrow desk is no rail, which has no rows. */
  tightestScene("usage-rows-tightest", {
    stored: { "agent-board.terminal": "closed" },
    steps: TO_THE_SESSIONS,
  }),
  tightestScene("usage-head-tight"),
  usageScene("usage-strip-one-active", ONE_ACTIVE, { arrangements: ["desk"] }),
  usageScene("usage-strip-two-active", TWO_ACTIVE, { arrangements: ["desk"] }),
  usageScene("usage-line", TWO_ACTIVE, {
    arrangements: ["phone"],
    steps: [TO_THE_LIST],
  }),
  usageScene("usage-line-old-reading", OLD_READING, {
    arrangements: ["phone"],
    steps: [TO_THE_LIST],
  }),
  usageScene("usage-strip-least-used-active", leastUsedActive(4), {
    arrangements: ["desk"],
  }),
  usageScene("usage-line-least-used-active", leastUsedActive(2), {
    arrangements: ["phone"],
    steps: [TO_THE_LIST],
  }),
  usageDetailsScene("usage-details-least-used-active", leastUsedActive(2)),
  pauseScene("usage-rows", {
    answers: groupsUsage(),
    steps: TO_THE_SESSIONS,
  }),
  pauseScene("usage-head", { hash: "purchases", answers: groupsUsage() }),
  deploysRowScene("usage-and-deploys", "deploys-full", {
    answers: usageAnswers(TWO_ACTIVE),
  }),
  usageDetailsScene("usage-details", SIGN_IN_NEEDED),
  usageDetailsScene("usage-details-sessions", SIGN_IN_NEEDED, {
    steps: [{ reveal: "#usage-details .usage-use >> nth=-1" }],
  }),
  usageDetailsScene("usage-details-measuring", NO_READING, {
    machine: MEASURING_MACHINE,
  }),
];

const SCENES = [
  { name: "waiting", board: "main", hash: "loans", ready: SESSION_SHOWN },
  {
    name: "waiting-finished",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    steps: [OPEN_THE_FINISHED_ITEMS],
    atEnd: true,
  },
  {
    name: "search",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    steps: [{ fill: "#q", text: "shelf" }],
  },
  {
    name: "decision-opened",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    steps: [{ click: "#it-loan-period" }],
    window: true,
  },
  {
    name: "action-opened",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    steps: [{ click: "#it-shelf-codes" }],
    window: true,
  },
  {
    name: "report-opened",
    board: "working",
    hash: "loans",
    ready: SESSION_SHOWN,
    steps: [{ click: "#it-renewal-notes" }],
    window: true,
  },
  {
    name: "answer-refused",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    // The board is told nothing, so the scenes after this one find the decision as it was.
    answers: {
      "api/sessions/loans/items/loan-period/user": {
        POST: { status: 500, body: { error: "out of order" } },
      },
    },
    steps: [
      { click: "#it-loan-period" },
      { fill: "#ans-loan-period", text: "Five weeks, six in summer" },
      { click: "#sub-loan-period" },
      { show: "#opened-row .pane-foot .unsaved" },
    ],
    window: true,
  },
  {
    name: "archive-confirm",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    steps: [{ click: "#control-menu" }, { click: "#archive" }],
    window: true,
  },
  {
    name: "initiative",
    board: "main",
    hash: "catalogue",
    ready: SESSION_SHOWN,
    steps: [{ click: "#place-initiative" }],
  },
  {
    name: "initiative-open",
    board: "main",
    hash: "catalogue/initiative",
    ready: SESSION_SHOWN,
    steps: [{ unfold: true }],
  },
  ...[
    ["phase-progress", {}],
    [
      "phase-progress-unfolded",
      {
        steps: [{ click: 'li:has([data-step$="/phase/5"]) > .grouped-unfold' }],
        centred: '[data-step$="/phase/5"]',
      },
    ],
    ["phase-progress-hovered", { hover: '[data-step$="/phase/4"]' }],
    ["phase-progress-hovered-empty", { hover: '[data-step$="/phase/8"]' }],
    /* The keyboard's cursor stays on the row whose sheet is closed. */
    [
      "phase-progress-selected",
      {
        steps: [{ click: '[data-step$="/phase/4"]' }, { press: "Escape" }],
        centred: '[data-step$="/phase/4"]',
        focused: true,
      },
    ],
    /* 9 of 16, 1 of 2, its tie 2 of 4, and 3 of 7, each under the one before it. */
    ["phase-progress-shares", { centred: '[data-step$="/phase/9"]' }],
  ].map(([name, more]) => ({
    name,
    board: "progress",
    hash: "shelving/initiative",
    ready: SESSION_SHOWN,
    ...more,
  })),
  /* The phase's rows are longer than a phone's window, so its end is pictured too. */
  ...[
    ["task-durations", false],
    ["task-durations-end", true],
  ].map(([name, atEnd]) => ({
    name,
    board: "durations",
    hash: "shelving/initiative",
    ready: SESSION_SHOWN,
    steps: [OPEN_THE_TASKS],
    window: true,
    atEnd,
  })),
  ...[
    ["initiative-narrow-pane", NARROW_PANE],
    ["initiative-alone", { "agent-board.terminal": "closed" }],
  ].map(([name, stored]) => ({
    name,
    board: "main",
    hash: "catalogue/initiative",
    ready: SESSION_SHOWN,
    stored,
    // Only a desk has panes to size and close.
    arrangements: ["desk"],
    steps: [{ unfold: true }],
  })),
  ...[
    ["task-waits", "drawers"],
    ["task-waits-idle", "atlases"],
    [
      "task-waits-narrow-pane",
      "drawers",
      { stored: NARROW_PANE, arrangements: ["desk"] },
    ],
  ].map(([name, session, arranged]) => ({
    name,
    board: "waits",
    hash: `${session}/initiative`,
    ready: SESSION_SHOWN,
    steps: [{ unfold: true }],
    ...arranged,
  })),
  {
    name: "phase-waits",
    board: "sentences",
    hash: "catalogue/initiative",
    ready: SESSION_SHOWN,
    steps: [{ click: '[data-step$="/phase/5"]' }],
    window: true,
  },
  {
    name: "task-call-long",
    board: "called",
    hash: "shelving/initiative",
    ready: SESSION_SHOWN,
    steps: [{ unfold: true }],
  },
  {
    name: "task-call-beside-idle",
    board: "underway",
    hash: "shelving/initiative",
    ready: SESSION_SHOWN,
    steps: [{ unfold: true }],
    // Both tasks are in sight above a phone's bar of places.
    centred: '[data-step$="/phase/1/task/3"]',
  },
  {
    name: "title-long",
    board: "titled",
    hash: "renewals",
    ready: SESSION_SHOWN,
    window: true,
  },
  {
    name: "title-menu",
    board: "titled",
    hash: "renewals",
    ready: SESSION_SHOWN,
    // The header of a desk shows the title whole, so its menu does not repeat it.
    arrangements: ["phone"],
    steps: [{ click: "#control-menu" }],
    window: true,
  },
  {
    name: "phase-opened",
    board: "main",
    hash: "catalogue/initiative",
    ready: SESSION_SHOWN,
    steps: [{ click: '[data-step$="/phase/4"]' }],
    window: true,
  },
  {
    name: "task-opened",
    board: "main",
    hash: "catalogue/initiative",
    ready: SESSION_SHOWN,
    steps: [
      {
        click: '[aria-label="Tasks of phase 4"][aria-expanded="false"]',
        ifShown: true,
      },
      { click: '[data-step$="/phase/4/task/2"]' },
    ],
    window: true,
  },
  { name: "your-turn", board: "main", hash: "reminders", ready: SESSION_SHOWN },
  {
    name: "working-waiting",
    board: "working",
    hash: "loans",
    ready: SESSION_SHOWN,
  },
  {
    name: "start-notice",
    board: "main",
    hash: "newsletter",
    ready: ".window-notice",
    added: { sessions: { newsletter: START_NOTICE } },
  },
  { name: "ended", board: "main", hash: "inventory", ready: SESSION_SHOWN },
  { name: "empty", board: "main", hash: "newsletter", ready: SESSION_SHOWN },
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
    ready: SESSION_SHOWN,
    added: { sessions: { loans: DIALOGS } },
  },
  {
    name: "every-group",
    board: "busy",
    hash: "everything",
    ready: SESSION_SHOWN,
    added: { sessions: { everything: START_NOTICE } },
  },
  {
    name: "starting",
    board: "main",
    hash: "starting:returns-shelf",
    ready: "#terminal-frame .xterm-rows",
    added: { starting: [STARTING] },
    window: true,
  },
  {
    name: "starting-no-window",
    board: "main",
    hash: "starting:returns-shelf",
    ready: "#terminal-frame .xterm-rows",
    added: { starting: [{ ...STARTING, withoutWindow: true }] },
    steps: [{ show: "#starting-attach" }],
    window: true,
  },
  startFormScene("start-form"),
  startFormScene("start-form-no-window", {
    steps: [SWITCH_THE_WINDOW_OFF, { show: "#start-window" }],
  }),
  startFormScene("start-form-starting-no-window", {
    answers: {
      ...START_ANSWERS,
      "api/start": { ...START_ANSWERS["api/start"], POST: { never: true } },
    },
    steps: [
      { fill: "#start-directory", text: "/srv/reading-room" },
      { fill: "#start-prompt", text: "Draft the summer opening hours" },
      SWITCH_THE_WINDOW_OFF,
      { click: "#start-submit" },
      { show: "text=Starting without a window…" },
    ],
  }),
  startFormScene("start-form-no-desktop", {
    answers: NO_DESKTOP_ANSWERS,
    steps: [{ show: `text=${NO_DESKTOP}` }],
  }),
  startFormScene("start-form-no-desktop-off", {
    answers: NO_DESKTOP_ANSWERS,
    steps: [SWITCH_THE_WINDOW_OFF, { show: "#start-window" }],
  }),
  {
    name: "start-browse",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    answers: START_ANSWERS,
    steps: [
      TO_THE_LIST,
      { click: "#start-open" },
      { click: ".start-directory button" },
    ],
    window: true,
  },
  {
    name: "start-failed",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    answers: START_ANSWERS,
    steps: [
      TO_THE_LIST,
      { click: "#start-open" },
      { fill: "#start-directory", text: "/srv/reading-room" },
      { click: "#start-submit" },
    ],
    window: true,
  },
  {
    name: "settings",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    answers: ADDRESS_ANSWERS,
    permission: "default",
    steps: [TO_THE_LIST, { click: "#settings-open" }],
    window: true,
  },
  {
    name: "settings-switched-on",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    answers: { ...ADDRESS_ANSWERS, ...NO_PUSH_ANSWERS },
    permission: "granted",
    // Reports are on where nothing is stored for them, which leaves one switch off.
    stored: { "agent-board.browser-notifications": "on" },
    steps: [TO_THE_LIST, { click: "#settings-open" }],
    window: true,
  },
  ...PAUSE_SCENES,
  {
    name: "phone-panel",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    answers: ADDRESS_ANSWERS,
    // A phone has nothing to scan the code with.
    arrangements: ["desk"],
    steps: [{ click: "#settings-open" }, { click: ".open-on-phone" }],
    window: true,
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
    ready: SESSION_SHOWN,
    steps: [{ lose: true }],
  },
  /* An open that draws the board the device kept: before the host answers, with a host that is away,
     and after the first read. */
  {
    name: "kept-board",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    keptFor: 5,
    silent: ["api/board"],
  },
  {
    name: "kept-board-away",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    keptFor: 5,
    cutOff: ["api/board"],
    steps: [{ show: AWAY_SHOWN }],
  },
  {
    name: "kept-board-away-sessions",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    keptFor: 5,
    cutOff: ["api/board"],
    steps: [
      TO_THE_LIST,
      OPEN_THE_SESSIONS,
      { show: "#tabs" },
      { show: AWAY_SHOWN },
    ],
    window: true,
  },
  {
    name: "kept-board-read",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    keptFor: 5,
  },
  {
    name: "before-scripts",
    board: "main",
    hash: "loans",
    // Nothing but the ground is on the page yet.
    ready: null,
    withoutScript: true,
    window: true,
  },
  { name: "many", board: "many", hash: MANY_SHOWN, ready: SESSION_SHOWN },
  ...[
    ["many-middle", { scrolled: 0.5 }, 0.5],
    ["many-end", { atEnd: true }, 1],
  ].map(([name, pane, share]) => ({
    name,
    board: "many",
    hash: MANY_SHOWN,
    ready: SESSION_SHOWN,
    ...pane,
    // A desk has the sessions beside the session, and they scroll too.
    steps: [{ scroll: "#tab-list", share, in: ["desk"] }],
    window: true,
  })),
  {
    name: "control-keyboard",
    board: "main",
    hash: "loans/control",
    ready: "#terminal-frame .xterm-rows",
    arrangements: ["phone"],
    steps: [
      { click: '.message-box[data-place="control"] .message-text' },
      { keyboard: { height: 480, top: 0 } },
    ],
    focused: true,
    window: true,
  },
  ...STAND_IN_KEYBOARD_SCENES,
  {
    name: "bar-solid",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    arrangements: ["phone"],
    contrast: "more",
    window: true,
  },
  kindsScene("session-kinds"),
  kindsScene("session-kinds-end", {
    // A phone's list scrolls its pane, which `atEnd` takes to the end.
    steps: [{ scroll: "#tab-list", share: 1, in: ["desk"] }],
    atEnd: true,
  }),
  kindsScene("session-kinds-narrow", {
    stored: { "agent-board.sessions": "184" },
    arrangements: ["desk"],
  }),
  ...[
    ["header-finished", "rota"],
    ["header-working", "renewals"],
    ["header-ended", "inventory"],
  ].map(([name, sid]) => ({
    name,
    board: "kinds",
    hash: sid,
    ready: SESSION_SHOWN,
    window: true,
  })),
  {
    name: "items-end",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    atEnd: true,
  },
  {
    name: "items-end-ended",
    board: "main",
    hash: "inventory",
    ready: SESSION_SHOWN,
    atEnd: true,
  },
  ...[
    ["initiative-states", false],
    ["initiative-states-end", true],
  ].map(([name, atEnd]) => ({
    name,
    board: "figures",
    hash: "survey/initiative",
    ready: SESSION_SHOWN,
    steps: [OPEN_THE_TASKS, OPEN_THE_COMPLETED],
    atEnd,
  })),
  {
    name: "phase-own-text",
    board: "figures",
    hash: "survey/initiative",
    ready: SESSION_SHOWN,
    steps: [{ click: '[data-step$="/phase/3"]' }],
    window: true,
  },
  {
    name: "initiative-nothing-worked",
    board: "figures",
    hash: "quiet/initiative",
    ready: SESSION_SHOWN,
  },
  {
    name: "one-group-to-come",
    board: "edges",
    hash: "to-come/initiative",
    ready: SESSION_SHOWN,
  },
  {
    name: "one-group-completed",
    board: "edges",
    hash: "all-done/initiative",
    ready: SESSION_SHOWN,
    steps: [OPEN_THE_COMPLETED],
  },
  {
    name: "plan-warned",
    board: "plans",
    hash: "warned/initiative",
    ready: SESSION_SHOWN,
  },
  {
    name: "plan-problem",
    board: "plans",
    hash: "damaged-plan/initiative",
    ready: SESSION_SHOWN,
  },
  {
    name: "control",
    board: "main",
    hash: "loans/control",
    ready: "#terminal-frame .xterm-rows",
    terminal: DRAWN_TERMINAL,
    window: true,
  },
  {
    name: "sessions",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    // Only a phone keeps the sessions on a page of their own.
    steps: [TO_THE_LIST, OPEN_THE_SESSIONS, { show: "#tabs" }],
    window: true,
  },
  {
    name: "menu",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    steps: [{ click: "#control-menu" }],
    window: true,
  },
  {
    name: "control-menu",
    board: "main",
    hash: "loans/control",
    ready: "#terminal-frame .xterm-rows",
    steps: [{ click: "#control-menu" }],
    window: true,
  },
  {
    name: "shortcuts",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    // A phone has no keyboard to list the keys of.
    arrangements: ["desk"],
    steps: [{ press: "?" }, { show: "#shortcuts" }],
    window: true,
  },
  {
    name: "terminal-closed",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    // Only a desk has the terminal beside the Overview.
    arrangements: ["desk"],
    steps: [{ click: "#terminal-close" }],
  },
  {
    name: "sessions-rail",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    stored: { "agent-board.sessions-pane": "closed" },
    // Only a desk has panes to close.
    arrangements: ["desk"],
  },
  {
    name: "both-rails",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    stored: {
      "agent-board.sessions-pane": "closed",
      "agent-board.terminal": "closed",
    },
    arrangements: ["desk"],
  },
  {
    name: "no-terminal",
    board: "main",
    hash: "loans",
    ready: SESSION_SHOWN,
    added: { sessions: { loans: { controllable: false } } },
    // A phone leaves the Control view out without a word.
    arrangements: ["desk"],
    steps: [{ show: ".no-terminal" }],
  },
  {
    name: "control-end",
    board: "main",
    hash: "loans/control",
    ready: "#terminal-frame .xterm-rows",
    window: true,
    steps: [{ click: "#control-menu" }, { click: "#end-session" }],
  },
  ...TERMINAL_PANE_SCENES,
  ...SHEET_SCENES,
  ROW_SENTENCES,
  ...TAG_SCENES,
  ...READ_SCENES,
  ...FOLDS_SCENES,
  ...PLACE_TAB_SCENES,
  ...COUNTED_SCENES,
  ...ERROR_SCENES,
  ...MESSAGE_BOX_SCENES,
  ...DEPLOYS_SCENES,
  ...KEY_ROW_SCENES,
  ...USAGE_SCENES,
];

const isStartedAnew = (name) => typeof BOARDS[name] === "function";

/* Starts the made-up board `name`, its times counted back from `now`, and says which sessions it
   got. */
async function startMadeUpBoard(run, binary, name, now) {
  const sessions = isStartedAnew(name) ? BOARDS[name]() : BOARDS[name];
  const board = await startBoard(run, {
    binary,
    name,
    startsDeployHubs: STARTS_A_HUB.has(name),
    github: FOLLOWED_BOARDS[name]?.github,
    // Elsewhere the failing `gh` would have each open row say that GitHub could not be read.
    followsDeployments: Object.hasOwn(FOLLOWED_BOARDS, name),
  });
  await board.addSessions(sessions, now);
  for (const sid of UNREADABLE[name] ?? []) board.addDamagedSession(sid);
  for (const [sid, note] of Object.entries(FINISHED[name] ?? {}))
    await board.cli("finished", "--session", sid, note);
  for (const sid of DAMAGED_PLANS[name] ?? []) await board.damagePlan(sid);
  if (DEPLOY_QUEUES[name]) {
    const { of, counts } = FOLLOWED_BOARDS[name] ?? {};
    const outside = FOLLOWED_BOARDS[name]?.outside?.(now) ?? [];
    await board.restartWithDeployQueue(
      DEPLOY_QUEUES[name](now),
      of && followedReadings(now, [...of(now), ...outside], counts?.(now)),
      DEPLOY_LINES[name]?.(now),
    );
  }
  return { board, sessions, now };
}

/* ---------- the browser ---------- */

/* Does what a `keyboard` step says, in a window of the size `viewport`. */
async function moveKeyboard(keyboard, move, viewport) {
  const { covers, height, top } = move;
  if (move.closes) return keyboard.closes();
  if (move.scrollsTo !== undefined) return keyboard.scrollsTo(move.scrollsTo);
  if (move.scrollsDocumentTo !== undefined)
    return keyboard.scrollsDocumentTo(move.scrollsDocumentTo);
  if (move.movesSilentlyAfter !== undefined)
    return keyboard.movesSilentlyAfter(move.movesSilentlyAfter, top);
  if (covers === undefined) return keyboard.leaves({ height, top });
  const covered = typeof covers === "function" ? covers(viewport) : covers;
  return keyboard.leaves({ height: viewport.height - covered, top });
}

/* The boxes are given as left, top, width and height in the window. */
function measure(tab) {
  return tab.evaluate(() => {
    const { offsetTop, height } = window.visualViewport;
    const box = (element) => {
      if (!element) return "none";
      const { x, y, width, height } = element.getBoundingClientRect();
      return [x, y, width, height].map(Math.round).join(" ");
    };
    const sheet = document.querySelector("dialog.sheet[open]");
    const field = sheet?.querySelector("input, textarea");
    return `visible viewport at ${offsetTop}, ${height} high; sheet ${box(sheet)}; field ${box(field)}; document at ${document.documentElement.scrollTop}`;
  });
}

/* Presses `target`, holds the transitions that the press starts, and takes a still at each time of
   `at`, in a file of its own beside `picture`. */
async function takeFrames(tab, target, at, picture) {
  // In one task, so that no frame passes between the press and the hold.
  const held = await target.evaluate((element) => {
    element.click();
    const transitions = document
      .getAnimations()
      .filter((animation) => animation instanceof CSSTransition);
    for (const transition of transitions) transition.pause();
    window.heldTransitions = transitions;
    return transitions.length;
  });
  if (!held) throw new Error("the press started no transition");
  for (const time of at) {
    await tab.evaluate((time) => {
      for (const transition of window.heldTransitions)
        transition.currentTime = time;
    }, time);
    await tab.screenshot({
      path: picture.replace(
        /\.png$/,
        `-${String(time).padStart(3, "0")}ms.png`,
      ),
      animations: "allow",
    });
  }
}

/* Takes the picture, or the frames, that `job` describes and returns the computed styles it asks
   for. A scene that changes its board's plan has it written back, for the scenes after it. */
async function takePicture(browser, job) {
  const context = await browser.newContext({
    viewport: job.viewport,
    deviceScaleFactor: job.phone ? 2 : 1,
    hasTouch: job.phone,
    isMobile: job.phone,
    colorScheme: job.theme,
    reducedMotion: job.scene.frames ? "no-preference" : "reduce",
    contrast: job.scene.contrast,
    locale: "en-GB",
    timezoneId: "UTC",
  });
  let changedPlan = null;
  try {
    const tab = await context.newPage();
    const errors = [];
    const isAt = (address) => (url) => url.pathname === `/${address}`;
    tab.on("pageerror", (error) => errors.push(error.message));
    await tab.clock.setFixedTime(job.now);
    const { stored: kept = {} } = job.scene;
    const stored = {
      ...(typeof kept === "function" ? kept(job.viewport) : kept),
    };
    if (job.corners === "square") stored["agent-board.corners"] = job.corners;
    if (job.scene.keptFor) {
      const reply = await context.request.get(
        new URL("api/board", job.url).href,
      );
      stored["agent-board.kept-board./"] = JSON.stringify({
        readAt: job.now - job.scene.keptFor * 60000,
        text: await reply.text(),
      });
    }
    await tab.addInitScript((entries) => {
      for (const [key, value] of Object.entries(entries))
        localStorage.setItem(key, value);
    }, stored);
    if (job.scene.properties)
      await tab.addInitScript((properties) => {
        document.addEventListener("DOMContentLoaded", () => {
          for (const [name, value] of Object.entries(properties))
            document.documentElement.style.setProperty(name, value);
        });
      }, job.scene.properties);
    if (job.scene.permission) {
      if (job.scene.permission === "granted")
        await context.grantPermissions(["notifications"]);
      // A headless browser does not say of itself what a scene needs.
      await tab.addInitScript((permission) => {
        Object.defineProperty(Notification, "permission", {
          get: () => permission,
        });
      }, job.scene.permission);
    }
    if (job.scene.standInClipboard)
      await tab.addInitScript(() => {
        Object.defineProperty(navigator, "clipboard", {
          configurable: true,
          value: { writeText: async () => {} },
        });
      });
    if (job.page !== null)
      await tab.route(
        (url) => url.pathname === "/",
        (route) =>
          route.fulfill({
            contentType: "text/html; charset=utf-8",
            body: job.page,
          }),
      );
    const terminal = job.scene.terminal ?? TERMINAL;
    const hangUp = await routeTerminals(tab, terminal.output, terminal.size);
    const { added, silent = [], cutOff = [] } = job.scene;
    // A board tells the figures of the computer that runs it, which no picture may show.
    const answers = {
      "api/machine": answered(machineOf()),
      ...job.scene.answers,
    };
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
    for (const [address, byMethod] of Object.entries(answers)) {
      const asked = {};
      await tab.route(isAt(address), (route) => {
        const method = route.request().method();
        const inTurn = [byMethod[method]].flat();
        asked[method] = (asked[method] ?? 0) + 1;
        const answer = inTurn[Math.min(asked[method], inTurn.length) - 1];
        if (answer.never) return;
        return route.fulfill({
          status: answer.status || 200,
          contentType: answer.type || "application/json",
          body: answer.type ? answer.body : JSON.stringify(answer.body),
        });
      });
    }
    for (const address of silent) await tab.route(isAt(address), () => {});
    for (const address of cutOff)
      await tab.route(isAt(address), (route) => route.abort());
    if (job.scene.withoutScript)
      await tab.route(
        (url) => url.pathname.endsWith(".js"),
        (route) => route.abort(),
      );
    const { arrangements, steps = [] } = job.scene;
    const keyboard = steps.some((step) => step.keyboard)
      ? await PhoneKeyboard.of(tab)
      : null;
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

    const arrangement = async () => {
      const wrap = await find(".wrap[data-arrangement]");
      return wrap.getAttribute("data-arrangement");
    };

    if (job.scene.ready) await find(job.scene.ready);
    await settle();
    if (arrangements) {
      const drawn = await arrangement();
      if (!arrangements.includes(drawn)) return { notTaken: drawn };
    }
    let held = false;
    for (const step of steps) {
      if (step.in && !step.in.includes(await arrangement())) continue;
      if (
        step.ifShown &&
        !(await tab.locator(step.click ?? step.hold).isVisible())
      )
        continue;
      if (step.click) {
        await (await find(step.click)).click();
      } else if (step.hold) {
        const box = await (await find(step.hold)).boundingBox();
        const x = box.x + box.width / 2;
        const y = box.y + box.height / 2;
        await tab.mouse.move(x, y);
        await tab.mouse.down();
        await tab.mouse.move(x + step.by, y, { steps: 2 });
        held = true;
      } else if (step.show) {
        await find(step.show);
      } else if (step.reveal) {
        const revealed = await find(step.reveal);
        await revealed.evaluate((element) =>
          element.scrollIntoView({ block: "start" }),
        );
      } else if (step.rewind) {
        const box = await find(step.rewind);
        await box.evaluate((element) => element.scrollTo(0, 0));
      } else if (step.scroll) {
        const named = await find(step.scroll);
        await named.evaluate((element, share) => {
          let box = element;
          while (
            box &&
            !(
              box.scrollHeight > box.clientHeight &&
              /auto|scroll/.test(getComputedStyle(box).overflowY)
            )
          )
            box = box.parentElement;
          box?.scrollTo(0, share * (box.scrollHeight - box.clientHeight));
        }, step.share);
      } else if (step.ask) {
        await tab.evaluate(() => {
          document.dispatchEvent(new Event("visibilitychange"));
        });
      } else if (step.plan) {
        const { sid, phases } = step.plan;
        changedPlan = sid;
        job.board.changeInitiative(sid, {
          ...job.sessions[sid].initiative,
          phases,
        });
      } else if (step.keyboard) {
        await moveKeyboard(keyboard, step.keyboard, job.viewport);
      } else if (step.press) {
        await tab.keyboard.press(step.press);
      } else if (step.fill) {
        await (await find(step.fill)).fill(step.text);
      } else if (step.lose) {
        await tab.route(isAt("api/board"), (route) => route.abort());
        await find(AWAY_SHOWN);
      } else if (step.hangUp) {
        await hangUp();
        await tab
          .locator(step.hangUp)
          .first()
          .waitFor({ state: "attached", timeout: 5000 });
      } else if (step.unfold) {
        const folds = "#app button:is(.fold, .grouped-unfold, .grouped-label)";
        const folded = tab.locator(`${folds}[aria-expanded="false"]:visible`);
        await find(`${folds}:visible`);
        // Unfolding one row can bring further folded rows, some only after the server's answer.
        for (let left = 100; left && (await folded.count()); left -= 1) {
          await folded.first().click();
          await settle();
        }
      }
      await settle();
    }
    // What was pressed last is not drawn as hovered or focused. A held pointer stays where it is.
    if (!held) await tab.mouse.move(0, 0);
    // A full-page picture is taken from the document's top, so that what sticks to the window stays
    // in its place. What scrolls by itself is not shown in full, so another part of it can be asked
    // for: of the column of the desk or the pane of a phone. Where an element does not scroll,
    // scrolling it does nothing.
    const centred = job.scene.centred
      ? await (await find(job.scene.centred)).elementHandle()
      : null;
    await tab.evaluate(
      ({ share, centred, focused, standIn }) => {
        if (!focused) document.activeElement?.blur();
        if (standIn) return;
        if (centred) return centred.scrollIntoView({ block: "center" });
        for (const id of ["main-scroll", "page-pane"]) {
          const scroller = document.getElementById(id);
          scroller?.scrollTo(
            0,
            share * (scroller.scrollHeight - scroller.clientHeight),
          );
        }
      },
      {
        share: job.scene.atEnd ? 1 : (job.scene.scrolled ?? 0),
        centred,
        focused: job.scene.focused,
        standIn: job.scene.standIn,
      },
    );
    // Whether the page has been told of the window's size by now is a matter of timing on a phone.
    if (!job.scene.standIn)
      await tab.evaluate(() => {
        window.visualViewport.dispatchEvent(new Event("resize"));
      });
    // Only now does what the pointer is to rest on stand where the picture has it.
    if (job.scene.hover) await (await find(job.scene.hover)).hover();
    await settle();
    const measured = job.scene.standIn ? await measure(tab) : null;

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
    const { frames, stillShown } = job.scene;
    if (frames)
      await takeFrames(tab, await find(frames.press), frames.at, job.picture);
    else
      await tab.screenshot({
        path: job.picture,
        fullPage: !job.scene.window,
        animations: "disabled",
      });
    if (stillShown && !(await tab.locator(stillShown).isVisible()))
      throw new Error(`${stillShown} was gone once the picture was taken`);
    if (errors.length) throw new Error(`the page failed: ${errors.join("; ")}`);
    return { styles, measured };
  } finally {
    await context.close();
    if (changedPlan)
      job.board.changeInitiative(
        changedPlan,
        job.sessions[changedPlan].initiative,
      );
  }
}

/* ---------- the run ---------- */

const DESK = { width: 1400, height: 900 };
const PHONE = { width: 390, height: 844 };

/* The files README.md shows. */
const README_PICTURES = [
  { file: "board-light", scene: "waiting", viewport: DESK, theme: "light" },
  { file: "board-dark", scene: "waiting", viewport: DESK, theme: "dark" },
  { file: "control-view", scene: "control", viewport: DESK, theme: "dark" },
  {
    file: "phone",
    scene: "waiting",
    viewport: PHONE,
    theme: "light",
    phone: true,
  },
];

function sceneNamed(name) {
  const scene = SCENES.find((candidate) => candidate.name === name);
  if (!scene)
    throw new Error(
      `no scene ${name}; the scenes are ${SCENES.map((known) => known.name).join(", ")}`,
    );
  return scene;
}

function parseOptions() {
  const { values } = parseArgs({
    options: {
      binary: { type: "string" },
      out: { type: "string" },
      scene: { type: "string", multiple: true },
      size: { type: "string", multiple: true },
      theme: { type: "string" },
      corners: { type: "string", default: "soft" },
      phone: { type: "boolean", default: false },
      font: { type: "string" },
      page: { type: "string" },
      styles: { type: "boolean", default: false },
      serve: { type: "boolean", default: false },
      readme: { type: "boolean", default: false },
      help: { type: "boolean", default: false },
    },
  });
  if (values.help) return { help: true };
  if (
    values.readme &&
    (values.serve ||
      values.out ||
      values.scene ||
      values.size ||
      values.theme ||
      values.phone)
  )
    throw new Error(
      "--readme chooses its own directory, scenes, sizes and themes",
    );

  const scenes = (values.scene ?? SCENES.map((scene) => scene.name)).map(
    sceneNamed,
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
  if (!["soft", "square"].includes(values.corners))
    throw new Error(`corners are soft or square, not ${values.corners}`);
  if (!values.serve && !values.readme && !values.out)
    throw new Error("give --out <directory>, --readme or --serve");

  const themes = values.theme ? [values.theme] : ["light", "dark"];
  return {
    ...values,
    out: values.readme ? path.join(REPOSITORY, "docs/images") : values.out,
    binary: path.resolve(
      values.binary ?? path.join(REPOSITORY, "target/debug/agent-board"),
    ),
    scenes,
    pictures: values.readme
      ? README_PICTURES.map((picture) => ({
          phone: false,
          ...picture,
          scene: sceneNamed(picture.scene),
        }))
      : everyPicture(scenes, sizes, themes, values),
    page:
      values.page === undefined ? null : fs.readFileSync(values.page, "utf8"),
  };
}

/* Each scene at each size in each theme. */
function everyPicture(scenes, sizes, themes, { phone, corners }) {
  const suffix = corners === "square" ? "-square" : "";
  return scenes.flatMap((scene) =>
    sizes.flatMap((viewport) =>
      themes.map((theme) => {
        const size = `${viewport.width}x${viewport.height}${phone ? "-phone" : ""}`;
        const file = `${scene.name}-${size}-${theme}${suffix}`;
        return { file, scene, viewport, theme, phone };
      }),
    ),
  );
}

async function serve(run, options, now) {
  const scene = options.scene ? options.scenes[0] : SCENES[0];
  const { board } = await startMadeUpBoard(
    run,
    options.binary,
    scene.board,
    now,
  );
  console.log(`${board.address}#${scene.hash}`);
  console.log("Press Ctrl+C to stop.");
  // The signal handlers end the program; the timer keeps it running until then.
  await new Promise(() => setInterval(() => {}, 60000));
}

async function takePictures(run, options, now) {
  const out = path.resolve(options.out);
  fs.mkdirSync(out, { recursive: true });
  const fontconfig = options.font && {
    FONTCONFIG_FILE: writeFontConfiguration(options.font, run.directory),
  };
  // Without these, the browser does not lay out and draw the same page the same way every time.
  const browser = await openBrowser(run, {
    env: fontconfig,
    args: [
      "--disable-font-subpixel-positioning",
      "--disable-partial-raster",
      "--num-raster-threads=1",
    ],
  });
  const kept = new Map();
  /* The board for one picture: the run's own of that name, or a new one that ends with the
     picture. */
  const boardFor = async (name) => {
    if (isStartedAnew(name)) {
      const own = new ThrowawayRun("page-pictures");
      run.onEnd(() => own.end());
      const started = await startMadeUpBoard(
        own,
        options.binary,
        name,
        Date.now(),
      );
      return { ...started, done: () => own.end() };
    }
    if (!kept.has(name))
      kept.set(name, await startMadeUpBoard(run, options.binary, name, now));
    return { ...kept.get(name), done: () => {} };
  };
  if (options.font) {
    const { board } = await boardFor("none");
    await checkSuiteFont(browser, board.address, options.font);
  }
  let failed = 0;
  for (const { file, scene, viewport, theme, phone } of options.pictures) {
    const started = await boardFor(scene.board);
    try {
      const { styles, notTaken, measured } = await takePicture(browser, {
        url: `${started.board.address}#${scene.hash}`,
        board: started.board,
        sessions: started.sessions,
        scene,
        viewport,
        theme,
        phone,
        corners: options.corners,
        page: options.page,
        styles: options.styles,
        now: started.now,
        picture: path.join(out, `${file}.png`),
      });
      if (styles)
        writeFile(
          path.join(out, `${file}.styles.json`),
          JSON.stringify(styles),
        );
      console.log(
        notTaken ? `${file}: not taken in a ${notTaken} arrangement` : file,
      );
      if (measured) console.log(`${file}: ${measured}`);
    } catch (error) {
      if (!browser.isConnected()) throw new Error("the browser has ended");
      failed += 1;
      console.error(`${file}: ${error.message}`);
    } finally {
      await started.done();
    }
  }
  if (failed) throw new Error(`${failed} pictures were not taken`);
}

async function main() {
  const options = parseOptions();
  if (options.help) return console.log(USAGE);
  fs.accessSync(options.binary, fs.constants.X_OK);

  const run = new ThrowawayRun("page-pictures");
  endAtSignals(run);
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
