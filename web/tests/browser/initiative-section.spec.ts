import type { Locator, Page } from "@playwright/test";

import { listsScroller, poll, scrollRowTo } from "./overview";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";
import type { Session } from "../../../scripts/lib/throwaway-board.mjs";

type Plan = NonNullable<Session["initiative"]>;

const NAME = "catalogue-migration";
/** Longer than a section header has room for, at any size. */
const LONG_NAME = `${"card-catalogue-".repeat(16)}migration`;
const COMMIT = `https://github.com/example-library/lending-library/commit/${"3f9a0c2d".repeat(5)}`;

const minutesAgo = (minutes: number) =>
  new Date(Date.now() - minutes * 60000).toISOString();

const section = (page: Page) => page.locator('[data-view="initiative"]');

/** The row of the phase or task `name`, such as "Phase 3". */
const rowOf = (page: Page, name: string) =>
  section(page)
    .getByRole("listitem")
    .filter({
      has: page.locator(".step-number", { hasText: new RegExp(`^${name}$`) }),
    });

/** The row of the group of completed phases. */
const completedRow = (page: Page) =>
  section(page)
    .getByRole("listitem")
    .filter({
      has: page.locator(".group-label", { hasText: /^Completed phases$/ }),
    });

const completedGroup = (page: Page) =>
  completedRow(page).locator("button.group-head");

const foldOf = (row: Locator) => row.locator("button.fold");

/** Goes to the plan, which a phone shows unfolded and a desk as its header alone. */
async function openSection(
  page: Page,
  sid: string,
  isMobile: boolean,
): Promise<void> {
  await page.goto(`/#${sid}/initiative`);
  if (!isMobile) await section(page).locator(".view-fold").click();
  await expect(rowOf(page, "Phase \\d+").first()).toBeVisible();
}

async function expectNoSidewaysScrolling(page: Page): Promise<void> {
  for (const scroller of ["html", "#page-pane", "#main-scroll"]) {
    const { width, visibleWidth } = await scrollOf(page.locator(scroller));
    expect(width, `the width of ${scroller}`).toBeLessThanOrEqual(visibleWidth);
  }
}

/** The titles of phases with numbers of one and of three figures begin at one x. */
async function expectTitlesInOneColumn(page: Page): Promise<void> {
  const titleStart = async (name: string) =>
    (await rectangleOf(rowOf(page, name).locator(".title"))).left;
  expect(await titleStart("Phase 128")).toBeCloseTo(
    await titleStart("Phase 1"),
    0,
  );
}

/** The long name is cut, and the rest of the header stands whole, the chevron beside the title. */
async function expectHeaderAroundLongName(page: Page): Promise<void> {
  const header = section(page).locator(".view-fold");
  const subject = header.locator(".view-subject");
  await expect(header).toHaveAccessibleName(new RegExp(LONG_NAME));
  await expect(subject).toHaveAttribute("title", LONG_NAME);
  expect(
    await subject.evaluate((name) => name.scrollWidth - name.clientWidth),
    "how much of the name is cut",
  ).toBeGreaterThan(0);

  const { right } = await rectangleOf(header);
  const progress = header.locator(".view-progress");
  expect(
    await progress.evaluate((words) => words.scrollWidth - words.clientWidth),
    "how much of the progress words is cut",
  ).toBeLessThanOrEqual(0);
  expect((await rectangleOf(progress)).right).toBeLessThanOrEqual(right);
  const meter = await rectangleOf(header.locator(".meter"));
  expect(meter.width).toBeCloseTo(40, 0);
  expect(meter.right).toBeLessThanOrEqual(right);

  const title = await rectangleOf(header.locator(".view-name"));
  const chevron = await rectangleOf(section(page).locator(".view-head .icon"));
  expect(chevron.left).toBeGreaterThanOrEqual(title.right);
  expect(chevron.top).toBeLessThan(title.bottom);
}

/** Under everything that is written in the row, as wide as the row is. */
async function expectFullWidth(row: Locator, text: string): Promise<void> {
  const paragraph = row.getByRole("paragraph");
  await expect(paragraph).toHaveText(text);
  const facts = row.locator(".row");
  const [described, room, number] = [
    await rectangleOf(paragraph),
    await rectangleOf(facts),
    await rectangleOf(row.locator(".step-number")),
  ];
  expect(described.left).toBeCloseTo(number.left, 0);
  expect(described.width).toBeCloseTo(room.width, 0);
  for (const fact of await facts.locator(":scope > :not(p)").all())
    expect(described.top).toBeGreaterThanOrEqual(
      (await rectangleOf(fact)).bottom - 1,
    );
}

test("rows say when a step started, or when it finished and how long it ran", async ({
  page,
  sessions,
  board,
  isMobile,
}) => {
  const split = {
    title: "Loan history",
    status: "pending",
    splitStartedAt: minutesAgo(33.2),
  };
  const plan: Plan = {
    name: LONG_NAME,
    phases: [
      {
        title: "Card index",
        status: "in_progress",
        startedAt: minutesAgo(302),
        tasks: [
          {
            id: 1,
            title: "Scan",
            status: "completed",
            startedAt: minutesAgo(300.4),
            completedAt: minutesAgo(220.2),
          },
          {
            id: 2,
            title: "Import",
            status: "in_progress",
            startedAt: minutesAgo(12.2),
          },
          { id: 3, title: "Review", status: "pending" },
        ],
      },
      {
        id: 128,
        title: "Member records",
        status: "completed",
        startedAt: minutesAgo(3 * 1440 + 200.4),
        completedAt: minutesAgo(3 * 1440 + 10.2),
        commitUrl: COMMIT,
      },
      split,
    ],
  };
  const { sid } = await sessions.add({ initiative: plan });
  await page.clock.install();
  await openSection(page, sid, isMobile);
  await expect(completedRow(page).locator(".number")).toHaveText("1");
  await completedGroup(page).click();

  const running = rowOf(page, "Task 2");
  await expect(rowOf(page, "Phase 1")).toContainText("started 5 h ago");
  await expect(rowOf(page, "Task 1")).toContainText(
    "finished 4 h ago, ran 1 h 20 min",
  );
  await expect(running).toContainText("started 12 min ago");
  await expect(rowOf(page, "Task 3")).not.toContainText(/started \d|finished/);
  await expect(rowOf(page, "Phase 128")).toContainText(
    "finished 3 d ago, ran 3 h 10 min",
  );
  const splitting = rowOf(page, "Phase 3");
  await expect(splitting).toContainText("not started, being split into tasks");
  await expect(splitting).toContainText("split started 33 min ago");
  await expectTitlesInOneColumn(page);
  await expectHeaderAroundLongName(page);
  const completed = rowOf(page, "Phase 128");
  await expect(completed.locator(".chip.ok")).toBeVisible();
  await expect(completed.getByRole("link")).toHaveAttribute("href", COMMIT);
  const seen = await section(page)
    .getByRole("listitem")
    .evaluateAll((items) =>
      items.map((item) => {
        const shown = item.cloneNode(true) as Element;
        for (const hidden of shown.querySelectorAll(".visually-hidden"))
          hidden.remove();
        return shown.textContent!.trim();
      }),
    );
  expect(seen.filter((text) => /^(Phase|Task) /.test(text))).toEqual([]);
  await expectNoSidewaysScrolling(page);

  const element = await running.elementHandle();
  await page.clock.fastForward("10:00");
  await poll(page);
  await expect(running).toContainText("started 22 min ago");
  await expect(splitting).toContainText("split started 43 min ago");
  expect(await running.evaluate((now, before) => now === before, element)).toBe(
    true,
  );

  const splitElement = await splitting.elementHandle();
  const placeOf = () =>
    splitting.evaluate((item) =>
      [...item.parentElement!.children].indexOf(item),
    );
  const place = await placeOf();
  const planChanges = async (phase: object, words: string) => {
    board.changeInitiative(sid, {
      ...plan,
      phases: [...plan.phases.slice(0, -1), phase],
    });
    await expect(async () => {
      await poll(page);
      await expect(splitting).toContainText(words, { timeout: 1000 });
    }).toPass({ timeout: 15000 });
    expect(
      await splitting.evaluate((now, before) => now === before, splitElement),
    ).toBe(true);
    expect(await placeOf()).toBe(place);
  };
  await planChanges(
    { title: split.title, status: split.status, tasks: [] },
    "not started, not split into tasks yet",
  );
  await expect(splitting).not.toContainText("split started");
  await planChanges(split, "not started, being split into tasks");
  await expect(splitting).toContainText(/split started \d+ min ago/);

  await useWideFont(page);
  await expectTitlesInOneColumn(page);
  await expectHeaderAroundLongName(page);

  await completedGroup(page).click();
  await expect(completedGroup(page)).toHaveAttribute("aria-expanded", "false");
  await expect(completed).toHaveCount(0);
});

test("a description is in the page only while its row is open, and stays open over a reload", async ({
  page,
  sessions,
  isMobile,
}) => {
  const ofPhase =
    "Members see <b>every</b> loan & its due date. " +
    "The old cards are kept until each of them has been compared with the catalogue. ".repeat(
      3,
    );
  const ofTask = `The scans are named ${"card-index-".repeat(12)} by drawer.`;
  const { sid } = await sessions.add({
    initiative: {
      name: NAME,
      phases: [
        {
          title: "Card index",
          status: "pending",
          description: ofPhase.trim(),
          tasks: [
            { id: 1, title: "Scan", status: "pending", description: ofTask },
            { id: 2, title: "Import", status: "pending" },
          ],
        },
        { title: "Old ledger", status: "completed" },
      ],
    },
  });
  await openSection(page, sid, isMobile);
  const phase = rowOf(page, "Phase 1");
  const task = rowOf(page, "Task 1");
  const described = section(page).getByText(/due date|named card-index/);
  await expect(described).toHaveCount(0);

  await expect(foldOf(phase)).toHaveAccessibleName("Phase 1 Card index");
  const copied = await phase.locator(".step-name").evaluate((name) => {
    getSelection()!.selectAllChildren(name);
    const text = getSelection()!.toString();
    getSelection()!.removeAllRanges();
    return text;
  });
  /* By touch the name is pressed as a whole, so none of it is selected. */
  expect(copied).toBe(isMobile ? "" : "Phase 1 Card index");

  await foldOf(phase).click();
  await expectFullWidth(phase, ofPhase.trim());
  await expect(phase.locator("b")).toHaveCount(0);
  await expect(described).toHaveCount(1);
  await expect(foldOf(rowOf(page, "Task 2"))).toHaveCount(0);

  await expect(foldOf(task)).toHaveAccessibleName("Task 1 Scan");
  await foldOf(task).click();
  await expectFullWidth(task, ofTask);
  await expectNoSidewaysScrolling(page);

  await page.reload();
  await expect(phase.getByRole("paragraph")).toHaveText(ofPhase.trim());
  await expect(task.getByRole("paragraph")).toHaveText(ofTask);

  await foldOf(task).click();
  await expect(task.getByRole("paragraph")).toHaveCount(0);
  await foldOf(phase).click();
  await expect(described).toHaveCount(0);

  /* What a browser may already hold: the plan's name, and each fold the user chose. */
  await page.evaluate(
    (name) =>
      localStorage.setItem(
        "agent-board.initiative-folds",
        JSON.stringify([
          [name, { section: true, completed: true, "phase/1": true }],
        ]),
      ),
    NAME,
  );
  await page.reload();
  await expect(phase.getByRole("paragraph")).toHaveText(ofPhase.trim());
  await expect(completedGroup(page)).toHaveAttribute("aria-expanded", "true");
  await expect(rowOf(page, "Phase 2")).toBeVisible();
});

const DESCRIPTION = "Members find a book by what is written on its shelf. "
  .repeat(4)
  .trim();

/** One completed phase, then phases 2 to 15 in progress and 16 to 40 not started. */
function longPlan(changes: Record<number, object> = {}): Plan {
  const phases = Array.from({ length: 40 }, (_, index) => {
    const id = index + 1;
    const state =
      id === 1
        ? { status: "completed", completedAt: minutesAgo(2000) }
        : id <= 15
          ? { status: "in_progress", startedAt: minutesAgo(302) }
          : { status: "pending" };
    return {
      title: `Shelf ${id}`,
      description: DESCRIPTION,
      ...state,
      ...changes[id],
    };
  });
  return { name: NAME, phases };
}

/** The top edge of what the lists are seen in. */
async function topOfLists(page: Page, project: string): Promise<number> {
  return project === "desk"
    ? (await rectangleOf(listsScroller(page, project))).top
    : (await rectangleOf(page.locator("#phone-bar"))).bottom;
}

/** The rows in the window below `row`, with their elements and places. */
async function rowsBelow(page: Page, row: Locator) {
  const { bottom } = await rectangleOf(row);
  const { height } = page.viewportSize()!;
  const rows = [];
  for (const locator of await section(page).getByRole("listitem").all()) {
    const element = (await locator.elementHandle())!;
    const box = await element.evaluate((item: Element) => {
      const { top, bottom } = item.getBoundingClientRect();
      /* The row of the completed phases has its label alone. */
      const name = item.querySelector(".step-name, .group-label")!.textContent;
      return { top, bottom, name };
    });
    if (box.top >= bottom - 1 && box.bottom <= height)
      rows.push({ element, name: box.name, top: box.top });
  }
  return rows;
}

const CHANGES = [
  {
    change: "starts and moves up",
    read: 24,
    to: { status: "in_progress", startedAt: minutesAgo(12.2) },
    async arrived(page: Page) {
      const names = section(page).locator(".step-name");
      await expect(names.nth(14)).toHaveText("Phase 24 Shelf 24");
    },
  },
  {
    change: "is completed and leaves for the closed group",
    read: 10,
    to: {
      status: "completed",
      startedAt: minutesAgo(302),
      completedAt: minutesAgo(12.2),
    },
    async arrived(page: Page) {
      await expect(completedRow(page).locator(".number")).toHaveText("2");
      await expect(rowOf(page, "Phase 10")).toHaveCount(0);
    },
  },
];

for (const anchoring of [true, false])
  test(`rows stay in place while a description is opened and closed and while the phase being read changes, ${
    anchoring ? "with" : "without"
  } the browser's scroll anchoring`, async ({
    page,
    board,
    sessions,
    isMobile,
  }, { project }) => {
    const { sid } = await sessions.add({ initiative: longPlan() });
    await page.clock.install();
    await openSection(page, sid, isMobile);
    if (!anchoring)
      await page.addStyleTag({ content: "* { overflow-anchor: none }" });
    const scroller = listsScroller(page, project.name);

    await test.step("a description is opened and closed", async () => {
      const row = rowOf(page, "Phase 24");
      await scrollRowTo(scroller, row, 300);
      const above = rowOf(page, "Phase 23");
      const places = async () => [
        (await rectangleOf(above)).top,
        (await rectangleOf(row)).top,
      ];
      const before = await places();
      const element = await row.elementHandle();
      for (const count of [1, 0]) {
        await foldOf(row).click();
        await expect(row.getByRole("paragraph")).toHaveCount(count);
        const now = await places();
        now.forEach((top, index) =>
          expect(Math.abs(top - before[index])).toBeLessThanOrEqual(1),
        );
        expect(
          await row.evaluate((now, before) => now === before, element),
        ).toBe(true);
      }
    });

    const changes: Record<number, object> = {};
    for (const { change, read, to, arrived } of CHANGES)
      await test.step(`the phase being read ${change}`, async () => {
        const row = rowOf(page, `Phase ${read}`);
        await foldOf(row).click();
        await expect(row.getByRole("paragraph")).toBeVisible();
        /* Just under the edge, so that it is the first row in sight. */
        const edge = await topOfLists(page, project.name);
        await scrollRowTo(scroller, row, edge - 4);
        const others = await rowsBelow(page, row);
        expect(others.length, "rows in sight below").toBeGreaterThan(3);

        changes[read] = to;
        board.changeInitiative(sid, longPlan(changes));
        await expect(async () => {
          await poll(page);
          await arrived(page);
        }).toPass({ timeout: 15000 });

        for (const { element, name, top } of others) {
          const now = await element.evaluate((item: Element) => ({
            top: item.getBoundingClientRect().top,
            connected: item.isConnected,
          }));
          expect(now.connected, `${name} keeps its element`).toBe(true);
          expect(
            Math.abs(now.top - top),
            `how far ${name} moved`,
          ).toBeLessThanOrEqual(1);
        }
      });
  });
