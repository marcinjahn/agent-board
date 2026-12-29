import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import {
  closeSessionMenu,
  openPlace,
  openSessionMenu,
  sessionMenu,
} from "./navigation";
import { openedSheet, rowOf } from "./overview";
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

test("items stand in groups in their order, only what waits for the user is amber, and a row's title ends after two lines", async ({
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

    const title = rowOf(page, "shelf-codes").getByText(LONG_TITLE);
    const lineHeight = await title.evaluate((element) =>
      parseFloat(getComputedStyle(element).lineHeight),
    );
    expect((await rectangleOf(title)).height, `the title ${size}`).toBeCloseTo(
      2 * lineHeight,
      0,
    );
    const { height, visibleHeight } = await scrollOf(title);
    expect(height, `the title is cut ${size}`).toBeGreaterThan(visibleHeight);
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
    finished.locator(".grouped-age"),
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
