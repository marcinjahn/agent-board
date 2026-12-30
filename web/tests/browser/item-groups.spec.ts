import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import {
  closeSessionMenu,
  openPlace,
  openSessionMenu,
  sessionMenu,
} from "./navigation";
import { openedSheet, openItem, rowOf } from "./overview";
import { isAmber } from "./support/amber";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

/* The sizes of the phone project besides its own: a small phone, and a low window. */
const SMALL_SIZES = [
  { width: 375, height: 667 },
  { width: 412, height: 340 },
];

const minutesAgo = (minutes: number) =>
  new Date(Date.now() - minutes * 60000).toISOString();

const REPOSITORY = "https://github.com/example-library/lending-library";

const LONG_TITLE =
  "Apply the new shelf codes to every book of the local history room, the reading room, the children's corner and the two cabinets beside the returns desk, before the members' evening";

/** The items whose rows have something amber. */
async function amberRows(page: Page): Promise<string[]> {
  const amber = [];
  for (const row of await page.locator("#main-items [data-item]").all())
    if (await isAmber(row)) amber.push((await row.getAttribute("data-item"))!);
  return amber;
}

/** The contrast of the element's text with what is behind it, after WCAG. */
function contrastOf(locator: Locator): Promise<number> {
  return locator.evaluate((element) => {
    const channels = (color: string) => color.match(/[\d.]+/g)!.map(Number);
    const luminance = (color: string) => {
      const [red, green, blue] = channels(color).map((value) => {
        const part = value / 255;
        return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    };
    let behind: Element = element;
    while (channels(getComputedStyle(behind).backgroundColor)[3] === 0)
      behind = behind.parentElement!;
    const [light, dark] = [
      luminance(getComputedStyle(element).color),
      luminance(getComputedStyle(behind).backgroundColor),
    ].sort((one, other) => other - one);
    return (light + 0.05) / (dark + 0.05);
  });
}

async function expectTopToBottom(parts: Locator[]): Promise<void> {
  const tops = [];
  for (const part of parts) tops.push((await rectangleOf(part)).top);
  expect(tops).toEqual([...tops].sort((one, other) => one - other));
}

/** Expects the title and the line of an item's row whole: all of it drawn, and none of it cut. */
async function expectWholeRow(row: Locator, size: string): Promise<void> {
  const line = row.locator(".grouped-line");
  const outer = await rectangleOf(row);
  for (const part of [
    row.locator(".grouped-title"),
    line,
    line.locator(".grouped-line-words"),
    line.locator(".line-parts"),
    ...(await line.locator(".line-part").all()),
  ]) {
    const { width, height, visibleWidth, visibleHeight } = await scrollOf(part);
    expect(width, `${part} ${size}`).toBeLessThanOrEqual(visibleWidth);
    expect(height, `${part} ${size}`).toBeLessThanOrEqual(visibleHeight);
    const { left, right, top, bottom } = await rectangleOf(part);
    expect(left, `${part} ${size}`).toBeGreaterThanOrEqual(outer.left);
    expect(right, `${part} ${size}`).toBeLessThanOrEqual(outer.right);
    expect(top, `${part} ${size}`).toBeGreaterThanOrEqual(outer.top);
    expect(bottom, `${part} ${size}`).toBeLessThanOrEqual(outer.bottom);
  }
}

test("on a small phone the rows of items are read whole, however long their titles", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "a wide list has room for the titles");
  const { sid } = await sessions.add();
  const replies = await BoardReplies.of(page);
  const ended = { status: "done", resolvedAt: minutesAgo(180) };
  replies.change((reply) =>
    changeSession(reply, sid, {
      items: [
        {
          id: "loan-period",
          kind: "decision",
          status: "open",
          title: LONG_TITLE,
          options: [{ label: "Three weeks" }, { label: "Four weeks" }],
          recommended: "Four weeks",
        },
        {
          id: "night-run",
          kind: "report",
          status: "open",
          title: LONG_TITLE,
          body: "All letters went out.",
          createdAt: minutesAgo(3),
        },
        {
          id: "opening-hours",
          kind: "decision",
          title: LONG_TITLE,
          user: { answer: "Open until seven" },
          typed: "delivered",
          ...ended,
        },
        {
          id: "late-fines",
          kind: "decision",
          title: LONG_TITLE,
          user: { answer: "Ask for no fines in the first week of a delay" },
          ...ended,
        },
      ],
    }),
  );
  await page.goto(`/#${sid}`);
  await page.locator("#finished-toggle").click();

  const lines = {
    "loan-period": ["Decision", "2 answers, one recommended"],
    "night-run": ["Report", /^came\s\d+\smin\sago$/],
    "opening-hours": [
      "Decision",
      /^answered\s3\sh\sago$/,
      "“Open until seven”",
      "Delivered.",
    ],
    "late-fines": ["Decision", /^answered\s3\sh\sago$/],
  };
  for (const size of [
    { width: 320, height: 568 },
    { width: 375, height: 667 },
  ]) {
    await page.setViewportSize(size);
    for (const [item, parts] of Object.entries(lines)) {
      const row = rowOf(page, item);
      await expect(row.locator(".grouped-title")).toHaveText(LONG_TITLE);
      await expect(row.locator(".line-part")).toHaveText(parts);
      await expectWholeRow(row, `at ${size.width}x${size.height}`);
    }
    expect((await scrollOf(page.locator("html"))).width).toBeLessThanOrEqual(
      size.width,
    );
  }
});

test("on a small phone the Finished end's label and a replied report's row are read whole", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "a wide list has room for both");
  const { sid } = await sessions.add();
  const replies = await BoardReplies.of(page);
  const ended = { status: "done", resolvedAt: minutesAgo(180) };
  replies.change((reply) =>
    changeSession(reply, sid, {
      items: [
        ...Array.from({ length: 6 }, (_, index) => ({
          id: `note-${index + 1}`,
          kind: "report",
          title: "A shelf note",
          status: "done",
          resolvedAt: minutesAgo(300 + index),
        })),
        {
          id: "night-run",
          kind: "report",
          title: LONG_TITLE,
          user: { answer: "Send the apology" },
          typed: "delivered",
          ...ended,
        },
        ...Array.from({ length: 5 }, (_, index) => ({
          id: `fine-table-${index + 1}`,
          kind: "action",
          title: "Confirm the fines",
          ...ended,
        })),
      ],
    }),
  );
  await page.goto(`/#${sid}`);
  const toggle = page.locator("#finished-toggle");
  const row = rowOf(page, "night-run");

  for (const size of [
    { width: 320, height: 568 },
    { width: 375, height: 667 },
  ]) {
    await page.setViewportSize(size);
    const at = `at ${size.width}x${size.height}`;
    await expect(toggle).toHaveText("Finished 12 · 7 read reports");
    const outer = await rectangleOf(toggle);
    for (const part of [
      toggle.locator(".grouped-counted"),
      toggle.locator(".grouped-aside"),
    ]) {
      const { left, right, top, bottom } = await rectangleOf(part);
      expect(left, at).toBeGreaterThanOrEqual(outer.left);
      expect(right, at).toBeLessThanOrEqual(outer.right);
      expect(top, at).toBeGreaterThanOrEqual(outer.top);
      expect(bottom, at).toBeLessThanOrEqual(outer.bottom);
    }
    if ((await toggle.getAttribute("aria-expanded")) === "false")
      await toggle.click();
    await expect(row.locator(".line-part")).toHaveText([
      /^replied\s(\d\d:\d\d|\d{1,2}\s\w{3,4})$/,
      "“Send the apology”",
      "Delivered.",
    ]);
    await expectWholeRow(row, at);
    expect(
      (await scrollOf(page.locator("html"))).width,
      at,
    ).toBeLessThanOrEqual(size.width);
  }
});

test("the read reports that appear after Got it move nothing above them", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": {
        kind: "decision",
        title: "How long is a loan?",
        options: [{ label: "Three weeks" }, { label: "Four weeks" }],
      },
      "night-run": {
        kind: "report",
        title: "The night run",
        body: "All letters went out.",
      },
      "fine-table": { kind: "action", title: "Fines", status: "done" },
    },
  });
  await page.goto(`/#${sid}`);
  await page.locator("#finished-toggle").click();
  const above = rowOf(page, "loan-period");
  const sheet = await openItem(page, "night-run");
  const before = await rectangleOf(above);

  await sheet.getByRole("button", { name: "Got it" }).click();
  await expect(page.locator("#items-read-reports")).toBeVisible();
  await expect(sheet).toBeHidden();
  expect(await rectangleOf(above)).toEqual(before);
});

test("items stand in groups in their order, only what waits for the user is amber, and a row's title is whole", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": {
        kind: "decision",
        title: "How long is a loan?",
        options: [{ label: "Three weeks" }, { label: "Four weeks" }],
        order: 1,
      },
      "shelf-codes": { kind: "action", title: LONG_TITLE, order: 2 },
      "renewal-pr": {
        kind: "pr",
        title: "Renew online",
        url: `${REPOSITORY}/pull/41`,
      },
      "barcode-supplier": { kind: "waiting", title: "The barcode labels" },
      "fines-pr": {
        kind: "pr",
        title: "Count the fines",
        url: `${REPOSITORY}/pull/38`,
        status: "done",
      },
      "fine-table": { kind: "action", title: "Fines", status: "done" },
      "night-run": {
        kind: "report",
        title: "The night run",
        body: "All letters went out.",
      },
    },
    deployments: [
      { number: 12, title: "Print shelf labels", state: "queued" },
      { number: 11, title: "Send reminders", state: "succeeded" },
    ],
    initiative: {
      name: "catalogue-migration",
      phases: [
        {
          title: "Member records",
          status: "completed",
          startedAt: minutesAgo(2300),
          completedAt: minutesAgo(2000),
        },
        {
          title: "Card index",
          status: "in_progress",
          startedAt: minutesAgo(302),
        },
      ],
    },
  });
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  replies.change((reply) =>
    changeSession(reply, sid, { windowNotice: "Started without monitors." }),
  );
  /* Without motion no colour is read on its way to another one. */
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto(`/#${sid}`);
  await expect(page.locator(".window-notice")).toBeVisible();
  const items = page.locator("#main-items");
  const deployments = items.locator('[data-view="deployments"]');
  const finished = items.locator("#items-finished");

  await expect(finished.locator("li")).toHaveCount(0);
  await page.locator("#finished-toggle").click();
  await expectTopToBottom([
    items.locator("#items-needs"),
    items.locator("#items-reports"),
    items.locator(".window-notice"),
    items.locator("#items-prs"),
    deployments,
    items.locator("#items-waiting"),
    finished.locator("#items-finished-items"),
    finished.locator("#items-finished-prs"),
    finished.locator("#items-finished-prs [data-item]").last(),
  ]);
  await expect(items.locator("#archive")).toHaveCount(0);
  await expect(deployments).toContainText("Print shelf labels");
  await deployments.getByText("Print shelf labels").click();
  await expect(openedSheet(page)).toBeHidden();
  /* A header or a row under the pointer has a ground of its own. */
  await page.mouse.move(0, 0);

  const touch = await page.evaluate(
    () => matchMedia("(pointer: coarse)").matches,
  );
  const expectRows = async (size: string) => {
    const rows = await items.locator("button[data-item]").all();
    expect(rows.length).toBeGreaterThan(5);
    for (const row of rows)
      expect(
        (await rectangleOf(row)).height,
        `the height of a row ${size}`,
      ).toBeGreaterThanOrEqual(touch ? 60 : 50);

    await expectWholeRow(rowOf(page, "shelf-codes"), size);
    expect((await scrollOf(page.locator("html"))).width).toBeLessThanOrEqual(
      page.viewportSize()!.width,
    );
  };
  await expectRows("at the project's size");

  await openSessionMenu(page);
  expect(
    (await rectangleOf(sessionMenu(page).locator("#archive"))).height,
    "the height of the menu's Archive session",
  ).toBeGreaterThanOrEqual(touch ? 44 : 34);
  await closeSessionMenu(page);

  const quiet = [
    items.locator(".grouped-label"),
    items.locator(".grouped-line-words"),
    finished.locator(".grouped-title"),
    finished.locator(".line-part", { hasText: /^done\s/ }),
  ];
  const completed = page.locator("#initiative-completed");
  const quietOfInitiative = [
    completed.locator(".grouped-title"),
    completed.locator(".grouped-line-words"),
    completed.locator(".line-part", { hasText: /\sago$/ }),
    completed.locator(".grouped-box"),
  ];
  const expectReadable = async (texts: Locator[], scheme: string) => {
    for (const locator of texts) {
      const found = await locator.all();
      expect(found.length, `${locator}`).toBeGreaterThan(0);
      for (const text of found)
        expect(
          await contrastOf(text),
          `${locator} in ${scheme}`,
        ).toBeGreaterThanOrEqual(4.5);
    }
  };
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme });
    expect(await amberRows(page), `amber in ${colorScheme}`).toEqual([
      "loan-period",
      "shelf-codes",
    ]);
    await expectReadable(quiet, colorScheme);
  }
  await openPlace(page, "initiative");
  await page.locator("#initiative-completed-toggle").click();
  await page.mouse.move(0, 0);
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme });
    await expectReadable(quietOfInitiative, colorScheme);
  }

  if (project.name === "phone") {
    await openPlace(page, "items");
    for (const size of SMALL_SIZES) {
      await page.setViewportSize(size);
      await expectRows(`at ${size.width}x${size.height}`);
    }
  }
});
