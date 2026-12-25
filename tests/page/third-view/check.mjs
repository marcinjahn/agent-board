#!/usr/bin/env node
// Shows in a browser that a view module the board does not ship, written from
// docs/custom-views.md, gets the frame of a view and works on desk and phone. The browser is given
// the module, its script line and the session's `views`; the board is the throwaway one of
// scripts/page-pictures.mjs. Needs `playwright-cli` on PATH and a built board, so it is not one of
// the `node --test` tests.

import { execFile, spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import readline from "node:readline";
import { fileURLToPath } from "node:url";
import { parseArgs, promisify } from "node:util";

const USAGE = `usage: node tests/page/third-view/check.mjs [--binary <path>] [--out <directory>]

  --binary <path>     the board binary (default target/debug/session-board)
  --out <directory>   also take a picture of each arrangement`;

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PICTURES_SCRIPT = path.join(HERE, "../../../scripts/page-pictures.mjs");
const BROWSER_SESSION = `third-view-${process.pid}`;

const ARRANGEMENTS = [
  { name: "desk", width: 1440, height: 900, arrangement: "desk" },
  {
    name: "desk-control-closed",
    width: 1440,
    height: 900,
    arrangement: "desk",
    closeControl: true,
  },
  { name: "narrow", width: 1024, height: 768, arrangement: "narrow" },
  { name: "phone", width: 375, height: 667, arrangement: "phone", phone: true },
];

/* Runs inside `playwright-cli run-code`, so it uses nothing but its arguments. */
async function checkInBrowser(page, job) {
  const { size, sid, prefix } = job;
  const context = await page
    .context()
    .browser()
    .newContext({
      viewport: { width: size.width, height: size.height },
      deviceScaleFactor: size.phone ? 2 : 1,
      hasTouch: !!size.phone,
      isMobile: !!size.phone,
      reducedMotion: "reduce",
    });
  const passed = [];
  let step = "opening the page";
  try {
    const tab = await context.newPage();
    tab.setDefaultTimeout(10000);
    const errors = [];
    tab.on("pageerror", (error) => errors.push(error.message));

    const expect = (holds, what) => {
      if (!holds) throw new Error(`expected ${what}`);
    };
    const equal = (actual, expected, what) =>
      expect(
        JSON.stringify(actual) === JSON.stringify(expected),
        `${what} to be ${JSON.stringify(expected)}, not ${JSON.stringify(actual)}`,
      );
    const start = (name) => {
      if (step) passed.push(step);
      step = name;
    };

    /* What the browser gets that no board sends. */
    await tab.route(
      (url) => url.pathname === "/",
      async (route) => {
        const response = await route.fetch();
        const parts = (await response.text()).split(
          '<script src="board.js"></script>',
        );
        expect(parts.length === 2, "one script line of board.js in the page");
        await route.fulfill({
          response,
          body: parts.join(
            '<script src="views/reading-list.js"></script>\n<script src="board.js"></script>',
          ),
        });
      },
    );
    await tab.route(
      (url) => url.pathname === "/views/reading-list.js",
      (route) =>
        route.fulfill({
          contentType: "text/javascript; charset=utf-8",
          body: job.module,
        }),
    );
    await tab.route(
      (url) => url.pathname === "/api/board",
      async (route) => {
        const response = await route.fetch();
        const board = await response.json();
        const session = board.sessions.find((known) => known.id === sid);
        session.views = ["reading-list"];
        session.declaredViews = ["reading-list"];
        await route.fulfill({ response, json: board });
      },
    );
    await tab.routeWebSocket(/\/api\/sessions\/[^/]+\/terminal$/, (socket) => {
      socket.send(JSON.stringify({ type: "reset" }));
      socket.send(JSON.stringify({ type: "size", cols: 80, rows: 24 }));
      socket.onMessage(() => {});
    });

    const write = async (id, fields) => {
      const reply = await tab.request.patch(
        `${job.address}api/sessions/${sid}/items/${id}`,
        { data: fields },
      );
      expect(
        reply.ok(),
        `the write of ${id} to be taken: ${await reply.text()}`,
      );
    };
    const book = (number) => `${prefix}book-${String(number).padStart(2, "0")}`;

    const view = tab.locator('.custom-view[data-view="reading-list"]');
    const head = view.locator(".view-fold");
    const count = view.locator(".view-count");
    const bookRows = view.locator("li[data-item]");
    const group = view.locator("li:not([data-item]) button.fold");
    const rowOf = (number) => view.locator(`#it-${book(number)}`);
    const shownBooks = () =>
      bookRows.evaluateAll((rows) =>
        rows.map((row) => row.getAttribute("data-item")),
      );
    const until = async (what, holds) => {
      const deadline = Date.now() + 10000;
      while (!(await holds())) {
        expect(Date.now() < deadline, what);
        await tab.waitForTimeout(100);
      }
    };
    const countIs = (number) =>
      until(
        `the count ${number}`,
        async () => (await count.textContent()) === String(number),
      );
    const noSidewaysScroll = async () =>
      equal(
        await tab.evaluate(() =>
          [
            document.documentElement,
            document.getElementById("main-scroll"),
            document.querySelector('[data-view="reading-list"]'),
          ]
            .filter((el) => el && el.scrollWidth > el.clientWidth)
            .map((el) => el.id || el.tagName),
        ),
        [],
        "what scrolls sideways",
      );

    await tab.goto(`${job.address}#${sid}`);

    start("the arrangement");
    await view.waitFor();
    equal(
      await tab.locator(".wrap").getAttribute("data-arrangement"),
      size.arrangement,
      "the arrangement",
    );
    if (size.closeControl) {
      await tab.locator("#terminal-close").click();
      await tab.locator(".wrap[data-rail]").waitFor();
    } else if (size.arrangement === "desk") {
      await tab.locator("#control").waitFor();
    }

    start("the frame, the label and the empty sentence");
    equal(
      await view.locator(".view-title > :first-child").textContent(),
      "Reading list",
      "the title",
    );
    await countIs(0);
    equal(
      await head.getAttribute("aria-expanded"),
      "true",
      "the view unfolded",
    );
    equal(
      await view.locator(".view-empty").textContent(),
      "No books on the list",
      "the empty sentence",
    );
    equal(await bookRows.count(), 0, "no book rows");
    const label = tab.locator("#session h1 .chip");
    equal(await label.allTextContents(), ["Library member"], "the label");
    expect(await label.isVisible(), "the label to be seen");

    start("the rows");
    // Book 0 is returned at first, so that reopening it brings a row above all others.
    await write(book(0), {
      kind: "book",
      title: "The Lighthouse Keeper's Almanac",
      status: "done",
    });
    for (let number = 1; number <= 20; number += 1)
      await write(book(number), {
        kind: "book",
        title: `Made-up volume ${number}`,
        bookState: number % 5 === 0 ? "overdue" : "reading",
        linkLabel: "Library entry",
        url: `https://library.example.org/books/${"x".repeat(80)}${number}`,
        note: number === 3 ? "y".repeat(160) : `Lent from shelf ${number}.`,
      });
    for (const number of [21, 22])
      await write(book(number), {
        kind: "book",
        title: `Returned volume ${number}`,
        bookState: "returned",
        note: number === 22 ? "Had a torn marbled endpaper." : "",
        status: "done",
      });
    await write(`${prefix}card`, { kind: "action", title: "Renew the card" });
    const current = Array.from({ length: 20 }, (_, index) => book(index + 1));
    await countIs(20);
    await until(
      "the group of 3 returned books",
      async () => (await group.textContent()) === "3 returned",
    );
    equal(await shownBooks(), current, "the books shown");
    equal(await view.locator(".view-empty").count(), 0, "no empty sentence");
    equal(await group.getAttribute("aria-expanded"), "false", "a folded group");
    equal(await rowOf(7).locator(".ord").textContent(), "7", "the number");
    equal(await rowOf(5).locator(".chip").textContent(), "Overdue", "the chip");
    equal(
      await rowOf(7).locator(".why").textContent(),
      "Lent from shelf 7.",
      "the note",
    );
    equal(
      await rowOf(7).locator("a").getAttribute("target"),
      "_blank",
      "a link that opens in a new tab",
    );
    equal(await rowOf(7).locator("button.idc").count(), 1, "the id button");
    equal(
      await tab.locator(`#app [data-item^="${prefix}book-"]`).count(),
      20,
      "no book in the page's own lists",
    );
    await noSidewaysScroll();
    if (job.picture)
      await tab.screenshot({ path: job.picture, animations: "disabled" });

    start("rows kept by key over an update");
    await bookRows.evaluateAll((rows) =>
      rows.forEach((row) => (row.keptAs = row.id)),
    );
    await write(book(2), { note: "Renewed once." });
    await until(
      "the new note",
      async () =>
        (await rowOf(2).locator(".why").textContent()) === "Renewed once.",
    );
    equal(await shownBooks(), current, "the books shown");
    equal(
      await bookRows.evaluateAll((rows) =>
        rows.filter((row) => row.keptAs !== row.id).map((row) => row.id),
      ),
      [`it-${book(2)}`],
      "the rows drawn anew",
    );

    start("j and k");
    const focused = () =>
      tab.evaluate(() => document.activeElement.getAttribute("data-item"));
    await tab.evaluate(() => document.activeElement.blur());
    await tab.keyboard.press("j");
    equal(await focused(), book(1), "the first row of the cursor");
    for (const id of [...current.slice(1), `${prefix}card`]) {
      await tab.keyboard.press("j");
      equal(await focused(), id, "the next row of the cursor");
    }
    await tab.keyboard.press("k");
    equal(await focused(), book(20), "the row before");

    start("the group's fold");
    await group.click();
    const all = [...current, book(0), book(21), book(22)];
    await until(
      "the returned books",
      async () => (await bookRows.count()) === 23,
    );
    equal(await shownBooks(), all, "the books shown");
    await rowOf(20).focus();
    await tab.keyboard.press("j");
    equal(await focused(), book(0), "the cursor past the group's row");
    await write(book(4), { bookState: "overdue" });
    await until(
      "the new state",
      async () => (await rowOf(4).locator(".chip").textContent()) === "Overdue",
    );
    equal(await group.getAttribute("aria-expanded"), "true", "an open group");
    equal(await shownBooks(), all, "the books shown after an update");

    start("the view's fold");
    await head.click();
    await until(
      "no rows in a folded view",
      async () => (await bookRows.count()) === 0,
    );
    await write(book(23), { kind: "book", title: "A late arrival" });
    await countIs(21);
    equal(await head.getAttribute("aria-expanded"), "false", "a folded view");
    equal(await bookRows.count(), 0, "no rows after an update");
    await tab.reload();
    await countIs(21);
    equal(
      await head.getAttribute("aria-expanded"),
      "false",
      "a view folded after a reload",
    );
    await head.click();
    await until("the rows", async () => (await bookRows.count()) === 24);
    equal(
      await group.getAttribute("aria-expanded"),
      "true",
      "a group open after a reload",
    );
    await group.click();
    await until("a folded group", async () => (await bookRows.count()) === 21);

    start("the search");
    const search = tab.locator("#q");
    await search.fill("marbled endpaper");
    await until(
      "the one book found",
      async () => (await bookRows.count()) === 1,
    );
    equal(await shownBooks(), [book(22)], "what a folded group hides is found");
    equal(await group.count(), 0, "no group row in a search");
    await noSidewaysScroll();
    await search.fill("renew the card");
    await until(
      "no view where no book matches",
      async () => (await view.count()) === 0,
    );
    await search.fill("");
    await until("the view again", async () => (await bookRows.count()) === 21);
    equal(
      await group.getAttribute("aria-expanded"),
      "false",
      "the folds left as they were",
    );
    await search.blur();

    start("a row above what is looked at");
    const anchor = rowOf(10);
    await anchor.evaluate((row) => row.scrollIntoView({ block: "center" }));
    const place = () =>
      anchor.evaluate((row) => ({
        top: row.getBoundingClientRect().top,
        scroll:
          document.getElementById("main-scroll").scrollTop +
          document.scrollingElement.scrollTop,
      }));
    await tab.waitForTimeout(400);
    const before = await place();
    await write(book(0), { status: "open" });
    await countIs(22);
    equal((await shownBooks())[0], book(0), "the reopened book at the top");
    const after = await place();
    expect(
      after.scroll > before.scroll,
      `the scroll to have followed, from ${before.scroll} to ${after.scroll}`,
    );
    expect(
      Math.abs(after.top - before.top) <= 1,
      `the row looked at to stay at ${before.top}, not ${after.top}`,
    );
    await noSidewaysScroll();

    start(null);
    equal(errors, [], "no error of the page");
    return { passed };
  } catch (error) {
    return { passed, failed: `${step}: ${error.message}` };
  } finally {
    await context.close();
  }
}

/* What has to be stopped at the end, the latest first. */
const stops = [];
let cleaning = null;

function cleanUp() {
  cleaning ??= (async () => {
    for (const stop of stops.reverse())
      await stop().catch((error) => console.error(error.message));
  })();
  return cleaning;
}

/* The board of the pictures script, with a session that has no items, and its address. */
async function startBoard(root, binary) {
  const args = [PICTURES_SCRIPT, "--serve", "--scene", "empty"];
  if (binary) args.push("--binary", path.resolve(binary));
  const server = spawn(process.execPath, args, {
    env: { ...process.env, TMPDIR: root },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const exited = new Promise((resolve) => server.once("close", resolve));
  stops.push(async () => {
    server.kill("SIGTERM");
    await exited;
  });
  let errors = "";
  server.stderr.setEncoding("utf8").on("data", (text) => (errors += text));
  for await (const line of readline.createInterface({ input: server.stdout })) {
    const url = new URL(line);
    return { address: `${url.origin}/`, sid: url.hash.slice(1) };
  }
  await exited;
  throw new Error(`the board did not start: ${errors}`);
}

/* A browser of its own, in a session and a home of its own. */
async function openBrowser(root) {
  for (const part of ["home", "tmp", "sessions"])
    fs.mkdirSync(path.join(root, part));
  const env = {
    PATH: [path.dirname(process.execPath), process.env.PATH].join(
      path.delimiter,
    ),
    LANG: "C.UTF-8",
    HOME: path.join(root, "home"),
    TMPDIR: path.join(root, "tmp"),
    PLAYWRIGHT_DAEMON_SESSION_DIR: path.join(root, "sessions"),
  };
  const cli = async (...args) => {
    const { stdout } = await promisify(execFile)(
      "playwright-cli",
      [`-s=${BROWSER_SESSION}`, ...args],
      { env, cwd: root, maxBuffer: 1 << 24 },
    );
    return stdout;
  };
  stops.push(() => cli("close"));
  await cli("open", "--browser=chrome");

  return async (job) => {
    const file = path.join(root, "job.js");
    fs.writeFileSync(
      file,
      `async page => (${checkInBrowser})(page, ${JSON.stringify(job)})`,
    );
    const reply = await cli("--raw", "run-code", `--filename=${file}`);
    try {
      return JSON.parse(reply);
    } catch {
      throw new Error(reply.trim());
    }
  };
}

async function main() {
  const { values } = parseArgs({
    options: {
      binary: { type: "string" },
      out: { type: "string" },
      help: { type: "boolean", default: false },
    },
  });
  if (values.help) return console.log(USAGE);
  const out = values.out && path.resolve(values.out);
  if (out) fs.mkdirSync(out, { recursive: true });

  for (const [signal, status] of [
    ["SIGINT", 130],
    ["SIGTERM", 143],
    ["SIGHUP", 129],
  ])
    process.on(signal, () => cleanUp().finally(() => process.exit(status)));
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "third-view-"));
  stops.push(async () =>
    fs.rmSync(root, { recursive: true, force: true, maxRetries: 10 }),
  );
  try {
    const board = await startBoard(root, values.binary);
    const check = await openBrowser(root);
    const module = fs.readFileSync(path.join(HERE, "reading-list.js"), "utf8");
    let written = [];
    for (const [index, size] of ARRANGEMENTS.entries()) {
      // The books of the arrangement before are dropped, so that each starts with none.
      for (const id of written)
        await fetch(`${board.address}api/sessions/${board.sid}/items/${id}`, {
          method: "PATCH",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ status: "dropped" }),
        });
      const prefix = `a${index}-`;
      written = [
        ...Array.from(
          { length: 24 },
          (_, number) => `${prefix}book-${String(number).padStart(2, "0")}`,
        ),
        `${prefix}card`,
      ];
      const { passed, failed } = await check({
        ...board,
        size,
        prefix,
        module,
        picture: out && path.join(out, `${size.name}.png`),
      });
      const name = `${size.name} ${size.width}x${size.height}`;
      if (failed) {
        process.exitCode = 1;
        console.error(`FAIL ${name}: ${failed}`);
      } else console.log(`ok ${name}: ${passed.length} checks`);
    }
  } finally {
    await cleanUp();
  }
}

main().catch((error) => {
  console.error(error.message);
  process.exitCode = 1;
});
