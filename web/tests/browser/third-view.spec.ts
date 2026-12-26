import fs from "node:fs";
import path from "node:path";

import type { Page } from "@playwright/test";

import {
  runProgram,
  ThrowawayRun,
} from "../../../scripts/lib/throwaway-board.mjs";
import { BoardReplies, changeSession } from "./board-replies";
import { scrollRowTo } from "./decisions-view";
import { rectangleOf, scrollOf } from "./support/geometry";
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
    name: "in a narrow window",
    viewport: { width: 1024, height: 768 },
    arrangement: "narrow",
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
    .locator('html, #main-scroll, [data-view="reading-list"]')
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
      const head = view.locator(".view-fold");
      const count = view.locator(".view-count");
      const rows = view.locator("li[data-item]");
      const group = view.locator("li:not([data-item]) button.fold");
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
          await expect(page.locator(".wrap[data-rail]")).toBeVisible();
        } else if (arrangement === "desk")
          await expect(page.locator("#control")).toBeVisible();
      });

      await test.step("the frame, the label and the empty sentence", async () => {
        await expect(view.locator(".view-title > :first-child")).toHaveText(
          "Reading list",
        );
        await expect(count).toHaveText("0");
        await expect(head).toHaveAttribute("aria-expanded", "true");
        await expect(view.locator(".view-empty")).toHaveText(
          "No books on the list",
        );
        await expect(rows).toHaveCount(0);
        const label = page.locator("#session h1 .chip");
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
            note:
              number === 3 ? "y".repeat(160) : `Lent from shelf ${number}.`,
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
        await expect(group).toHaveText("3 returned");
        await expect(group).toHaveAttribute("aria-expanded", "false");
        await showsBooks(current, "the books that are not returned");
        await expect(view.locator(".view-empty")).toHaveCount(0);
        await expect(rowOf(7).locator(".ord")).toHaveText("7");
        await expect(rowOf(5).locator(".chip")).toHaveText("Overdue");
        await expect(rowOf(7).locator(".why")).toHaveText(
          "Lent from shelf 7.",
        );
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
        for (const row of [...current.map(rowOf), card]) {
          await page.keyboard.press("j");
          await expect(row).toBeFocused();
        }
        await page.keyboard.press("k");
        await expect(rowOf(20)).toBeFocused();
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

      await test.step("the view's fold, also after a reload", async () => {
        await head.click();
        await expect(rows).toHaveCount(0);
        await write(book(23), { kind: "book", title: "A late arrival" });
        await replies.read();
        await expect(count).toHaveText("21");
        await expect(head).toHaveAttribute("aria-expanded", "false");
        await expect(rows).toHaveCount(0);

        await page.reload();
        await expect(count).toHaveText("21");
        await expect(head).toHaveAttribute("aria-expanded", "false");
        await head.click();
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
          arrangement === "desk" ? "#main-scroll" : "html",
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
