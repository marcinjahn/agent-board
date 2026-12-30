import fs from "node:fs";
import path from "node:path";

import type { Page } from "@playwright/test";

import {
  runProgram,
  ThrowawayRun,
} from "../../../scripts/lib/throwaway-board.mjs";
import type {
  TaskChangesAnswer,
  TaskTimeline,
  TimelineLine,
} from "../../src/payloads";
import timelineSample from "../fixtures/payloads/task-timeline";
import { BoardReplies, changeSession } from "./board-replies";
import {
  boardRead,
  openedSheet,
  openItem,
  rowOf,
  scrollRowTo,
} from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
import {
  accounts,
  machineReply,
  measured,
  NOW,
  Resources,
  usageReply,
} from "./support/resources";
import { expect, test as base } from "./support/test";

const WEB = path.resolve(import.meta.dirname, "../..");

/* A page build that has the made-up view besides the shipped ones. */
const test = base.extend<{ servedPage: void }, { pageBuild: string }>({
  pageBuild: [
    async ({}, use) => {
      const run = new ThrowawayRun("third-view");
      try {
        const directory = path.join(run.directory, "page");
        await runProgram(
          process.execPath,
          [
            path.join(WEB, "node_modules/vite/bin/vite.js"),
            "build",
            "--outDir",
            directory,
            "--emptyOutDir",
            // Two workers may build at once, each into a directory of its own.
            "--bypass-lock",
          ],
          {
            cwd: WEB,
            env: {
              ...process.env,
              // Playwright sets "test", with which Vite makes another build.
              NODE_ENV: "production",
              BOARD_EXTRA_VIEWS: path.join(WEB, "tests/fixtures/third-view"),
            },
          },
        );
        await use(directory);
      } finally {
        await run.end();
      }
    },
    { scope: "worker" },
  ],

  servedPage: [
    async ({ context, board, pageBuild }, use) => {
      const files = new Map(
        fs
          .readdirSync(pageBuild, { recursive: true, withFileTypes: true })
          .filter((entry) => entry.isFile())
          .map((entry) => path.join(entry.parentPath, entry.name))
          .map((file) => [`/${path.relative(pageBuild, file)}`, file]),
      );
      files.set("/", path.join(pageBuild, "index.html"));
      const { origin } = new URL(board.address);
      await context.route(
        (url) => url.origin === origin && files.has(url.pathname),
        (route) =>
          route.fulfill({
            path: files.get(new URL(route.request().url()).pathname),
          }),
      );
      await use();
    },
    { auto: true },
  ],
});

test.use({ contextOptions: { reducedMotion: "reduce" } });

const ARRANGEMENTS = [
  {
    name: "at a desk",
    viewport: { width: 1440, height: 900 },
    arrangement: "desk",
  },
  {
    name: "at a desk with the Control view closed",
    viewport: { width: 1440, height: 900 },
    arrangement: "desk",
    closed: true,
  },
  {
    name: "on a phone",
    viewport: { width: 375, height: 667 },
    arrangement: "phone",
  },
];

const book = (number: number) => `book-${String(number).padStart(2, "0")}`;

/* What is wider than its place, of all that could make the page scroll sideways. */
function tooWide(page: Page): Promise<string[]> {
  return page
    .locator('html, #page-pane, #main-scroll, [data-view="reading-list"]')
    .evaluateAll((elements) =>
      elements
        .filter((element) => element.scrollWidth > element.clientWidth)
        .map((element) => element.id || element.tagName),
    );
}

for (const { name, viewport, arrangement, closed = false } of ARRANGEMENTS)
  test.describe(name, () => {
    test.use({ viewport });
    test.skip(
      ({ isMobile }) => isMobile !== (arrangement === "phone"),
      "the arrangement of the other project",
    );

    test("a view the board does not ship has its frame, rows, folds and search", async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add();
      const replies = await BoardReplies.of(page);
      // A server names only the views it knows.
      replies.change((reply) =>
        changeSession(reply, sid, {
          views: ["reading-list"],
          declaredViews: ["reading-list"],
        }),
      );
      const write = async (id: string, fields: object) => {
        const reply = await page.request.patch(
          `/api/sessions/${sid}/items/${id}`,
          { data: fields },
        );
        expect(reply.ok(), `${id}: ${await reply.text()}`).toBe(true);
      };

      const view = page.locator('.custom-view[data-view="reading-list"]');
      const count = view.locator(".grouped-head .grouped-number");
      const rows = view.locator("li[data-item]");
      const group = view.locator("li.group-row button.grouped-label");
      const empty = view.getByText("No books on the list");
      const rowOf = (number: number) => view.locator(`#it-${book(number)}`);
      const showsBooks = (numbers: number[], message: string) =>
        expect
          .poll(
            () =>
              rows.evaluateAll((all) =>
                all.map((row) => row.getAttribute("data-item")),
              ),
            { message },
          )
          .toEqual(numbers.map(book));

      await page.clock.install();
      await page.goto(`/#${sid}`);

      await test.step("the arrangement", async () => {
        await expect(view).toBeVisible();
        await expect(page.locator(".wrap")).toHaveAttribute(
          "data-arrangement",
          arrangement,
        );
        if (closed) {
          await page.locator("#terminal-close").click();
          await expect(
            page.locator('.wrap[data-rails~="control"]'),
          ).toBeVisible();
        } else if (arrangement === "desk")
          await expect(page.locator("#control")).toBeVisible();
      });

      await test.step("the frame, the label and the empty sentence", async () => {
        await expect(
          view.locator(".grouped-head .grouped-label"),
        ).toContainText("Reading list");
        await expect(view.locator(".view-subject")).toHaveText(
          "Summer reading",
        );
        await expect(count).toHaveText("0");
        await expect(empty).toBeVisible();
        await expect(rows).toHaveCount(0);
        const label = page.locator("#session :is(h1, .head-quiet) .chip");
        await expect(label).toHaveText(["Library member"]);
        await expect(label).toBeVisible();
      });

      const current = Array.from({ length: 20 }, (_, index) => index + 1);
      await test.step("the rows", async () => {
        // Book 0 is returned at first, so that reopening it brings a row above all others.
        await write(book(0), {
          kind: "book",
          title: "The Lighthouse Keeper's Almanac",
          status: "done",
        });
        for (const number of current)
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
        await write("card", { kind: "action", title: "Renew the card" });
        await replies.read();

        await expect(count).toHaveText("20");
        await expect(group).toHaveAccessibleName("Returned 3");
        await expect(group).toHaveAttribute("aria-expanded", "false");
        await showsBooks(current, "the books that are not returned");
        await expect(empty).toHaveCount(0);
        await expect(rowOf(7).locator(".ord")).toHaveText("7");
        await expect(rowOf(5).locator(".chip")).toHaveText("Overdue");
        await expect(rowOf(7).locator(".why")).toHaveText("Lent from shelf 7.");
        await expect(rowOf(7).locator("a")).toHaveAttribute("target", "_blank");
        await expect(rowOf(7).locator("button.idc")).toHaveCount(1);
        await expect(
          page.locator('#app [data-item^="book-"]'),
          "no book is in the page's own lists",
        ).toHaveCount(20);
        expect(await tooWide(page)).toEqual([]);
      });

      await test.step("an update draws only its own row anew", async () => {
        await rows.evaluateAll((all) =>
          all.forEach((row) => Object.assign(row, { keptAs: row.id })),
        );
        await write(book(2), { note: "Renewed once." });
        await replies.read();
        await expect(rowOf(2).locator(".why")).toHaveText("Renewed once.");
        await showsBooks(current, "the same books after the update");
        expect(
          await rows.evaluateAll((all) =>
            all
              .filter((row) => !("keptAs" in row) || row.keptAs !== row.id)
              .map((row) => row.id),
          ),
        ).toEqual([`it-${book(2)}`]);
      });

      await test.step("the cursor", async () => {
        const card = page.locator('#app [data-item="card"]');
        await page.evaluate(() =>
          (document.activeElement as HTMLElement | null)?.blur(),
        );
        for (const row of [card, ...current.map(rowOf)]) {
          await page.keyboard.press("j");
          await expect(row).toBeFocused();
        }
        await page.keyboard.press("k");
        await expect(rowOf(19)).toBeFocused();
      });

      await test.step("the group's fold", async () => {
        const all = [...current, 0, 21, 22];
        await group.click();
        await showsBooks(all, "the returned books too");
        await rowOf(20).focus();
        await page.keyboard.press("j");
        await expect(
          rowOf(0),
          "the cursor passes the group's row",
        ).toBeFocused();
        await write(book(4), { bookState: "overdue" });
        await replies.read();
        await expect(rowOf(4).locator(".chip")).toHaveText("Overdue");
        await expect(group).toHaveAttribute("aria-expanded", "true");
        await showsBooks(all, "the same books after the update");
      });

      await test.step("the group's fold is remembered over a reload", async () => {
        await write(book(23), { kind: "book", title: "A late arrival" });
        await replies.read();
        await expect(count).toHaveText("21");

        await page.reload();
        await expect(count).toHaveText("21");
        await expect(rows).toHaveCount(24);
        await expect(group).toHaveAttribute("aria-expanded", "true");
        await group.click();
        await expect(rows).toHaveCount(21);
      });

      await test.step("the search", async () => {
        const search = page.locator("#q");
        await search.fill("marbled endpaper");
        await showsBooks([22], "a book that the folded group hides");
        await expect(group).toHaveCount(0);
        expect(await tooWide(page)).toEqual([]);
        await search.fill("renew the card");
        await expect(view).toHaveCount(0);
        await search.fill("");
        await expect(rows).toHaveCount(21);
        await expect(group).toHaveAttribute("aria-expanded", "false");
        await search.blur();
      });

      await test.step("a new row above what is read", async () => {
        const read = rowOf(10);
        const scroller = page.locator(
          arrangement === "desk" ? "#main-scroll" : "#page-pane",
        );
        await scrollRowTo(scroller, read, 300);
        const { top } = await rectangleOf(read);
        const scrolled = (await scrollOf(scroller)).top;
        await write(book(0), { status: "open" });
        await replies.read();
        await expect(count).toHaveText("22");
        await expect(rows.first()).toHaveId(`it-${book(0)}`);
        await expect
          .poll(async () => Math.abs((await rectangleOf(read)).top - top), {
            message: "how far the row is from its place",
          })
          .toBeLessThanOrEqual(1);
        expect((await scrollOf(scroller)).top).toBeGreaterThan(scrolled);
        expect(await tooWide(page)).toEqual([]);
      });
    });
  });

/* What tests/fixtures/render-count.js counted since the last call. */
function rendersSince(page: Page) {
  return page.evaluate(() => {
    const { renders } = window as unknown as {
      renders: {
        root: number;
        rows: { group: string; id: string }[];
        sheet: (string | null)[];
      };
    };
    const counted = {
      root: renders.root,
      rows: renders.rows,
      sheet: renders.sheet,
    };
    renders.root = 0;
    renders.rows = [];
    renders.sheet = [];
    return counted;
  });
}

/* The lines of a timeline and the diffs that it counted since the last call. */
function workRendersSince(page: Page) {
  return page.evaluate(() => {
    const { renders } = window as unknown as {
      renders: { lines: string[]; diffs: string[] };
    };
    const counted = { lines: renders.lines, diffs: renders.diffs };
    renders.lines = [];
    renders.diffs = [];
    return counted;
  });
}

test(
  "a press and a poll render no more of the page than they change",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add();
    const at = "2026-03-04T08:00:00Z";
    const crate = (id: string, order: number, fields: object) => ({
      id,
      kind: "action",
      status: "open",
      title: `Shelve crate ${order}`,
      order,
      createdAt: at,
      updatedAt: at,
      ...fields,
    });
    const items = [
      ...Array.from({ length: 22 }, (_, index) =>
        crate(`open-${index + 1}`, index + 1, {}),
      ),
      crate("pick", 23, {
        kind: "decision",
        title: "Which aisle takes the crates",
        options: [{ label: "North aisle" }, { label: "South aisle" }],
      }),
      ...Array.from({ length: 8 }, (_, index) =>
        crate(`shelved-${index + 1}`, index + 24, {
          status: "done",
          resolvedAt: at,
        }),
      ),
    ];
    const replies = await BoardReplies.of(page);
    replies.change((reply) => changeSession(reply, sid, { items }));

    /* Time stands still, so that the page polls only where a step reads the board. */
    const start = new Date("2026-03-04T10:00:00Z");
    await page.clock.install({ time: start });
    await page.clock.pauseAt(new Date(start.getTime() + 1000));
    /* The readings move the clock on, and a terminal that stays silent for so long is drawn anew. */
    await page.addInitScript(() =>
      localStorage.setItem("agent-board.terminal", "closed"),
    );
    await page.goto(`/#${sid}`);
    const rows = page.locator("#main-items button[data-item]");
    const finished = page.locator("#finished-items-toggle");

    await test.step("the counter counts", async () => {
      await expect(rows).toHaveCount(23);
      const { root, rows: rendered } = await rendersSince(page);
      expect(root).toBeGreaterThan(0);
      expect(new Set(rendered.map(({ id }) => id)).size).toBe(23);
      /* What the first draw leaves for a frame or a timer is done with. */
      await replies.read();
      await replies.read();
      await rendersSince(page);
    });

    let answer!: () => void;
    const answered = new Promise<void>((resolve) => (answer = resolve));
    /* The server has no such item, so the answer is made up. */
    await page.route("**/items/open-3/user", async (route) => {
      await answered;
      await route.fulfill({ json: {} });
    });

    try {
      await test.step("opening an item", async () => {
        await openItem(page, "open-3");
        expect(await rendersSince(page)).toEqual({
          root: 1,
          rows: [],
          sheet: ["open-3"],
        });
      });

      await test.step("a tick", async () => {
        await page.locator("#chk-open-3").click();
        await expect(openedSheet(page)).toBeHidden();
        await expect(rowOf(page, "open-3")).toHaveCount(0);
        await expect(finished).toContainText("9");
        expect(await rendersSince(page)).toEqual({
          root: 1,
          rows: [],
          sheet: [null],
        });
      });

      await test.step("the board that confirms it", async () => {
        const saved = items.map((item) =>
          item.id === "open-3"
            ? { ...item, user: { done: true, at: start.toISOString() } }
            : item,
        );
        replies.change((reply) => changeSession(reply, sid, { items: saved }));
        /* The page reads the board once it has the answer. A poll that starts before then draws the
           new board but cannot end the pending tick, which takes a second draw. */
        const ownRead = boardRead(page);
        answer();
        await (await ownRead).finished();
        /* The row is folded away, so only the next readings tell that the answer is drawn. */
        await replies.read();
        await replies.read();
        const { root, rows: rendered, sheet } = await rendersSince(page);
        expect(root).toBeLessThanOrEqual(1);
        expect(rendered).toEqual([]);
        expect(sheet).toEqual([]);
      });
    } finally {
      /* The end of the test waits for every held request, also after a failure. */
      answer();
    }

    let answerPick!: () => void;
    const pickAnswered = new Promise<void>((resolve) => (answerPick = resolve));
    /* Unanswered until the last count, so that nothing but the presses is counted. */
    await page.route("**/items/pick/user", async (route) => {
      await pickAnswered;
      await route.fulfill({ json: {} });
    });

    try {
      await test.step("answering in the sheet", async () => {
        await openItem(page, "pick");
        expect(await rendersSince(page)).toEqual({
          root: 1,
          rows: [],
          sheet: ["pick"],
        });
        await page.locator("#opt-pick-0").click();
        await expect(openedSheet(page)).toBeHidden();
        await expect(finished).toContainText("10");
        expect(await rendersSince(page)).toEqual({
          root: 1,
          rows: [],
          sheet: [null],
        });
      });

      await test.step("opening a group", async () => {
        await finished.click();
        await expect(rowOf(page, "open-3")).toContainText(
          "Claude has seen it.",
        );
        const { root, rows: rendered, sheet } = await rendersSince(page);
        expect(root).toBe(1);
        expect(rendered.map(({ group }) => group)).toEqual(
          Array(5).fill("finished-items"),
        );
        expect(sheet).toEqual([]);
      });

      await test.step("a poll that finds nothing new", async () => {
        /* The page asks again only once it has taken the answer before, so the first is drawn by
           now if it is drawn at all. */
        await replies.read();
        await replies.read();
        expect(await rendersSince(page)).toEqual({
          root: 0,
          rows: [],
          sheet: [],
        });
      });

      const lines: TimelineLine[] = Array.from({ length: 5 }, (_, index) => ({
        kind: "call",
        at: `2026-03-02T08:0${index}:00.000Z`,
        text: `filed card ${index + 1}`,
        marks: [],
      }));
      let told: TaskTimeline = {
        ...timelineSample,
        lines,
        earlier: null,
        waitsOn: null,
      };
      const added = Array.from(
        { length: 2000 },
        (_, index) => `+card ${index}`,
      );
      const changes: TaskChangesAnswer = {
        changes: {
          files: [
            {
              path: "src/cards.txt",
              change: "added",
              added: added.length,
              removed: 0,
              diff: {
                state: "shown",
                text: `@@ -0,0 +1,${added.length} @@\n${added.join("\n")}\n`,
              },
            },
          ],
          moreFiles: 0,
          sum: { files: 1, added: added.length, removed: 0, uncounted: 0 },
          from: "workingFiles",
        },
      };
      await page.route(/\/initiative\/phases\//, (route) =>
        route.fulfill({
          json: route.request().url().endsWith("/changes") ? changes : told,
        }),
      );
      /* The next asking of the timeline of an open sheet. */
      const askTimeline = async () => {
        const answered = page.waitForResponse(/\/timeline$/);
        await page.clock.runFor(10000);
        await (await answered).finished();
      };

      await test.step("opening a task's sheet and a diff in it", async () => {
        const work = await sessions.add({
          initiative: {
            name: "crate-shelving",
            phases: [
              {
                title: "Shelving",
                status: "in_progress",
                tasks: [{ id: 1, title: "Shelve", status: "in_progress" }],
              },
            ],
          },
        });
        await replies.read();
        await page.goto(`/#${work.sid}/initiative`);
        await page.locator('[data-step$="/phase/1/task/1"]').click();
        const sheet = openedSheet(page);
        await expect(sheet).toContainText("filed card 5");
        await sheet
          .getByRole("button", { name: "Changes", exact: true })
          .click();
        await sheet.getByRole("button", { name: /src\/cards\.txt/ }).click();
        await expect(sheet).toContainText("card 1999");
        const { lines: drawn, diffs } = await workRendersSince(page);
        expect(new Set(drawn).size).toBe(lines.length);
        expect(diffs).toEqual(["src/cards.txt"]);
      });

      await test.step("an answer that says the same", async () => {
        /* The second asking tells that the first answer is taken. */
        await askTimeline();
        await askTimeline();
        expect(await workRendersSince(page)).toEqual({ lines: [], diffs: [] });
      });

      await test.step("an answer with another last line", async () => {
        told = {
          ...told,
          stamp: "stamp-2",
          lines: [
            ...lines.slice(0, -1),
            { ...lines[4], text: "shelved card 5" },
          ],
        };
        await askTimeline();
        await expect(openedSheet(page)).toContainText("shelved card 5");
        expect(await workRendersSince(page)).toEqual({
          lines: ["shelved card 5"],
          diffs: [],
        });
      });
    } finally {
      /* The end of the test waits for every held request, also after a failure. */
      answerPick();
    }
  },
);

/* The sessions whose rows in the list were rendered since the last call, each named once. */
function sessionRowsRenderedSince(page: Page) {
  return page.evaluate(() => {
    const { renders } = window as unknown as {
      renders: { sessions: string[] };
    };
    const rendered = [...new Set(renders.sessions)].sort();
    renders.sessions = [];
    return rendered;
  });
}

test(
  "a press on a session's row renders only the rows it changes",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const added = await sessions.addAll([{}, {}, {}]);
    const [first, second] = added.map(({ sid }) => sid);
    const replies = await BoardReplies.of(page);

    /* Time stands still, so that no time label falls due between the steps. */
    const start = new Date("2026-03-04T10:00:00Z");
    await page.clock.install({ time: start });
    await page.clock.pauseAt(new Date(start.getTime() + 1000));
    await page.goto(`/#${first}`);
    const row = page.locator(`#tab-${second}`);

    await test.step("the counter counts", async () => {
      await expect(page.locator("#tabs .tab")).toHaveCount(3);
      expect(await sessionRowsRenderedSince(page)).toEqual(
        added.map(({ sid }) => sid).sort(),
      );
      await replies.read();
      await replies.read();
      await sessionRowsRenderedSince(page);
    });

    await test.step("a press", async () => {
      await row.click();
      await expect(row).toHaveAttribute("aria-current", "true");
      expect(await sessionRowsRenderedSince(page)).toEqual(
        [first, second].sort(),
      );
    });

    await test.step("a poll that finds nothing new", async () => {
      await replies.read();
      await replies.read();
      expect(await sessionRowsRenderedSince(page)).toEqual([]);
    });
  },
);

/* The parts of the usage strip and the sessions' figures that were rendered since the last call,
   with how often the page, the rows of items and of sessions were. */
function answerRendersSince(page: Page) {
  return page.evaluate(() => {
    const { renders } = window as unknown as {
      renders: {
        root: number;
        rows: unknown[];
        sessions: string[];
        strip: string[];
        figures: string[];
      };
    };
    const counted = {
      root: renders.root,
      rows: renders.rows.length,
      sessions: renders.sessions.length,
      strip: renders.strip.sort(),
      figures: renders.figures.sort(),
    };
    renders.root = 0;
    renders.rows = [];
    renders.sessions = [];
    renders.strip = [];
    renders.figures = [];
    return counted;
  });
}

test("an answer of the machine renders only the strip and the figures that it changes", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "a phone has no strip");
  const [first, second] = (await sessions.addAll([{}, {}])).map(
    ({ sid }) => sid,
  );
  const reading = (of: number, other: number) =>
    machineReply({
      sessions: [measured(first!, of), measured(second!, other)],
    });
  const resources = await Resources.answer(page, {
    usage: usageReply(accounts(2)),
    machine: reading(6, 3),
  });
  await page.clock.install({ time: NOW });
  await page.clock.pauseAt(new Date(NOW.getTime() + 1000));
  await page.addInitScript(() =>
    localStorage.setItem("agent-board.terminal", "closed"),
  );
  await page.goto(`/#${first}`);
  const figureOf = (sid: string) =>
    page.locator(`[id="tab-${sid}"] .session-figure`);
  /* The first request waits for a timer. */
  await expect(figureOf(second!)).toHaveText("");
  await expect(page.locator("#tabs .tab")).toHaveCount(2);
  await page.clock.runFor(100);
  await expect(figureOf(second!)).toContainText("3%");

  /* The next answer of the machine, and what it drew. */
  const drawn = async () => {
    const answered = page.waitForResponse("**/api/machine");
    await page.clock.runFor(6000);
    await (await answered).finished();
    await page.clock.runFor(100);
    return answerRendersSince(page);
  };
  await drawn();

  const nothing = { root: 0, rows: 0, sessions: 0, strip: [], figures: [] };
  expect(await drawn(), "the same answer").toEqual(nothing);

  resources.machine = reading(6, 80);
  const changed = await drawn();
  await expect(figureOf(second!)).toContainText("80%");
  expect(changed, "another figure of one session").toEqual({
    ...nothing,
    strip: ["machine", "machine"],
    figures: [`short ${second}`],
  });
});

test(
  "what an extra view draws with the tools is on the page",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add();
    const replies = await BoardReplies.of(page);
    replies.change((reply) =>
      changeSession(reply, sid, { views: ["reading-list"] }),
    );
    for (const [id, fields] of Object.entries({
      lent: {
        title: "The Lighthouse Keeper's Almanac",
        bookState: "overdue",
        url: "https://library.example/almanac",
        linkLabel: "Library entry",
        note: "Lent from shelf 7.",
      },
      plain: { title: "A Field Guide" },
      returned: { title: "Returned Already", status: "done" },
    })) {
      const reply = await page.request.patch(
        `/api/sessions/${sid}/items/${id}`,
        {
          data: { kind: "book", ...fields },
        },
      );
      expect(reply.ok(), `${id}: ${await reply.text()}`).toBe(true);
    }
    await page.goto(`/#${sid}`);

    const view = page.locator('[data-view="reading-list"]');
    await expect(view.locator(".grouped-head .grouped-label")).toContainText(
      "Reading list",
    );
    await expect(view.locator(".view-subject")).toHaveText("Summer reading");
    await expect(view.locator(".grouped-head .grouped-number")).toHaveText("2");

    const lent = page.locator("#it-lent .body");
    await expect(lent.locator(":scope > *")).toHaveCount(4);
    await expect(lent.locator(":scope > :nth-child(1)")).toHaveClass("row");
    await expect(lent.locator(".row > .title")).toHaveText(
      "The Lighthouse Keeper's Almanac",
    );
    await expect(lent.locator(".row > .chip")).toHaveText("Overdue");
    const link = lent.locator(":scope > a:nth-child(2)");
    await expect(link).toHaveText("Library entry");
    await expect(link).toHaveAttribute(
      "href",
      "https://library.example/almanac",
    );
    await expect(lent.locator(":scope > .why:nth-child(3)")).toHaveText(
      "Lent from shelf 7.",
    );
    await expect(lent.locator(":scope > button.idc:nth-child(4)")).toHaveCount(
      1,
    );

    await expect(
      page.locator("#it-plain .body > *"),
      "what the view leaves out as null is not there",
    ).toHaveCount(2);

    const group = page.getByRole("button", { name: "Returned 1" });
    await expect(group).toHaveAttribute("aria-expanded", "false");
    await expect(page.locator("#it-returned")).toHaveCount(0);
    await group.click();
    await expect(group).toHaveAttribute("aria-expanded", "true");
    await expect(page.locator("#it-returned")).toHaveClass("gone");
  },
);

test(
  "a view may draw any item of the session, and a field keeps what is typed",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add();
    const replies = await BoardReplies.of(page);
    replies.change((reply) => changeSession(reply, sid, { views: ["loans"] }));
    const write = async (id: string, title: string) => {
      const reply = await page.request.patch(
        `/api/sessions/${sid}/items/${id}`,
        {
          data: { kind: "loan", title },
        },
      );
      expect(reply.ok(), `${id}: ${await reply.text()}`).toBe(true);
    };
    for (const id of ["loan-card", "loan-first", "loan-second"])
      await write(id, id);
    await page.goto(`/#${sid}`);

    const rows = page.locator('[data-view="loans"] li');
    const first = page.locator("#it-loan-first");
    const second = page.locator("#it-loan-second");
    await expect(rows).toHaveCount(3);
    const loans = page.locator('[data-view="loans"]');
    await expect(
      loans.locator(".grouped-head .grouped-label"),
      "a view without a kind",
    ).toContainText("Loans");
    await expect(loans.locator(".view-summary")).toHaveCount(0);
    const count = loans.locator(".grouped-head .grouped-number");
    await expect(count).toHaveText("3");
    const plain = rows.filter({ hasText: "Due this week" });
    await expect(plain.locator(".title")).toHaveText("Due this week");
    await expect(plain.getByRole("button")).toHaveCount(0);
    await expect(loans.locator("li.group-row")).toHaveCount(0);
    await expect(
      first.locator(".ord"),
      "the number of the row's own item",
    ).toHaveText("7");
    await expect(
      second.locator(".ord"),
      "the number the module gives",
    ).toHaveText("L");
    await expect(first.locator("button.idc")).toContainText("loan-first");

    await expect(first.locator(".secret")).toBeHidden();
    await expect(first.locator(".secret")).toHaveAttribute("translate", "no");
    const days = first.getByLabel("Days");
    await expect(days).toHaveValue("14");
    await days.fill("21");
    await days.blur();
    await write("loan-fourth", "Another loan");
    await replies.read();
    await expect(count).toHaveText("4");
    await expect(days).toHaveValue("21");

    await page.route(`**/items/loan-second/user`, (route) =>
      route.fulfill({ status: 500 }),
    );
    await second.getByRole("button", { name: "Send again" }).click();
    await expect(second.locator(".unsaved")).toHaveText(
      "That change was not saved. Try again.",
    );
    await expect(first.locator(".unsaved")).toBeHidden();
  },
);

test(
  "a row that is no item keeps its button, and the focus on it, when its mark changes",
  { tag: "@any-size" },
  async ({ page, sessions }) => {
    const { sid } = await sessions.add();
    const replies = await BoardReplies.of(page);
    replies.change((reply) =>
      changeSession(reply, sid, { views: ["reading-list"] }),
    );
    const returnBook = async (id: string) => {
      const reply = await page.request.patch(
        `/api/sessions/${sid}/items/${id}`,
        {
          data: { kind: "book", title: id, status: "done" },
        },
      );
      expect(reply.ok(), `${id}: ${await reply.text()}`).toBe(true);
    };
    await returnBook("first");
    await page.goto(`/#${sid}`);

    const group = page.locator(
      '[data-view="reading-list"] li.group-row button.grouped-label',
    );
    await expect(group).toHaveAccessibleName("Returned 1");
    await group.focus();
    const button = await group.elementHandle();
    const isStillFocused = () =>
      button!.evaluate(
        (element) => element.isConnected && element === document.activeElement,
      );

    await returnBook("second");
    await replies.read();
    await expect(group).toHaveAccessibleName("Returned 2");
    expect(await isStillFocused(), "after the label has changed").toBe(true);

    await page.keyboard.press("Enter");
    await expect(group).toHaveAttribute("aria-expanded", "true");
    expect(await isStillFocused(), "after unfolding").toBe(true);

    await page.keyboard.press("Enter");
    await expect(group).toHaveAttribute("aria-expanded", "false");
    expect(await isStillFocused(), "after folding").toBe(true);
  },
);
