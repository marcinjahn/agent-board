import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { openPlace } from "./navigation";
import { rowOf } from "./overview";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

/* The sizes of the phone project besides its own: a small phone, and a low window. */
const SMALL_SIZES = [
  { width: 375, height: 667 },
  { width: 412, height: 340 },
];

const minutesAgo = (minutes: number) =>
  new Date(Date.now() - minutes * 60000).toISOString();

const REPOSITORY = "https://github.com/example-library/lending-library";

/* The two places of the Overview, each drawn only while it is the one in sight. */
const ITEMS = "#main-items";
const INITIATIVE = "#main-initiative";

/** What every section header of a place shows and how it is drawn. */
function sectionHeaders(page: Page, place = ITEMS) {
  return page.locator(`${place} .view-head`).evaluateAll((heads) =>
    heads.map((head) => {
      const title = getComputedStyle(head.querySelector("h2")!);
      const textOf = (selector: string) =>
        head.querySelector(selector)?.textContent ?? null;
      return {
        name: textOf(".view-name")!,
        amber: textOf(".view-title > .count"),
        neutral: textOf(".view-title > .number"),
        withSummary: !!head.querySelector(".view-summary"),
        height: head.getBoundingClientRect().height,
        titleSize: title.fontSize,
        titleWeight: title.fontWeight,
        padding: getComputedStyle(head).padding,
      };
    }),
  );
}

/** The group headers that are seen: the phone keeps that of "Needs you" for a screen reader. */
function groupHeaders(page: Page, place: string) {
  return page.locator(`${place} .group-head`).evaluateAll((heads) =>
    heads
      .filter((head) => head.getBoundingClientRect().height > 1)
      .map((head) => {
        const style = getComputedStyle(head);
        return {
          label: head.querySelector(".group-label")!.textContent,
          height: head.getBoundingClientRect().height,
          titleSize: style.fontSize,
          background: style.backgroundColor,
          shadow: style.boxShadow,
          border: style.borderWidth,
        };
      }),
  );
}

/** The room above each section, from the end of what is written before it. The line of the notice
    of the start is no room. */
function roomsAboveSections(page: Page): Promise<number[]> {
  return page.locator("#main-items").evaluate((main) => {
    const parts = [
      ...main.querySelectorAll(":scope > :is(.view, .window-notice)"),
    ];
    return parts.slice(1).flatMap((part, index) => {
      if (part.matches(".window-notice")) return [];
      const before = parts[index];
      const content = before.matches("details:not([open])")
        ? null
        : before.querySelector(
            ":scope > .view-body:not([hidden]) > :last-child",
          );
      const { bottom } = (content ?? before).getBoundingClientRect();
      return [part.getBoundingClientRect().top - bottom];
    });
  });
}

/** The room above each group that something stands before in its section. */
function roomsAboveGroups(page: Page, place: string): Promise<number[]> {
  return page.locator(`${place} .group-head`).evaluateAll((heads) =>
    heads.flatMap((head) => {
      const before = head.closest(".group, .group-row")!.previousElementSibling;
      const { top, height } = head.getBoundingClientRect();
      return before && height > 1
        ? [top - before.getBoundingClientRect().bottom]
        : [];
    }),
  );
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

test("sections, groups and rows each have a look of their own", async ({
  page,
  board,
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
      "shelf-codes": {
        kind: "action",
        title: "Apply the shelf codes",
        order: 2,
      },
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
          commitUrl: `${REPOSITORY}/commit/${"a1".repeat(20)}`,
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
  const initiative = page.locator('[data-view="initiative"]');

  const history = page.locator("#main-items details.view");
  await expect(history).toHaveCount(2);
  const [closedPulls, finishedItems] = [
    await rectangleOf(history.first()),
    await rectangleOf(history.last()),
  ];
  const betweenFolded = finishedItems.top - closedPulls.bottom;

  await page.locator("#finished-prs-toggle").click();
  await page.locator("#done-toggle").click();
  /* A row of one line: its details are folded away. */
  const oneLine = rowOf(page, "fine-table");
  await oneLine.getByRole("button", { name: "Details of Fines" }).click();
  await expect(oneLine.locator(".row-detail")).toBeHidden();
  await openPlace(page, "initiative");
  /* A phone shows the plan unfolded. */
  if (project.name === "desk") await initiative.locator(".view-fold").click();
  await initiative.getByRole("button", { name: /^Completed phases/ }).click();
  const completed = initiative.locator("li.past ~ li");
  await expect(completed).toHaveCount(1);

  /* A header under the pointer has a ground of its own, so the pointer leaves the page. */
  const expectThreeLevels = async (size: string) => {
    await openPlace(page, "initiative");
    await page.mouse.move(0, 0);
    const ofInitiative = {
      headers: await sectionHeaders(page, INITIATIVE),
      groups: await groupHeaders(page, INITIATIVE),
      aboveGroups: await roomsAboveGroups(page, INITIATIVE),
    };
    await openPlace(page, "items");
    await page.mouse.move(0, 0);
    const ofItems = await sectionHeaders(page);
    const headers = [...ofItems, ...ofInitiative.headers];
    expect(
      Object.fromEntries(
        headers.map(({ name, amber, neutral }) => [name, { amber, neutral }]),
      ),
      `the numbers ${size}`,
    ).toEqual({
      Items: { amber: "2", neutral: null },
      "For you": { amber: null, neutral: "1" },
      Initiative: { amber: null, neutral: null },
      Deployments: { amber: null, neutral: "1" },
      "Closed pull requests": { amber: null, neutral: "1" },
      "Finished items": { amber: null, neutral: "1" },
    });
    for (const style of ["titleSize", "titleWeight", "padding"] as const)
      expect(
        new Set(headers.map((header) => header[style])).size,
        `${style} ${size}`,
      ).toBe(1);
    const heightsOf = (withSummary: boolean) => [
      ...new Set(
        headers
          .filter((header) => header.withSummary === withSummary)
          .map(({ height }) => height),
      ),
    ];
    const [plain, summarised] = [heightsOf(false), heightsOf(true)];
    expect(
      [plain.length, summarised.length],
      `heights of each kind ${size}`,
    ).toEqual([1, 1]);
    expect(summarised[0]).toBeGreaterThan(plain[0]);
    if (await page.evaluate(() => matchMedia("(pointer: coarse)").matches))
      expect(plain[0]).toBeGreaterThanOrEqual(44);

    const row = await rectangleOf(oneLine);
    const rowTitle = await oneLine
      .locator(".title")
      .evaluate((title) => getComputedStyle(title).fontSize);
    expect(plain[0]).toBeGreaterThan(row.height);

    const groups = [
      ...(await groupHeaders(page, ITEMS)),
      ...ofInitiative.groups,
    ];
    expect(groups.map(({ label }) => label)).toEqual(
      expect.arrayContaining([
        "Pull requests, in merge order",
        "Waiting on others",
        "Completed phases",
        "Deployed",
      ]),
    );
    for (const group of groups) {
      const of = `of "${group.label}" ${size}`;
      expect(
        [group.background, group.shadow, group.border],
        `background, shadow and border ${of}`,
      ).toEqual(["rgba(0, 0, 0, 0)", "none", "0px"]);
      expect(group.height, `the height ${of}`).toBeLessThan(
        Math.min(plain[0], row.height),
      );
      expect(
        [headers[0].titleSize, rowTitle],
        `the title size ${of}`,
      ).not.toContain(group.titleSize);
    }

    const queue = page.locator("#main-items .list.queue > li");
    const betweenRows =
      (await rectangleOf(queue.nth(1))).top -
      (await rectangleOf(queue.nth(0))).bottom;
    const aboveGroups = [
      ...(await roomsAboveGroups(page, ITEMS)),
      ...ofInitiative.aboveGroups,
    ];
    const aboveSections = await roomsAboveSections(page);
    expect(aboveGroups.length).toBeGreaterThan(1);
    expect(aboveSections).toHaveLength(ofItems.length - 1);
    expect(Math.min(...aboveGroups), `above a group ${size}`).toBeGreaterThan(
      betweenRows,
    );
    expect(
      Math.min(...aboveSections),
      `between sections ${size}`,
    ).toBeGreaterThan(Math.max(...aboveGroups));
    expect(betweenFolded, `between folded sections ${size}`).toBeGreaterThan(
      betweenRows,
    );
  };

  await expectThreeLevels("at the project's size");
  if (project.name === "phone")
    for (const size of SMALL_SIZES) {
      await page.setViewportSize(size);
      await expectThreeLevels(`at ${size.width}x${size.height}`);
    }

  const quiet = [
    history.locator(".view-name"),
    history.locator(".view-title > .number"),
    completed.locator(".title"),
    completed.locator(".step-number"),
    completed.locator(".hint"),
    completed.locator(".chip.ok"),
    completed.locator(".ref a"),
  ];
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme });
    for (const locator of quiet) {
      const texts = await locator.all();
      expect(texts.length, `${locator}`).toBeGreaterThan(0);
      for (const text of texts)
        expect(
          await contrastOf(text),
          `${locator} in ${colorScheme}`,
        ).toBeGreaterThanOrEqual(4.5);
    }
  }

  for (const id of ["loan-period", "shelf-codes"])
    await board.cli(
      "item",
      "--session",
      sid,
      id,
      JSON.stringify({ status: "done" }),
    );
  await replies.read();
  await expect(page.locator("#main-items .list.queue")).toHaveCount(0);
  const items = (await sectionHeaders(page)).find(
    ({ name }) => name === "Items",
  );
  expect(items).toMatchObject({ amber: null, neutral: "0" });
});
