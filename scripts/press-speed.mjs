#!/usr/bin/env node
// Measures how soon the page shows a press, on a throwaway board with a large made-up session, at a
// phone's size with a slowed processor and a delayed network. It times presses in the session's
// places and sheets, a helper key and Send in Control, and the message button, the first character
// typed into the box it opens and Send there. It ends with 1 when the median of a press is over its
// limit. The times depend on the computer and on what else it does, so the load is printed with them.
// It can also count the slow frames of a scroll under the bar of places.

import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

import { openBrowser, routeTerminals } from "./lib/browser.mjs";
import { MANY_BOARD, MANY_SHOWN } from "./lib/many-board.mjs";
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

const USAGE = `usage: node scripts/press-speed.mjs [--binary <path>] [--scroll]

  --binary <path>   the board binary (default target/debug/agent-board)
  --scroll          also scroll a session of a board with many, once with the bar of places
                    blurred and once solid, and print the frames of each and those over 33 ms

It needs the page built into the binary ("npm run build" in web/ before "cargo build -p board-cli";
a debug build reads web/dist as it is now), the Playwright package and its browser.`;

const VIEWPORT = { width: 390, height: 844 };
const CPU_SLOWDOWN = 4;
const REQUEST_DELAY_MS = 50;
const RUNS = 5;
/* Long enough for a press's request, the reading of the board after it and their drawing. */
const SETTLE_MS = 700;
/* In milliseconds, higher for the presses that draw more rows. The opening of a phase's sheet, a
   switch to another place, to the sessions list or to a session, a helper key, what is timed in the
   sheet of a task with much work, the message button, the first character typed and Send have
   none. */
const LIMITS = { tick: 75, open: 80, phase: 75, group: 140 };
const TIMELINE_LINES = 500;
const DIFF_LINES = 2000;
/* A scroll goes down, up and down again, by this much each frame. */
const SCROLL_STEP_PX = 12;
const SCROLL_PASSES = 3;
/* Two frames of a screen that draws 60 a second. */
const SLOW_FRAME_MS = 33;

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
    // A sentence too long for one line of a row, so that rows that wrap are measured too.
    ...(status === "in_progress" && {
      now: {
        text:
          "waits for the bookbinder: the cards of drawers 7 to 12 come back on Thursday, and " +
          "the records of the first six drawers are compared with the catalogue until then",
        since: ago(10),
      },
    }),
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

/* ---------- the work of the task in progress, as answered ---------- */

const MEASURED_TASK = `/phase/${COMPLETED_PHASES + 1}/task/2`;

/* A timeline of `length` lines, each length with a stamp of its own. */
function timeline(length) {
  return {
    stamp: `lines-${length}`,
    reports: true,
    setting: "full",
    tied: true,
    now: null,
    lastEventAt: ago(1),
    waitsOn: null,
    calls: { edits: 0, commands: 0, readsAndSearches: 0, others: length },
    launches: 0,
    agents: { helpers: 0, sum: 0, atLeast: [], taskAgents: 1 },
    lines: times(length, (number) => ({
      kind: "call",
      at: "2026-03-02T09:00:00.000Z",
      text: `filed card ${number} of the card index`,
      marks: [],
    })),
    callsNotKept: 0,
    earlier: null,
  };
}

const CHANGES = {
  changes: {
    files: [
      {
        path: "src/cards.txt",
        change: "added",
        added: DIFF_LINES,
        removed: 0,
        diff: {
          state: "shown",
          text: [
            `@@ -0,0 +1,${DIFF_LINES} @@`,
            ...times(DIFF_LINES, (number) => `+card ${number}`),
            "",
          ].join("\n"),
        },
      },
    ],
    moreFiles: 0,
    sum: { files: 1, added: DIFF_LINES, removed: 0, uncounted: 0 },
    from: "workingFiles",
  },
};

function requestDelay() {
  return new Promise((resolve) => setTimeout(resolve, REQUEST_DELAY_MS));
}

/* ---------- the presses ---------- */

/* Returns how long it was from the browser's time stamp of the first event of `type` that `act`
   brings about to after the next paint, in milliseconds. `shows` is a selector that the page has to
   match by then, so that a press that did nothing, or drew later, is not taken for a fast one. */
async function timeToPaint(tab, type, act, shows) {
  await tab.waitForTimeout(SETTLE_MS);
  await tab.evaluate(
    ([type, shows]) => {
      window.pressed = new Promise((resolve) => {
        addEventListener(
          type,
          (event) => {
            // A frame's callback runs before the frame is painted, the task it queues after that.
            requestAnimationFrame(() =>
              setTimeout(() => {
                const time = performance.now() - event.timeStamp;
                resolve({ time, shown: !!document.querySelector(shows) });
              }),
            );
          },
          { capture: true, once: true },
        );
      });
    },
    [type, shows],
  );
  await act();
  const { time, shown } = await tab.evaluate(() => window.pressed);
  if (!shown) throw new Error(`the page did not show ${shows} after the press`);
  await tab.waitForTimeout(SETTLE_MS);
  return time;
}

/* Taps `target` and times it, which includes the wait until the page gets the click. */
async function timePress(tab, target, shows) {
  await target.scrollIntoViewIfNeeded();
  return timeToPaint(tab, "click", () => target.tap(), shows);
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

/* Like `timePress`, for what may be drawn only once an answer has come: from the time stamp of the
   first event of `type` that `act` brings about to after the paint that follows the first match of
   `shows`. */
async function timeUntilShown(tab, type, act, shows) {
  await tab.waitForTimeout(SETTLE_MS);
  await tab.evaluate(
    ([type, shows]) => {
      window.shownAfter = undefined;
      addEventListener(
        type,
        (event) => {
          const observer = new MutationObserver(() => {
            if (!document.querySelector(shows)) return;
            observer.disconnect();
            requestAnimationFrame(() =>
              setTimeout(() => {
                window.shownAfter = performance.now() - event.timeStamp;
              }),
            );
          });
          observer.observe(document, {
            subtree: true,
            childList: true,
            attributes: true,
          });
        },
        { capture: true, once: true },
      );
    },
    [type, shows],
  );
  await act();
  const time = await tab.waitForFunction(() => window.shownAfter);
  await tab.waitForTimeout(SETTLE_MS);
  return time.jsonValue();
}

/* Times a helper key and Send in the Control view, which is open. All a key shows of its press is its
   pressed state, which the browser gives it with the tap and takes away by the next one, on Send. */
async function timeInputArea(tab) {
  const box = tab.locator('.message-box[data-place="control"]');
  const key = tab.locator("#key-row button:enabled").first();
  const results = { key: [], send: [] };
  for (let run = 1; run <= RUNS; run += 1) {
    results.key.push(await timePress(tab, key, "#key-row button:active"));
    await box.locator("textarea").fill(`Count the cards of drawer ${run}`);
    results.send.push(
      await timePress(
        tab,
        box.locator(".message-send"),
        '.message-box[data-place="control"] .message-send[aria-disabled="true"]',
      ),
    );
  }
  return results;
}

function setHidden(tab, hidden) {
  return tab.evaluate((hidden) => {
    Object.defineProperty(document, "hidden", {
      configurable: true,
      get: () => hidden,
    });
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
}

/* Times the sheet of a task with a long timeline: its opening, the drawing of one more line, for
   which the page asks as it comes back into sight, and the unfolding of a long diff. */
async function timeTaskSheet(tab, address) {
  let told = timeline(TIMELINE_LINES);
  await tab.route(
    new RegExp(`/initiative/phases/${COMPLETED_PHASES + 1}/tasks/2/`),
    async (route) => {
      await requestDelay();
      const isChanges = route.request().url().endsWith("/changes");
      await route.fulfill({ json: isChanges ? CHANGES : told }).catch(() => {});
    },
  );
  await tab.goto(`${address}#${MEASURED}/initiative`);
  const row = tab.locator(`#initiative-work [data-step$="${MEASURED_TASK}"]`);
  const sheet = tab.locator("#opened-row");
  const line = (number) =>
    `#opened-row[open] .timeline-lines > :nth-child(${number})`;
  const results = { "long timeline": [], "sheet's tick": [], "long diff": [] };

  for (let run = 0; run < RUNS; run += 1) {
    if (run) {
      await sheet.getByRole("button", { name: "Close", exact: true }).tap();
      await tab.waitForTimeout(SETTLE_MS);
    }
    await row.scrollIntoViewIfNeeded();
    results["long timeline"].push(
      await timeUntilShown(tab, "click", () => row.tap(), line(TIMELINE_LINES)),
    );
  }

  for (let run = 1; run <= RUNS; run += 1) {
    await setHidden(tab, true);
    told = timeline(TIMELINE_LINES + run);
    results["sheet's tick"].push(
      await timeUntilShown(
        tab,
        "visibilitychange",
        () => setHidden(tab, false),
        line(TIMELINE_LINES + run),
      ),
    );
  }

  await sheet.getByRole("button", { name: "Changes", exact: true }).tap();
  const file = sheet.getByRole("button", { name: /src\/cards\.txt/ });
  for (let run = 0; run < RUNS; run += 1) {
    await file.scrollIntoViewIfNeeded();
    results["long diff"].push(
      await timeUntilShown(
        tab,
        "click",
        () => file.tap(),
        `#opened-row .diff-lines > :nth-child(${DIFF_LINES})`,
      ),
    );
    await file.tap();
    await tab.waitForTimeout(SETTLE_MS);
  }
  return results;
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
        // A sheet on its way out still holds its box, so only an open one counts.
        `body:not(:has(dialog[open] #chk-action-${number})) #items-needs:not(:has(#it-action-${number}))`,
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
  results["to Inbox"] = [];
  results["to Initiative"] = [];
  for (let run = 0; run < RUNS; run += 1) {
    results["to Control"].push(await timePlace("control"));
    await tab.locator("#terminal-frame .xterm-rows").waitFor();
    results["to Inbox"].push(await timePlace("items"));
    results["to Initiative"].push(await timePlace("initiative"));
  }

  await timePlace("control");
  await tab.locator("#terminal-frame .xterm-rows").waitFor();
  Object.assign(results, await timeInputArea(tab));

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

/* Runs `act` on a tab of a phone's size with a slowed processor, and returns what it returns.
   `options` are further ones of the browser's context. */
async function onSlowPhone(browser, options, act) {
  const context = await browser.newContext({
    viewport: VIEWPORT,
    deviceScaleFactor: 2,
    hasTouch: true,
    isMobile: true,
    locale: "en-GB",
    timezoneId: "UTC",
    ...options,
  });
  try {
    const tab = await context.newPage();
    const errors = [];
    tab.on("pageerror", (error) => errors.push(error.message));
    const session = await context.newCDPSession(tab);
    await session.send("Emulation.setCPUThrottlingRate", {
      rate: CPU_SLOWDOWN,
    });
    const result = await act(tab);
    if (errors.length) throw new Error(`the page failed: ${errors.join("; ")}`);
    return result;
  } finally {
    await context.close();
  }
}

/* Scrolls the session's pane under the bar of places, and returns the time of each frame of it. */
function timeScroll(browser, address, contrast) {
  return onSlowPhone(browser, { contrast }, async (tab) => {
    await tab.goto(`${address}#${MANY_SHOWN}`);
    await tab.locator("#it-aisle-1").waitFor();
    await tab.locator(".places-bar").waitFor();
    await tab.waitForTimeout(SETTLE_MS);
    return tab.locator("#page-pane").evaluate(
      (pane, { step, passes }) =>
        new Promise((resolve, reject) => {
          const end = pane.scrollHeight - pane.clientHeight;
          if (end <= 0) {
            reject(new Error("the pane has nothing to scroll"));
            return;
          }
          const frames = [];
          let pass = 0;
          let last;
          function frame(time) {
            if (last !== undefined) frames.push(time - last);
            last = time;
            const down = pass % 2 === 0;
            pane.scrollTop += down ? step : -step;
            if (down ? pane.scrollTop >= end - 1 : pane.scrollTop <= 0)
              pass += 1;
            if (pass < passes) requestAnimationFrame(frame);
            else resolve(frames);
          }
          requestAnimationFrame(frame);
        }),
      { step: SCROLL_STEP_PX, passes: SCROLL_PASSES },
    );
  });
}

async function reportScrolling(browser, address) {
  for (const [name, contrast] of [
    ["blurred", "no-preference"],
    ["solid", "more"],
  ]) {
    const frames = await timeScroll(browser, address, contrast);
    const slow = frames.filter((time) => time > SLOW_FRAME_MS).length;
    console.log(
      `scroll, ${name.padEnd(7)} ${frames.length} frames, ${slow} over ${SLOW_FRAME_MS} ms`,
    );
  }
}

/* Has the measured session take messages, the server's delivery of them stood in for. */
async function standInDelivery(tab) {
  const messages = [];
  await tab.route(
    (url) => url.pathname === "/api/board",
    async (route) => {
      await requestDelay();
      try {
        const response = await route.fetch();
        const board = await response.json();
        const session = board.sessions.find(({ id }) => id === MEASURED);
        Object.assign(session, { takesMessages: true, messages });
        await route.fulfill({ response, json: board });
      } catch {
        // The context closed while the request waited.
      }
    },
  );
  await tab.route(`**/api/sessions/${MEASURED}/messages`, async (route) => {
    await requestDelay();
    const id = `message-${messages.length + 1}`;
    // Delivered, so that the next character typed takes its line away again.
    messages.push({ id, state: "delivered" });
    await route.fulfill({ json: { id } });
  });
}

/* Times the message button until the box it opens is drawn, the first character typed into its field
   until that is drawn, and Send. */
async function timeMessage(tab, address) {
  await standInDelivery(tab);
  await tab.goto(`${address}#${MEASURED}`);
  const button = tab.locator(
    "#message-button[aria-expanded]:not([data-dimmed])",
  );
  const box = '#message-foot[data-floating="open"]';
  const field = tab.locator("#message-foot .message-text");
  const results = { "message box": [], "first letter": [], "box's send": [] };

  await button.waitFor();
  for (let run = 0; run < RUNS; run += 1) {
    results["message box"].push(await timePress(tab, button, box));
    await tab.locator(".message-close").tap();
  }

  await tab.waitForTimeout(SETTLE_MS);
  await button.tap();
  for (let run = 0; run < RUNS; run += 1) {
    results["first letter"].push(
      await timeToPaint(
        tab,
        "keydown",
        () => tab.keyboard.press("a"),
        // Only an empty field shows its placeholder.
        "#message-foot .message-text:not(:placeholder-shown)",
      ),
    );
    await field.fill("");
  }

  for (let run = 0; run < RUNS; run += 1) {
    await field.fill("Count the returns of the week before you close the list");
    results["box's send"].push(
      await timePress(
        tab,
        tab.locator("#message-foot .message-send"),
        "#message-foot li.sent-message",
      ),
    );
  }
  return results;
}

/* Like `onSlowPhone`, with each request delayed and the terminals stood in for. */
function onDelayedPhone(browser, act) {
  return onSlowPhone(browser, {}, async (tab) => {
    await tab.route("**/*", async (route) => {
      await requestDelay();
      // A request still waiting when the context closes has nothing to go on to.
      await route.continue().catch(() => {});
    });
    await routeTerminals(tab, TERMINAL_OUTPUT);
    return act(tab);
  });
}

async function measure(browser, address) {
  const presses = await onDelayedPhone(browser, async (tab) => {
    await tab.goto(`${address}#${MEASURED}`);
    await tab.locator("#it-action-1").waitFor();
    return {
      ...(await timePresses(tab, address)),
      // Last, so that nothing of it is in the presses' times.
      ...(await timeTaskSheet(tab, address)),
    };
  });
  // On a page of its own, as the other presses are of a session that takes no messages.
  const message = await onDelayedPhone(browser, (tab) =>
    timeMessage(tab, address),
  );
  return { ...presses, ...message };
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
      scroll: { type: "boolean", default: false },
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
    if (values.scroll) {
      const many = await startBoard(run, { binary, name: "many" });
      await many.addSessions(MANY_BOARD);
      await reportScrolling(browser, many.address);
    }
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
