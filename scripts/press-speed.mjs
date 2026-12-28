#!/usr/bin/env node
// Measures how soon the page shows a press, on a throwaway board with a large made-up session, at a
// phone's size with a slowed processor and a delayed network. It ends with 1 when the median of a
// press is over its limit. The times depend on the computer and on what else it does, so the load is
// printed with them.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { openBrowser, routeTerminals } from "./lib/browser.mjs";
import {
  DEPLOY_OWNER,
  endAtSignals,
  startBoard,
  ThrowawayRun,
} from "./lib/throwaway-board.mjs";

const REPOSITORY = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
);

const USAGE = `usage: node scripts/press-speed.mjs [--binary <path>]

  --binary <path>   the board binary (default target/debug/agent-board)

It needs the page built into the binary ("npm run build" in web/ before "cargo build -p board-cli";
a debug build reads web/dist as it is now), the Playwright package and its browser.`;

const VIEWPORT = { width: 390, height: 844 };
const CPU_SLOWDOWN = 4;
const REQUEST_DELAY_MS = 50;
const RUNS = 5;
/* Long enough for a press's request, the reading of the board after it and their drawing. */
const SETTLE_MS = 700;
/* In milliseconds, higher for the presses that draw more rows. The opening of a phase's sheet, a
   switch to another place, to the sessions list or to a session has none. */
const LIMITS = { tick: 70, open: 80, phase: 70, group: 130 };

/* ---------- the made-up sessions ---------- */

const PHASE_COUNT = 100;
const COMPLETED_PHASES = 78;
const TASKS_PER_PHASE = 6;

function times(count, make) {
  return Array.from({ length: count }, (_, index) => make(index + 1));
}

/* `count` items of one kind, their ids `<name>-<number>`. */
function items(name, count, make) {
  return Object.fromEntries(
    times(count, (number) => [`${name}-${number}`, make(number)]),
  );
}

/* 40 items. */
const ITEMS = {
  ...items("action", 16, (number) => ({
    kind: "action",
    title: `Label the shelves of aisle ${number}`,
    why: "The labels are printed and the catalogue already names the new shelves.",
    commands: [{ text: `catalogue import shelves-${number}.csv` }],
  })),
  ...items("decision", 6, (number) => ({
    kind: "decision",
    title: `How long may a book of collection ${number} be kept?`,
    why: "The reminders and the overdue report depend on the loan period.",
    options: [{ label: "Three weeks" }, { label: "Four weeks" }],
  })),
  ...items("pr", 4, (number) => ({
    kind: "pr",
    title: `Let members renew loans of branch ${number}`,
    url: `https://github.com/${DEPLOY_OWNER}/lending-library/pull/${number}`,
  })),
  ...items("waiting", 4, (number) => ({
    kind: "waiting",
    title: `The barcode labels of delivery ${number}`,
    why: "The supplier has not confirmed the date.",
  })),
  ...items("report", 4, (number) => ({
    kind: "report",
    title: `What the count of floor ${number} found`,
    body: "Most shelves match the catalogue.\n\n- Two books are on the wrong floor.",
  })),
  ...items("finished", 6, (number) => ({
    kind: "action",
    title: `Print the slips of week ${number}`,
    status: "done",
  })),
};

function ago(minutes) {
  return new Date(Date.now() - minutes * 60000).toISOString();
}

function task(id, status) {
  return {
    id,
    title: `Move drawer ${id} of the card index into the catalogue`,
    status,
    type: "implementation",
    model: "opus",
    blockedBy: [],
  };
}

/* The completed phases first, then one in progress and the pending ones. */
const PHASES = times(PHASE_COUNT, (number) => {
  const status =
    number <= COMPLETED_PHASES
      ? "completed"
      : number === COMPLETED_PHASES + 1
        ? "in_progress"
        : "pending";
  return {
    title: `Records of cabinet ${number}`,
    status,
    description: "Every record of the cabinet is found by the catalogue.",
    ...(status !== "pending" && {
      startedAt: ago((PHASE_COUNT - number) * 60 + 90),
    }),
    ...(status === "completed" && {
      completedAt: ago((PHASE_COUNT - number) * 60),
    }),
    tasks: times(TASKS_PER_PHASE, (id) =>
      task(
        id,
        status === "in_progress" && id <= 2
          ? ["completed", "in_progress"][id - 1]
          : status === "completed"
            ? "completed"
            : "pending",
      ),
    ),
  };
});

const MEASURED = "catalogue";

const SESSIONS = {
  [MEASURED]: {
    title: "Catalogue migration",
    turn: { state: "stopped", minutes: 4 },
    items: ITEMS,
    initiative: { name: "catalogue-migration", phases: PHASES },
  },
  ...Object.fromEntries(
    [
      "Acquisitions",
      "Reading room bookings",
      "Volunteer rota",
      "Printer quotas",
      "Local history archive",
    ].map((title, index) => [
      `desk-${index + 1}`,
      {
        title,
        turn: { state: index % 2 ? "working" : "stopped", minutes: index + 2 },
      },
    ]),
  ),
};

const TERMINAL_OUTPUT = times(
  60,
  (number) => `\x1b[32m●\x1b[0m Read(records/cabinet-${number}.csv)`,
).join("\r\n");

/* ---------- the presses ---------- */

/* Taps `target` and returns how long it was from the browser's time stamp of the tap to after the
   next paint, in milliseconds. That includes the wait until the page gets the click. `shows` is a
   selector that the page has to match by then, so that a press that did nothing, or drew later, is
   not taken for a fast one. */
async function timePress(tab, target, shows) {
  await target.scrollIntoViewIfNeeded();
  await tab.waitForTimeout(SETTLE_MS);
  await tab.evaluate((shows) => {
    window.pressed = new Promise((resolve) => {
      addEventListener(
        "click",
        (click) => {
          // A frame's callback runs before the frame is painted, the task it queues after that.
          requestAnimationFrame(() =>
            setTimeout(() => {
              const time = performance.now() - click.timeStamp;
              resolve({ time, shown: !!document.querySelector(shows) });
            }),
          );
        },
        { capture: true, once: true },
      );
    });
  }, shows);
  await target.tap();
  const { time, shown } = await tab.evaluate(() => window.pressed);
  if (!shown) throw new Error(`the page did not show ${shows} after the press`);
  await tab.waitForTimeout(SETTLE_MS);
  return time;
}

/* Times `RUNS` openings of the part that `button` folds, which is closed between them and left
   closed. */
async function timeOpenings(tab, button) {
  // By its id, as a locator by the folded state would find another button once this one is open.
  const id = await button.getAttribute("id");
  const same = tab.locator(`[id="${id}"]`);
  const measured = [];
  for (let run = 0; run < RUNS; run += 1) {
    measured.push(
      await timePress(tab, same, `[id="${id}"][aria-expanded="true"]`),
    );
    await same.tap();
    await tab.waitForTimeout(SETTLE_MS);
  }
  return measured;
}

/* Times `RUNS` openings of the sheet of `row`, which is closed between them and left closed. */
async function timeSheetOpenings(tab, row) {
  const close = tab
    .locator("#opened-row")
    .getByRole("button", { name: "Close", exact: true });
  const measured = [];
  for (let run = 0; run < RUNS; run += 1) {
    measured.push(await timePress(tab, row, "#opened-row[open] .sheet-title"));
    await close.tap();
    await tab.waitForTimeout(SETTLE_MS);
  }
  return measured;
}

/* Returns the times of each kind of press, by its name. */
async function timePresses(tab, address) {
  const results = {};
  const plan = tab.locator('[data-view="initiative"]');
  const group = plan.locator("#initiative-completed-toggle");

  // Each tick is of another action, as a ticked one waits for the session to take it. It is pressed
  // in the action's sheet, which closes with it.
  results.tick = [];
  for (let number = 1; number <= RUNS; number += 1) {
    await tab.locator(`#it-action-${number}`).tap();
    results.tick.push(
      await timePress(
        tab,
        tab.locator(`#chk-action-${number}`),
        `body:not(:has(#chk-action-${number})) #items-needs:not(:has(#it-action-${number}))`,
      ),
    );
  }
  // An action that none of the ticks took.
  results.open = await timeSheetOpenings(
    tab,
    tab.locator(`#it-action-${RUNS + 1}`),
  );

  await tab.goto(`${address}#${MEASURED}/initiative`);
  await group.waitFor();
  results.step = await timeSheetOpenings(
    tab,
    plan.locator("#initiative-work [data-step]").first(),
  );
  results.phase = await timeOpenings(
    tab,
    plan
      .locator('li:not(.nested) > button.grouped-unfold[aria-expanded="false"]')
      .first(),
  );
  results.group = await timeOpenings(tab, group);

  // The switches are timed with the most on the page: the plan and its completed phases unfolded.
  await group.tap();
  await tab.waitForTimeout(SETTLE_MS);
  const timePlace = (place) =>
    timePress(
      tab,
      tab.locator(`#place-${place}`),
      `#place-${place}[aria-current="true"]`,
    );
  results["to Control"] = [];
  results["to Items"] = [];
  results["to Initiative"] = [];
  for (let run = 0; run < RUNS; run += 1) {
    results["to Control"].push(await timePlace("control"));
    await tab.locator("#terminal-frame .xterm-rows").waitFor();
    results["to Items"].push(await timePlace("items"));
    results["to Initiative"].push(await timePlace("initiative"));
  }

  await timePlace("items");
  results["to the list"] = [];
  results["to a session"] = [];
  for (let run = 0; run < RUNS; run += 1) {
    results["to the list"].push(
      await timePress(tab, tab.locator("#sessions-back"), "#list-foot"),
    );
    results["to a session"].push(
      await timePress(tab, tab.locator(`#tab-${MEASURED}`), "#bar-name"),
    );
  }
  return results;
}

async function measure(browser, address) {
  const context = await browser.newContext({
    viewport: VIEWPORT,
    deviceScaleFactor: 2,
    hasTouch: true,
    isMobile: true,
    locale: "en-GB",
    timezoneId: "UTC",
  });
  try {
    const tab = await context.newPage();
    const errors = [];
    tab.on("pageerror", (error) => errors.push(error.message));
    await tab.route("**/*", async (route) => {
      await new Promise((resolve) => setTimeout(resolve, REQUEST_DELAY_MS));
      // A request still waiting when the context closes has nothing to go on to.
      await route.continue().catch(() => {});
    });
    await routeTerminals(tab, TERMINAL_OUTPUT);
    const session = await context.newCDPSession(tab);
    await session.send("Emulation.setCPUThrottlingRate", {
      rate: CPU_SLOWDOWN,
    });
    await tab.goto(`${address}#${MEASURED}`);
    await tab.locator("#it-action-1").waitFor();
    const results = await timePresses(tab, address);
    if (errors.length) throw new Error(`the page failed: ${errors.join("; ")}`);
    return results;
  } finally {
    await context.close();
  }
}

/* ---------- the run ---------- */

function machineLoad() {
  const load = os
    .loadavg()
    .map((value) => value.toFixed(2))
    .join(" ");
  return `load average ${load} on ${os.availableParallelism()} processors`;
}

/* Prints every time and returns the names of the presses whose median is over its limit. */
function report(results) {
  const over = [];
  for (const [name, measured] of Object.entries(results)) {
    const median = measured.toSorted((one, other) => one - other)[
      Math.floor(measured.length / 2)
    ];
    const limit = LIMITS[name];
    if (median > limit) over.push(name);
    console.log(
      `${name.padEnd(13)} ${measured.map((time) => time.toFixed(1).padStart(6)).join(" ")}` +
        `   median ${median.toFixed(1).padStart(6)}` +
        `   limit ${limit === undefined ? "none" : limit}`,
    );
  }
  return over;
}

async function main() {
  const { values } = parseArgs({
    options: {
      binary: { type: "string" },
      help: { type: "boolean", default: false },
    },
  });
  if (values.help) return console.log(USAGE);
  const binary = path.resolve(
    values.binary ?? path.join(REPOSITORY, "target/debug/agent-board"),
  );
  fs.accessSync(binary, fs.constants.X_OK);

  const run = new ThrowawayRun("press-speed");
  endAtSignals(run);
  try {
    const browser = await openBrowser(run);
    const board = await startBoard(run, { binary });
    await board.addSessions(SESSIONS);
    console.log(
      `${VIEWPORT.width}x${VIEWPORT.height}, processor ${CPU_SLOWDOWN} times slower, ` +
        `${REQUEST_DELAY_MS} ms for each request; milliseconds from the browser's time stamp of a ` +
        "tap, so including the wait until the page gets the click, to after the next paint",
    );
    console.log(`before: ${machineLoad()}`);
    const over = report(await measure(browser, board.address));
    console.log(`after:  ${machineLoad()}`);
    if (over.length) throw new Error(`over the limit: ${over.join(", ")}`);
  } finally {
    await run.end();
  }
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
