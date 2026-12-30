import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import {
  expectNoSidewaysScrolling,
  factOf,
  openPlan,
  openStep,
  section,
  stepRow,
} from "./initiative";
import {
  closeSheet,
  endOfLists,
  hold,
  listsScroller,
  openedSheet,
  poll,
  scrollRowTo,
} from "./overview";
import {
  standInForClipboard,
  standInForCopyCommand,
} from "./support/clipboard";
import { isAmber } from "./support/amber";
import { inkOf, rectangleOf, scrollOf } from "./support/geometry";
import { expectHeadInOneRow } from "./support/sheet-head";
import { expect, test, type TestSessions } from "./support/test";
import { useWideFont } from "./support/wide-font";
import type { Session } from "../../../scripts/lib/throwaway-board.mjs";

type Plan = NonNullable<Session["initiative"]>;

const NAME = "catalogue-migration";
/** Longer than the head of the plan has room for on one line, at any size. */
const LONG_NAME = `${"card-catalogue-".repeat(16)}migration`;
const REPOSITORY = "https://github.com/example-library/lending-library";
const COMMIT = `${REPOSITORY}/commit/${"3f9a0c2d".repeat(5)}`;
const PLAN_REQUEST = /\/api\/sessions\/[^/]+\/initiative$/;
/** Longer than two lines of a phone. The plan's files give none like it to a completed task. */
const TASK_SENTENCE =
  "nothing heard for 25\u00a0min · Scan the old cards of the reading room, of the cellar and of the van";
/** Takes two lines in a row of a phone. */
const LONG_TITLE = "Compare the scans of every drawer with the old cards";

const minutesAgo = (minutes: number) =>
  new Date(Date.now() - minutes * 60000).toISOString();

const unfoldOf = (page: Page, phase: number) =>
  section(page).getByRole("button", { name: `Tasks of phase ${phase}` });

/** The numbers of the phases in a group, as they stand in it. */
const phasesIn = (page: Page, group: "waiting" | "work" | "next") =>
  page.locator(`#initiative-${group} [data-step]`).evaluateAll((rows) =>
    rows.flatMap((row) => {
      const phase = row.getAttribute("data-step")!.match(/\/phase\/(\d+)$/);
      return phase ? [Number(phase[1])] : [];
    }),
  );

/** The titles of the rows begin at one distance from the window's edge, whatever stands before them. */
async function expectTitlesAligned(rows: Locator[]): Promise<void> {
  const starts: number[] = [];
  for (const row of rows)
    starts.push(
      await row.locator(".grouped-title").evaluate((element) => {
        const words = document.createRange();
        words.selectNodeContents(element);
        return words.getBoundingClientRect().left;
      }),
    );
  expectOnePlace(starts, "the starts of the titles");
}

function expectOnePlace(places: number[], of: string): void {
  expect(
    Math.max(...places) - Math.min(...places),
    `${of}: ${places.join(", ")}`,
  ).toBeLessThanOrEqual(0.5);
}

/** The numbers of the rows end at one small distance before their text, all lines of which begin at
 * one place, and are as bold as the title. Returns how many lines the title of each row takes. */
async function expectNumbersBesideText(rows: Locator[]): Promise<number[]> {
  const placesOf = (row: Locator) =>
    row.evaluate((element) => {
      const rectanglesOf = (node: Node) => {
        const range = document.createRange();
        range.selectNodeContents(node);
        return [...range.getClientRects()];
      };
      const title = rectanglesOf(element.querySelector(".grouped-title")!);
      const secondLine = element.querySelector(".grouped-line-words")!;
      /* The digits come last, after the hidden word. */
      const [digits] = rectanglesOf(
        element.querySelector(".grouped-row-number")!.lastChild!,
      );
      const [numberWeight, titleWeight] = [
        ".grouped-row-number",
        ".grouped-title",
      ].map(
        (part) => getComputedStyle(element.querySelector(part)!).fontWeight,
      );
      return {
        numberWeight,
        titleWeight,
        titleLines: new Set(title.map(({ top }) => Math.round(top))).size,
        starts: [
          ...title.map(({ left }) => left),
          secondLine.getBoundingClientRect().left,
        ],
        gap: title[0].left - digits.right,
        fromFirstLine: Math.abs(title[0].top - digits.top),
      };
    });
  const places = await Promise.all(rows.map(placesOf));
  expectOnePlace(
    places.flatMap(({ starts }) => starts),
    "the starts of the lines",
  );
  const gaps = places.map(({ gap }) => gap);
  expectOnePlace(gaps, "the gaps after the numbers");
  expect(Math.min(...gaps)).toBeGreaterThanOrEqual(4);
  expect(Math.max(...gaps)).toBeLessThanOrEqual(10);
  for (const { fromFirstLine, numberWeight, titleWeight } of places) {
    expect(fromFirstLine, "level with the first line").toBeLessThanOrEqual(1);
    expect(numberWeight, "as bold as the title").toBe(titleWeight);
  }
  return places.map(({ titleLines }) => titleLines);
}

/** The figures of the head stand on one row, each column whole and inside the window, its label on
 * one line and its figure at the start of it. Returns where the columns begin. */
async function figurePlaces(page: Page): Promise<number[]> {
  const columns = section(page).locator(".plan-figures > li");
  await expect(columns).toHaveCount(3);
  const boxes = [];
  for (const column of await columns.all()) {
    boxes.push(await rectangleOf(column));
    const { width, visibleWidth } = await scrollOf(column);
    expect.soft(width, "a figure's width").toBeLessThanOrEqual(visibleWidth);

    const { figure, label, lines } = await column.evaluate((column) => {
      const rectanglesOf = (node: Node) => {
        const range = document.createRange();
        range.selectNodeContents(node);
        return [...range.getClientRects()];
      };
      const figure = column.querySelector(".plan-figure")!;
      const label = rectanglesOf(column.querySelector(".plan-figure-label")!);
      return {
        /* The amber one begins with its box. */
        figure: figure.matches(".needs")
          ? figure.getBoundingClientRect().left
          : rectanglesOf(figure)[0].left,
        label: label[0].left,
        lines: new Set(label.map(({ top }) => Math.round(top))).size,
      };
    });
    expect.soft(lines, "the lines of a figure's label").toBe(1);
    expect
      .soft(Math.abs(figure - label), "from a label's start to its figure")
      .toBeLessThanOrEqual(1);
  }
  for (const [index, { left }] of boxes.slice(1).entries())
    expect
      .soft(left - boxes[index]!.right, "the gap between two figures")
      .toBeGreaterThanOrEqual(11.5);
  expectOnePlace(
    boxes.map(({ top }) => top),
    "the tops of the figures",
  );
  expect(boxes[2]!.right).toBeLessThanOrEqual(page.viewportSize()!.width);
  const grid = await rectangleOf(section(page).locator(".plan-figures"));
  const title = await rectangleOf(section(page).locator(".plan-title h2"));
  expect(grid.width, "the largest width").toBeLessThanOrEqual(360);
  expectOnePlace([title.left, grid.left], "the start of the figures");
  await expect(columns.getByRole("button")).toHaveCount(0);
  await expect(section(page).locator(".plan-count")).toHaveCSS(
    "white-space",
    "nowrap",
  );
  return boxes.map(({ left }) => left);
}

/** What a screen reader hears of the figures, each with its label. */
const figuresOf = (page: Page) =>
  section(page).locator(".plan-figures .visually-hidden");

const headingsOf = (page: Page) =>
  section(page).locator(".grouped-head .grouped-label");

const colourOf = (locator: Locator) =>
  locator.evaluate((element) => getComputedStyle(element).color);

/** The title of every row and the parts of its line are in sight whole, but for a text that has a
 * limit of lines, and no line of parts begins or ends with a separator. */
async function expectRowsWhole(page: Page): Promise<void> {
  for (const row of await section(page).locator("[data-step]").all()) {
    const key = await row.getAttribute("data-step");
    const parts = await row
      .locator(".line-part:not(:has(.line-part-limited, .line-part-capped))")
      .all();
    for (const words of [row.locator(".grouped-title"), ...parts]) {
      const { cutOff } = await inkOf(words, row);
      expect
        .soft(cutOff, `cut off in ${key}: "${await words.textContent()}"`)
        .toBeLessThanOrEqual(0.5);
    }

    /* A separator stands in the gap before its part, so that of a part which begins a line is
       outside the line's box. */
    const { overflow, astray } = await row
      .locator(".line-parts")
      .evaluate((line) => {
        const { columnGap, overflowX } = getComputedStyle(line);
        const edge = line.getBoundingClientRect().left;
        const boxes = [...line.children].map((part) =>
          part.getBoundingClientRect(),
        );
        const isAstray = (box: DOMRect, index: number) => {
          if (index === 0 || Math.abs(box.left - edge) <= 0.5) return false;
          const before = boxes[index - 1];
          return (
            Math.abs(box.top - before.top) > 0.5 ||
            box.left - before.right < parseFloat(columnGap) - 0.5
          );
        };
        return {
          overflow: overflowX,
          astray: [...line.children]
            .filter((_, index) => isAstray(boxes[index], index))
            .map((part) => part.textContent),
        };
      });
    expect.soft(overflow, `the overflow of the line in ${key}`).toBe("clip");
    expect
      .soft(astray, `parts of ${key} neither beside another nor at the start`)
      .toEqual([]);
    for (const words of await row.locator(".line-part").allTextContents())
      expect.soft(words, `a part of ${key}`).not.toMatch(/^\s*·|·\s*$/);
  }
}

/** The parts of the row's line stand on one line. */
async function expectOneLine(row: Locator): Promise<void> {
  const { height, lineHeight } = await row
    .locator(".line-parts")
    .evaluate((line) => ({
      height: line.getBoundingClientRect().height,
      lineHeight: parseFloat(getComputedStyle(line).lineHeight),
    }));
  expect
    .soft(height, `the height of "${await row.textContent()}"`)
    .toBeLessThanOrEqual(lineHeight + 1);
}

/** Beside the text of the row there is at most its arrow. */
async function expectOnlyArrowAtEnd(row: Locator): Promise<void> {
  await expect
    .soft(
      row.locator(":scope > :is(.grouped-text, .grouped-numbered) ~ :not(svg)"),
    )
    .toHaveCount(0);
}

/** What the rows and the head of the plan keep in sight in a narrow list. */
async function expectKeptInNarrowList(page: Page): Promise<void> {
  await expectRowsWhole(page);
  await expectOneLine(stepRow(page, 3));
  for (const phase of [1, 2, 3, 4, 5])
    await expectOnlyArrowAtEnd(stepRow(page, phase));

  await figurePlaces(page);

  const warned = stepRow(page, 5);
  const triangle = await inkOf(
    warned.locator(".grouped-line-words svg"),
    warned,
  );
  expect
    .soft(triangle.cutOff, "how much of the warning triangle is cut off")
    .toBeLessThanOrEqual(0.5);

  const unfolding = unfoldOf(page, 3);
  const opening = stepRow(page, 2, 1);
  const [arrow, chevron] = [
    await inkOf(unfolding.locator("svg"), unfolding),
    await inkOf(opening.locator(":scope > svg"), opening),
  ];
  for (const side of ["width", "height"] as const)
    expect
      .soft(Math.abs(arrow[side] - chevron[side]), `the arrows' ${side}`)
      .toBeLessThanOrEqual(0.5);

  await expectOnlyArrowAtEnd(opening);
}

test("the head and the groups say where the plan stands, and the sheet of a phase or a task says the rest", async ({
  page,
  board,
  sessions,
}, { project }) => {
  const ofPhase = (
    "Members see <b>every</b> loan & its due date. " +
    "The old cards are kept until each of them has been compared with the catalogue. ".repeat(
      3,
    )
  ).trim();
  const ofTask = `The scans are named ${"card-index-".repeat(12)} by drawer.`;
  const plan: Plan = {
    name: LONG_NAME,
    phases: [
      {
        title: "Member records",
        status: "completed",
        startedAt: minutesAgo(3 * 1440 + 200.4),
        completedAt: minutesAgo(3 * 1440 + 10.2),
        commitUrl: COMMIT,
      },
      {
        title: "Card index",
        status: "in_progress",
        startedAt: minutesAgo(302),
        description: ofPhase,
        prUrl: `${REPOSITORY}/pull/41`,
        tasks: [
          {
            id: 1,
            title: "Scan",
            status: "completed",
            model: "opus",
            review: { outcome: "as_planned" },
            startedAt: minutesAgo(300.4),
            completedAt: minutesAgo(220.2),
            description: ofTask,
          },
          {
            id: 2,
            title: "Install the scanner",
            type: "user",
            status: "pending",
          },
        ],
      },
      {
        title: "Loan history",
        status: "in_progress",
        startedAt: minutesAgo(12.2),
        branch: "loan-history",
        tasks: [{ id: 1, title: "Import", status: "in_progress" }],
      },
      { title: "Reminders", status: "pending", blockedBy: [2] },
      { title: "Fines", status: "pending", splitStartedAt: minutesAgo(33.2) },
    ],
  };
  const { sid } = await sessions.add({
    initiative: plan,
    items: {
      "renewal-pr": {
        kind: "pr",
        title: "Show due dates to members",
        url: `${REPOSITORY}/pull/41`,
      },
    },
  });
  /* The server takes the state of a pull request from GitHub alone, which no test asks. */
  const replies = await BoardReplies.of(page);
  replies.change((reply) => {
    const session = reply.sessions.find(({ id }) => id === sid);
    const items = session?.items as { id: string }[];
    changeSession(reply, sid, {
      items: items.map((item) =>
        item.id === "renewal-pr"
          ? { ...item, prState: "open", checks: "passing" }
          : item,
      ),
    });
  });
  /* Numbers of a plan with more phases and tasks than this one has. */
  const longerNumbers = ["45", "126"];
  let withLongerNumbers = false;
  await page.route(PLAN_REQUEST, async (route) => {
    const response = await route.fetch();
    const sent = await response.json();
    sent.phases[2].says = {
      text: "working: Import",
      mark: "running",
      short: "",
    };
    sent.phases[1].tasks[0].says = { text: TASK_SENTENCE, mark: "done" };
    /* The only row whose mark is the warning triangle. */
    if (sent.phases[4]) sent.phases[4].says.mark = "warn";
    if (withLongerNumbers) {
      const [, { tasks }, , waiting] = sent.phases;
      for (const id of longerNumbers) {
        tasks.push({
          ...tasks[0],
          id,
          title: id === "45" ? LONG_TITLE : tasks[0].title,
        });
        sent.phases.push({ ...waiting, id });
      }
    }
    await route.fulfill({ response, json: sent });
  });
  await page.clock.install();
  await openPlan(page, sid);

  await expect(
    section(page).getByRole("heading", { name: LONG_NAME }),
  ).toBeVisible();
  await expect(section(page)).toContainText("1 of 5 completed");
  await expect(figuresOf(page)).toHaveText([
    "Waiting for you 1",
    "In work 1",
    "To come 2",
  ]);
  await expect(headingsOf(page)).toHaveText([
    "Waiting for you 1",
    "In work 1",
    "To come 2",
  ]);
  await expect(section(page).locator(".plan-warning")).toContainText(
    "Phase 5 has a warning",
  );
  expect(
    await isAmber(section(page).locator(".plan-figures > li").first()),
  ).toBe(true);
  expect(await phasesIn(page, "waiting")).toEqual([2]);
  expect(await phasesIn(page, "work")).toEqual([3]);
  expect(await phasesIn(page, "next")).toEqual([5, 4]);

  const asking = stepRow(page, 2);
  await expect(asking).toContainText("waits for you: Install the scanner");
  await expect(asking).toContainText("1 of 2 tasks");
  await expect(asking).not.toContainText("5 h");
  await expect(asking).not.toContainText("loan & its due date");
  await expect(stepRow(page, 3)).toContainText("0 of 1 task done");
  await expect(stepRow(page, 3).locator(".line-part")).toHaveText([
    "0 of 1",
    "working for 12 min",
  ]);
  await expect(stepRow(page, 4)).toContainText("after 2");
  await expect(stepRow(page, 5)).toContainText(
    "not started · being split into tasks",
  );
  await expect(stepRow(page, 2, 1)).toContainText(
    "finished 3 h ago, ran 1 h 20 min",
  );
  await expect(stepRow(page, 2, 1)).toContainText("opus");
  expect(await isAmber(asking)).toBe(true);
  expect(await isAmber(stepRow(page, 2, 2))).toBe(true);
  expect(await isAmber(stepRow(page, 4))).toBe(false);
  expect(await isAmber(stepRow(page, 3))).toBe(false);

  const completed = page.locator("#initiative-completed");
  await expect(completed).toContainText("Completed 1");
  await expect(stepRow(page, 1)).toHaveCount(0);
  await page.locator("#initiative-completed-toggle").click();
  await expect(stepRow(page, 1)).toContainText("finished 3 d ago");
  await expect(stepRow(page, 1)).not.toContainText("ran ");
  await expectNoSidewaysScrolling(page);

  await openStep(page, asking);
  await expect(openedSheet(page)).toContainText("Card index");
  await expect(openedSheet(page).getByText(ofPhase)).toBeVisible();
  await expect(openedSheet(page).locator("b")).toHaveCount(0);
  await expect(factOf(page, "Tasks")).toHaveText("1 of 2 tasks");
  await expect(factOf(page, "Started")).toHaveText("5 h ago");
  const pullRequest = factOf(page, "Pull request");
  await expect(pullRequest).toContainText("example-library/lending-library#41");
  await expect(pullRequest).toContainText(/open/i);
  await expect(pullRequest).toContainText(/passing/i);
  await closeSheet(page);
  await expect(asking).toBeFocused();

  await openStep(page, stepRow(page, 2, 1));
  await expect(factOf(page, "Model")).toHaveText("opus");
  await expect(factOf(page, "Outcome")).toHaveText("as planned");
  await expect(factOf(page, "Finished")).toHaveText("3 h ago, ran 1 h 20 min");
  await expect(openedSheet(page).getByText(ofTask)).toBeVisible();
  const body = await scrollOf(openedSheet(page).locator(".pane-body"));
  expect(body.width).toBeLessThanOrEqual(body.visibleWidth);
  await closeSheet(page);

  await openStep(page, stepRow(page, 1));
  await expect(factOf(page, "Commit")).toContainText(
    "example-library/lending-library@3f9a0c2",
  );
  await expect(factOf(page, "Finished")).toHaveText("3 d ago, ran 3 h 10 min");
  await closeSheet(page);
  await openStep(page, stepRow(page, 3));
  await expect(factOf(page, "Branch")).toHaveText("loan-history");
  await closeSheet(page);
  await openStep(page, stepRow(page, 4));
  await expect(factOf(page, "Waits for")).toHaveText("Phase 2");
  await closeSheet(page);

  if (project.name === "phone") {
    await page.setViewportSize({ width: 375, height: 667 });
    await expectKeptInNarrowList(page);
  }
  const placesOfFigures = await figurePlaces(page);
  await useWideFont(page);
  await expectNoSidewaysScrolling(page);

  await openStep(page, stepRow(page, 5));
  await expect(factOf(page, "Split started")).toHaveText("33 min ago");
  await page.clock.fastForward("10:00");
  await poll(page);
  await expect(factOf(page, "Split started")).toHaveText("43 min ago");
  await expect(stepRow(page, 3)).toContainText("working for 22 min");

  board.changeInitiative(sid, { ...plan, phases: plan.phases.slice(0, -1) });
  await expect(async () => {
    await poll(page);
    await expect(openedSheet(page)).toBeHidden({ timeout: 1000 });
  }).toPass({ timeout: 15000 });
  await expect(stepRow(page, 5)).toHaveCount(0);
  await expect(stepRow(page, 4)).toBeFocused();

  withLongerNumbers = true;
  await page.reload();
  await expect(stepRow(page, 126)).toBeVisible();
  await expect(stepRow(page, 2, 126)).toBeVisible();
  /* Other numbers leave every figure where it was. */
  await expect(figuresOf(page)).toHaveText([
    "Waiting for you 1",
    "In work 1",
    "To come 3",
  ]);
  for (const [column, left] of (await figurePlaces(page)).entries())
    expectOnePlace([placesOfFigures[column]!, left], `figure ${column + 1}`);
  await expectTitlesAligned([4, 45, 126].map((phase) => stepRow(page, phase)));
  /* The last one waits for the user. */
  const tasks = [1, 45, 126, 2].map((task) => stepRow(page, 2, task));
  const [, linesOfLongTitle] = await expectNumbersBesideText(tasks);
  if (project.name === "phone") expect(linesOfLongTitle).toBeGreaterThan(1);
  await useWideFont(page);
  await expectNumbersBesideText(tasks);
});

/** 300 characters. */
const FREE_TEXT =
  `waits for you: ${"Say which of the drawers are to be scanned first, those by the door or those by the stairs. ".repeat(
    4,
  )}`
    .slice(0, 299)
    .trimEnd()
    .padEnd(300, "?");
const LEFT_ALONE = "nothing has worked on this since 05:09";
const AFTER_EIGHT = "after 1, 2, 3, 4, 5, 6, 7 and\u00a08";
const EARLIER_SENTENCE =
  "working: Compare the scans of every drawer with the old cards and note what is missing in the catalogue";

const tasksDone = (done: number, total: number) =>
  Array.from({ length: total }, (_, index) => ({
    id: String(index + 1),
    title: `Drawer ${index + 1}`,
    status: index < done ? "completed" : "pending",
  }));

/** As long as the plan's own line on what a phase waits for may be. */
const LONG_WAIT =
  "waits for the bookbinder, who has the cards of drawer 7 and of each drawer below it. "
    .repeat(4)
    .slice(0, 300);

/** Phases as the server sends them. The first one's tasks are unfolded. */
const SENT_PHASES = [
  {
    id: "9",
    title: "Card index",
    status: "in_progress",
    says: { text: "waits for you", mark: "waiting", short: FREE_TEXT },
    tasks: [
      {
        id: "1",
        title: LONG_TITLE,
        status: "completed",
        type: "verification",
        model: "opus",
        outcome: "as_planned",
        startedAt: minutesAgo(300.4),
        completedAt: minutesAgo(220.2),
        says: { text: TASK_SENTENCE, mark: "done" },
      },
      {
        id: "2",
        title: LONG_TITLE,
        status: "in_progress",
        type: "implementation",
        model: "opus",
        says: { text: LONG_WAIT, mark: "waiting" },
      },
      {
        id: "3",
        title: "Scan",
        status: "completed",
        type: "implementation",
        model: "opus",
        completedAt: minutesAgo(220.2),
        says: { text: "done", mark: "done" },
      },
    ],
  },
  {
    id: "10",
    title: LONG_TITLE,
    status: "in_progress",
    startedAt: minutesAgo(125),
    says: { text: "working: Drawer 10", mark: "running", short: "" },
    tasks: tasksDone(9, 16),
  },
  {
    id: "11",
    title: "Loan history",
    status: "in_progress",
    startedAt: minutesAgo(900),
    says: {
      text: `${LEFT_ALONE} · Task 101 Drawer 101`,
      mark: "warn",
      short: LEFT_ALONE,
    },
    tasks: tasksDone(100, 126),
  },
  {
    id: "12",
    title: "Fines",
    status: "in_progress",
    startedAt: minutesAgo(30),
    says: { text: EARLIER_SENTENCE, mark: "running" },
    tasks: tasksDone(1, 2),
  },
  {
    id: "126",
    title: LONG_TITLE.repeat(3),
    status: "pending",
    says: {
      text: "waiting for Phases 1, 2, 3, 4, 5, 6, 7 and 8",
      mark: "waiting",
      short: AFTER_EIGHT,
    },
  },
];

test("a row of the plan is read whole in a narrow list, but for a free text, which its sheet holds whole", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    initiative: {
      name: NAME,
      phases: [{ title: "Card index", status: "in_progress" }],
    },
  });
  await page.route(PLAN_REQUEST, async (route) => {
    const response = await route.fetch();
    const sent = await response.json();
    await route.fulfill({ response, json: { ...sent, phases: SENT_PHASES } });
  });
  /* The desk's window leaves the Overview and the Control view 1118 px together. */
  if (project.name === "desk")
    await page.addInitScript(() =>
      localStorage.setItem("agent-board.split", "0.3399"),
    );
  await openPlan(page, sid);

  const [asking, working, leftAlone, earlier, waiting] = SENT_PHASES.map(
    ({ id }) => stepRow(page, Number(id)),
  );
  await expect(working).toContainText("9 of 16 tasks done, working for 2 h");
  await expect(leftAlone).toContainText(`100 of 126 tasks done, ${LEFT_ALONE}`);
  await expect(earlier).toContainText(EARLIER_SENTENCE);
  await expect(earlier).not.toContainText("working for");
  await expect(waiting).toContainText(AFTER_EIGHT);

  await expect(headingsOf(page)).toHaveText([
    "Waiting for you 1",
    "In work 3",
    "To come 1",
  ]);
  await expect(figuresOf(page)).toHaveText([
    "Waiting for you 1",
    "In work 3",
    "To come 1",
  ]);

  const expectRows = async () => {
    await figurePlaces(page);
    await expectRowsWhole(page);
    for (const row of [asking, working, leftAlone, earlier, waiting])
      await expectOnlyArrowAtEnd(row);

    const count = leftAlone.locator(".line-part").first();
    await expect(count).toHaveText("100 of 126");
    await expect(working.locator(".line-part")).toHaveText([
      "9 of 16",
      "working for 2 h",
    ]);
    const line = await rectangleOf(leftAlone.locator(".line-parts"));
    const { left, top, height } = await rectangleOf(count);
    expect.soft(left, "the start of the count").toBeCloseTo(line.left, 0);
    expect.soft(top, "the top of the count").toBeCloseTo(line.top, 0);
    const freeText = asking.locator(".line-part-limited");
    const { lineHeight, shown, whole } = await freeText.evaluate((words) => ({
      lineHeight: parseFloat(getComputedStyle(words).lineHeight),
      shown: words.clientHeight,
      whole: words.scrollHeight,
    }));
    expect.soft(height, "the count's lines").toBeLessThan(2 * lineHeight - 1);
    expect
      .soft(Math.abs(shown - 3 * lineHeight), "the free text's three lines")
      .toBeLessThanOrEqual(1);
    expect.soft(whole, "the whole free text").toBeGreaterThan(shown + 1);

    const held = stepRow(page, 9, 2);
    const sentence = held.locator(".line-part").first();
    await expect(sentence).toHaveText(LONG_WAIT);
    const { cutOff } = await inkOf(sentence, held);
    expect
      .soft(cutOff, "how much of a task's sentence is cut off")
      .toBeLessThanOrEqual(0.5);
    await expect(held.locator(".line-part")).toHaveText([LONG_WAIT, "opus"]);

    await expect(stepRow(page, 9, 1).locator(".line-part").nth(2)).toHaveText(
      "ran 1 h 20 min",
    );
    await expect(stepRow(page, 9, 3).locator(".line-part")).toHaveText([
      "finished 3 h ago",
      "opus",
    ]);
  };

  if (project.name === "desk") {
    const overview = listsScroller(page, project.name);
    await expect
      .poll(async () => (await rectangleOf(overview)).width)
      .toBe(380);
    await expectRows();
  } else
    for (const width of [320, 375])
      await test.step(`in a window of ${width} px`, async () => {
        await page.setViewportSize({ width, height: 667 });
        await expectRows();
        await expectNoSidewaysScrolling(page);
        if (width === 375) await expectOneLine(working);
      });

  await openStep(page, asking);
  const state = openedSheet(page).locator(".step-state");
  await expect(state).toHaveText(FREE_TEXT);
  const { cutOff } = await inkOf(state.locator(":scope > span").last(), state);
  expect(cutOff, "how much of the sheet's text is cut off").toBeLessThanOrEqual(
    0.5,
  );
});

/** About 150 characters. */
const LONG_CALL =
  "Compare the scans of every drawer in the reading room with the old cards, and note for each of them which titles, dates and shelf marks are missing now";
const SHORT_CALL = "Count cards";
/** Takes two lines of a task's row in a phone's window. */
const TWO_LINE_CALL = "Run the head case thirty-two times";

/** A task whose call has run for six minutes. */
const runningTask = (id: string, call: string) => ({
  id,
  title: LONG_TITLE,
  status: "in_progress",
  type: "implementation",
  model: "opus",
  startedAt: minutesAgo(20.5),
  says: {
    text: `${call} · 6\u00a0min`,
    mark: "running",
    short: call,
    since: minutesAgo(6.5),
  },
});

/** The lines that a text with a limit has in sight, and the words of it that are neither whole in
 * sight nor whole out of it. */
const cappedText = (text: Locator) =>
  text.evaluate((element) => {
    const { top, bottom } = element.getBoundingClientRect();
    const node = element.lastChild as Text;
    const broken = [...node.data.matchAll(/\S+/g)].filter((word) => {
      const range = document.createRange();
      range.setStart(node, word.index);
      range.setEnd(node, word.index + word[0].length);
      const boxes = [...range.getClientRects()];
      const isInSight = boxes.every(
        (box) => box.top >= top - 1 && box.bottom <= bottom + 1,
      );
      const isOutOfSight = boxes.every((box) => box.top >= bottom - 1);
      return boxes.length !== 1 || !(isInSight || isOutOfSight);
    });
    return {
      lines: (bottom - top) / parseFloat(getComputedStyle(element).lineHeight),
      hasMore: element.scrollHeight > element.clientHeight + 1,
      broken: broken.map(([word]) => word),
    };
  });

/** Where a task's row has the words of its step, and each phrase of the line below them: how many
 * lines it stands in and how far it reaches out of the line. */
const linePlaces = (row: Locator) =>
  row.evaluate((element) => {
    const words = element.querySelector(".line-part:has(.line-part-capped)")!;
    const line = words.parentElement!.getBoundingClientRect();
    const phrases = [...element.querySelectorAll(".line-part")].slice(1);
    const gaps =
      (phrases.length - 1) *
      parseFloat(getComputedStyle(words.parentElement!).columnGap);
    return {
      words: words.getBoundingClientRect().toJSON() as DOMRect,
      hasRoom:
        phrases.reduce(
          (width, phrase) => width + phrase.getBoundingClientRect().width,
          gaps,
        ) <= line.width,
      phrases: phrases.map((phrase) => {
        const range = document.createRange();
        range.selectNodeContents(phrase);
        const boxes = [...range.getClientRects()];
        const { left, top, height } = phrase.getBoundingClientRect();
        return {
          left,
          top: Math.round(top),
          lines: Math.round(
            height / parseFloat(getComputedStyle(phrase).lineHeight),
          ),
          outside: Math.max(...boxes.map((box) => box.right)) - line.right,
        };
      }),
    };
  });

/** Opens a plan whose one phase has a task with a long call, one with a short call and one whose
 * call takes two lines of a phone's row. */
async function openCallPlan(page: Page, sid: string): Promise<void> {
  const phases = [
    {
      id: "1",
      title: "Card index",
      status: "in_progress",
      startedAt: minutesAgo(30),
      says: { text: `working: ${LONG_CALL}`, mark: "running", short: "" },
      tasks: [
        runningTask("1", LONG_CALL),
        runningTask("2", SHORT_CALL),
        runningTask("3", TWO_LINE_CALL),
      ],
    },
  ];
  await page.route(PLAN_REQUEST, async (route) => {
    const response = await route.fetch();
    const sent = await response.json();
    await route.fulfill({ response, json: { ...sent, phases } });
  });
  await openPlan(page, sid);
  await expect(stepRow(page, 1, 1)).toContainText(LONG_CALL);
}

test("what a task's call does takes two lines of its row at most, and how long it has lasted and how long the task has run stand whole below them", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "the windows are a phone's");
  const { sid } = await sessions.add({
    initiative: {
      name: NAME,
      phases: [{ title: "Card index", status: "in_progress" }],
    },
  });
  await openCallPlan(page, sid);

  const phase = stepRow(page, 1);
  const [long, short, twoLines] = [1, 2, 3].map((task) =>
    stepRow(page, 1, task),
  );
  /* `under` is the part of the phase's row below which its tasks begin, and `room` what a task's
     number and title have together: the number's column is measured in digits, so only the sum is
     the same in every font. */
  for (const { under, room, ...size } of [
    { width: 320, height: 568, under: ".grouped-box", room: 212 },
    { width: 360, height: 640, under: ".grouped-box", room: 252 },
    { width: 375, height: 667, under: ".grouped-title", room: 215 },
  ])
    await test.step(`in a window of ${size.width} px`, async () => {
      await page.setViewportSize(size);
      await expectRowsWhole(page);
      await expectNoSidewaysScrolling(page);
      const phaseTitle = await rectangleOf(phase.locator(".grouped-title"));
      const tasksStart = (await rectangleOf(phase.locator(under))).left;

      const ofLong = await cappedText(long.locator(".line-part-capped"));
      expect.soft(ofLong.lines, "the lines of the long one").toBeCloseTo(2, 1);
      expect.soft(ofLong.hasMore, "whether the long one has more").toBe(true);
      expect.soft(ofLong.broken, "words cut by the limit").toEqual([]);
      const ofShort = await cappedText(short.locator(".line-part-capped"));
      expect.soft(ofShort.lines, "the lines of the short").toBeCloseTo(1, 1);
      if (size.width === 375) {
        const whole = await cappedText(twoLines.locator(".line-part-capped"));
        expect.soft(whole.lines, "the lines of two").toBeCloseTo(2, 1);
        expect.soft(whole.hasMore, "whether two lines have more").toBe(false);
      }

      for (const row of [long, short, twoLines]) {
        await expect(row.locator(".line-part")).toHaveText([
          /^(Compare|Count|Run) /,
          /^this step for\s6\smin$/,
          /^running for\s20\smin$/,
          "opus",
        ]);
        await expect(row).toHaveAccessibleName(
          /this step for\s6\smin, running for\s20\smin, opus/,
        );
        const { words, phrases } = await linePlaces(row);
        const [step] = phrases;
        expect
          .soft(step!.top, "the step's time begins below the words")
          .toBeGreaterThanOrEqual(words.bottom - 0.5);
        expect
          .soft(step!.left, "the step's time is at the words' left edge")
          .toBeCloseTo(words.left, 0);
        expect
          .soft(
            new Set(phrases.map((phrase) => phrase.top)).size,
            "the lines below the words",
          )
          .toBe(2);
        for (const [index, phrase] of phrases.entries()) {
          expect.soft(phrase.lines, "the lines of a phrase").toBe(1);
          expect
            .soft(phrase.outside, "a phrase reaches out of the line")
            .toBeLessThanOrEqual(0.5);
          const part = row.locator(".line-part").nth(index + 1);
          const { cutOff } = await inkOf(part, row);
          expect.soft(cutOff, "a phrase is cut off").toBeLessThanOrEqual(0.5);
        }
        await expectOnlyArrowAtEnd(row);
        const title = await rectangleOf(row.locator(".grouped-title"));
        const line = await rectangleOf(row.locator(".line-parts"));
        const number = await rectangleOf(row.locator(".grouped-row-number"));
        expect
          .soft(number.width + title.width, "the number's column and the title")
          .toBeCloseTo(room, 1);
        expect.soft(title.width, "the title's width").toBeGreaterThan(175);
        const mark = await rectangleOf(row.locator(".grouped-mark"));
        expect.soft(mark.left, "the row's start").toBeCloseTo(tasksStart, 0);
        expect
          .soft(title.left, "the title is further in than the phase's")
          .toBeGreaterThan(phaseTitle.left + 4);
        const separatorStart = await row.evaluate((element) => {
          const item = element.closest("li")!;
          const { left } = getComputedStyle(item, "::before");
          return item.getBoundingClientRect().left + parseFloat(left);
        });
        expect
          .soft(separatorStart, "the line above begins where the title does")
          .toBeCloseTo(title.left, 0);
        expect
          .soft(line.top, "the line is under the title")
          .toBeGreaterThanOrEqual(title.bottom - 1);
      }
    });
});

test("from a tablet's width on, the step's time, the task's time and the model stand on one line below the words where it has room for them", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "the windows are wider than a phone's");
  const { sid } = await sessions.add({
    initiative: {
      name: NAME,
      phases: [{ title: "Card index", status: "in_progress" }],
    },
  });
  await openCallPlan(page, sid);

  /* The plan's column of a desktop is narrower than a tablet's page: in a wide font the three
     phrases are wider than it, and then they wrap between them. */
  const lineWidth = async () =>
    (await rectangleOf(stepRow(page, 1, 1).locator(".line-parts"))).width;
  let tabletWidth = 0;
  for (const { isTablet, ...size } of [
    { width: 744, height: 1133, isTablet: true },
    { width: 1400, height: 900, isTablet: false },
  ])
    await test.step(`in a window of ${size.width} px`, async () => {
      await page.setViewportSize(size);
      if (isTablet) tabletWidth = await lineWidth();
      else await expect.poll(lineWidth).toBeLessThan(tabletWidth);
      for (const task of [1, 2, 3]) {
        const { words, phrases, hasRoom } = await linePlaces(
          stepRow(page, 1, task),
        );
        expect(phrases).toHaveLength(3);
        if (isTablet) expect(hasRoom).toBe(true);
        expect(new Set(phrases.map((phrase) => phrase.top)).size).toBe(
          hasRoom ? 1 : 2,
        );
        expect(phrases.map((phrase) => phrase.lines)).toEqual([1, 1, 1]);
        expect(phrases[0]!.top).toBeGreaterThanOrEqual(words.bottom - 0.5);
        expect(phrases[0]!.left).toBeCloseTo(words.left, 0);
      }
    });
});

test("the chevron's choice outlasts a reload, and the plan says that it loads, that it failed or that it is empty", async ({
  page,
  board,
  sessions,
}) => {
  const { sid } = await sessions.add({
    initiative: {
      name: NAME,
      phases: [
        {
          title: "Card index",
          status: "in_progress",
          tasks: [{ id: 1, title: "Scan", status: "pending" }],
        },
        {
          title: "Loan history",
          status: "pending",
          tasks: [{ id: 1, title: "Import", status: "pending" }],
        },
      ],
    },
  });
  await page.clock.install();
  const release = await hold(page, PLAN_REQUEST);
  await page.goto(`/#${sid}/initiative`);
  await expect(section(page)).toContainText("Loading the plan");
  /* The server has counted the groups before the plan is there. */
  const figures = ["Waiting for you 0", "In work 1", "To come 1"];
  await expect(section(page)).toContainText("0 of 2 completed");
  await expect(figuresOf(page)).toHaveText(figures);
  release();

  await expect(stepRow(page, 1, 1)).toBeVisible();
  await expect(stepRow(page, 2, 1)).toHaveCount(0);
  await expect(figuresOf(page)).toHaveText(figures);
  await expect(headingsOf(page)).toHaveText(["In work 1", "To come 1"]);
  await expect(section(page).locator(".plan-warning")).toHaveCount(0);
  const [zero, one] = await section(page).locator(".plan-figures > li").all();
  const secondary = await colourOf(zero!.locator(".plan-figure-label"));
  expect(await colourOf(zero!.locator(".plan-figure"))).toBe(secondary);
  expect(await colourOf(one!.locator(".plan-figure"))).not.toBe(secondary);
  expect(await isAmber(zero!)).toBe(false);
  await expect(unfoldOf(page, 2)).toHaveAttribute("aria-expanded", "false");
  /* The chevron is a button of its own, which the keyboard reaches and presses. */
  await unfoldOf(page, 2).focus();
  await page.keyboard.press("Enter");
  await expect(stepRow(page, 2, 1)).toBeVisible();
  await expect(unfoldOf(page, 2)).toBeFocused();
  await unfoldOf(page, 1).click();
  await expect(stepRow(page, 1, 1)).toHaveCount(0);
  await expect(openedSheet(page)).toBeHidden();

  await page.reload();
  await expect(stepRow(page, 2, 1)).toBeVisible();
  await expect(stepRow(page, 1, 1)).toHaveCount(0);

  /* A browser may hold a fold of the whole plan, which has none. */
  await page.evaluate(
    (name) =>
      localStorage.setItem(
        "agent-board.initiative-folds",
        JSON.stringify([[name, { section: false, "phase/2": true }]]),
      ),
    NAME,
  );
  await page.reload();
  await expect(stepRow(page, 1)).toBeVisible();
  await expect(stepRow(page, 2, 1)).toBeVisible();

  await page.unroute(PLAN_REQUEST);
  await page.route(PLAN_REQUEST, (route) => route.fulfill({ status: 500 }));
  await page.reload();
  await expect(section(page)).toContainText("The plan could not be loaded: ");
  await expect(section(page).locator("[data-step]")).toHaveCount(0);

  await page.unroute(PLAN_REQUEST);
  board.changeInitiative(sid, { name: NAME, phases: [] });
  await expect(async () => {
    await poll(page);
    await expect(section(page)).toContainText("No phases in the plan", {
      timeout: 1000,
    });
  }).toPass({ timeout: 15000 });
});

const sortedShelves = [{ id: 1, title: "Sort", status: "pending" }];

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
      ...state,
      ...(id === 24 ? { tasks: sortedShelves } : {}),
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

/** The rows in sight below `row`, with their elements and places. */
async function rowsBelow(page: Page, project: string, row: Locator) {
  const { bottom } = await rectangleOf(row);
  const end = await endOfLists(page, project);
  const rows = [];
  for (const locator of await section(page).locator("[data-step]").all()) {
    const element = (await locator.elementHandle())!;
    const box = await element.evaluate((item: Element) => {
      const { top, bottom } = item.getBoundingClientRect();
      return { top, bottom, name: item.getAttribute("data-step")! };
    });
    if (box.top >= bottom - 1 && box.bottom <= end)
      rows.push({ element, name: box.name, top: box.top });
  }
  return rows;
}

/* `arrived` waits only briefly: the server reads a plan at most every two seconds, so the page may
   have to ask again. */
const CHANGES = [
  {
    change: "starts and moves up",
    read: 24,
    to: {
      status: "in_progress",
      startedAt: minutesAgo(12.2),
      tasks: sortedShelves,
    },
    async arrived(page: Page) {
      await expect(
        page.locator("#initiative-work [data-step]").nth(14),
      ).toContainText("Shelf 24", { timeout: 500 });
    },
  },
  {
    change: "is completed and leaves for the folded end",
    read: 10,
    to: {
      status: "completed",
      startedAt: minutesAgo(302),
      completedAt: minutesAgo(12.2),
    },
    async arrived(page: Page) {
      await expect(page.locator("#initiative-completed")).toContainText(
        "Completed 2",
        { timeout: 500 },
      );
      await expect(stepRow(page, 10)).toHaveCount(0, { timeout: 500 });
    },
  },
];

test("rows stay in place while a phase's tasks are unfolded and folded and while the phase being read changes, with and without the browser's scroll anchoring", async ({
  page: anchoringPage,
  openPage,
  board,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({ initiative: longPlan() });
  const plainPage = await openPage(project.use);
  for (const page of [anchoringPage, plainPage]) {
    await page.clock.install();
    await openPlan(page, sid);
  }
  await plainPage.addStyleTag({ content: "* { overflow-anchor: none }" });
  const views = [
    { page: anchoringPage, anchoring: "with scroll anchoring" },
    { page: plainPage, anchoring: "without scroll anchoring" },
  ];

  for (const { page, anchoring } of views)
    await test.step(`a phase's tasks are unfolded and folded, ${anchoring}`, async () => {
      const row = stepRow(page, 24);
      await scrollRowTo(listsScroller(page, project.name), row, 300);
      const above = stepRow(page, 23);
      const places = async () => [
        (await rectangleOf(above)).top,
        (await rectangleOf(row)).top,
      ];
      const before = await places();
      const element = await row.elementHandle();
      for (const count of [1, 0]) {
        await unfoldOf(page, 24).click();
        await expect(stepRow(page, 24, 1)).toHaveCount(count);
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
      const seen = [];
      for (const { page, anchoring } of views) {
        const row = stepRow(page, read);
        /* Just under the edge, so that it is the first row in sight. */
        const edge = await topOfLists(page, project.name);
        await scrollRowTo(listsScroller(page, project.name), row, edge - 4);
        const others = await rowsBelow(page, project.name, row);
        expect(
          others.length,
          `rows in sight below, ${anchoring}`,
        ).toBeGreaterThan(3);
        seen.push({ page, anchoring, others });
      }

      changes[read] = to;
      board.changeInitiative(sid, longPlan(changes));

      for (const { page, anchoring, others } of seen) {
        await expect(async () => {
          await poll(page);
          await arrived(page);
        }).toPass({ timeout: 15000 });

        for (const { element, name, top } of others) {
          const now = await element.evaluate((item: Element) => ({
            top: item.getBoundingClientRect().top,
            connected: item.isConnected,
          }));
          expect(now.connected, `${name} keeps its element, ${anchoring}`).toBe(
            true,
          );
          expect(
            Math.abs(now.top - top),
            `how far ${name} moved, ${anchoring}`,
          ).toBeLessThanOrEqual(1);
        }
      }
    });
});

/** How long a control says that it has copied. */
const COPIED_MS = 2000;
const TASK_LINE = `Phase 86, Task 21: Scan the drawers (initiative ${NAME})`;
const PHASE_LINE = `Phase 86: Card index (initiative ${NAME})`;

const referenceName = (step: "task" | "phase") =>
  `Copy a reference to this ${step}, to name it to its session`;

const referenceControl = (page: Page) =>
  openedSheet(page).locator(".sheet-head > .idc");

/** Opens a task's sheet and waits for its block "Activity", which the host tells only after the
 * sheet is open. A phone's sheet is as high as what it holds, so its head moves up when the block
 * arrives. */
async function openTask(page: Page, row: Locator): Promise<void> {
  await openStep(page, row);
  await expect(
    openedSheet(page).getByRole("heading", { name: "Activity" }),
  ).toBeVisible();
}

/** A session whose plan has a phase `phase` in progress with a task `task`, and `others` further
 * phases. */
async function addNumberedPlan(
  sessions: TestSessions,
  {
    phase = 86 as number | string,
    task = 21 as number | string,
    description = "",
    others = 0,
  } = {},
): Promise<string> {
  const { sid } = await sessions.add({
    initiative: {
      name: NAME,
      phases: [
        {
          id: phase,
          title: "Card index",
          status: "in_progress",
          tasks: [
            {
              id: task,
              title: "Scan the drawers",
              status: "in_progress",
              description,
            },
          ],
        },
        ...Array.from({ length: others }, (_, index) => ({
          title: `Shelf ${index + 1}`,
          status: "pending",
        })),
      ],
    },
  });
  return sid;
}

test("the head of a task and of a phase has one control, which copies a reference to it", async ({
  page,
  isMobile,
  sessions,
}) => {
  const copied = await standInForClipboard(page);
  const sid = await addNumberedPlan(sessions);
  await page.clock.install();
  await openPlan(page, sid);
  const steps = [
    { of: "task", task: 21, short: "P86 T21", line: TASK_LINE },
    { of: "phase", task: undefined, short: "P86", line: PHASE_LINE },
  ] as const;
  const lines: string[] = [];

  for (const { of, task, short, line } of steps)
    await test.step(`of a ${of}`, async () => {
      await openStep(page, stepRow(page, 86, task));
      const sheet = openedSheet(page);
      const control = referenceControl(page);
      const close = sheet.getByRole("button", { name: "Close", exact: true });
      await expect(sheet.locator(".pane-body")).toBeFocused();
      await expect(control).toHaveText(short);
      await expect(control).toHaveAccessibleName(referenceName(of));
      await expect(control).toHaveAttribute("title", referenceName(of));
      await expect(sheet.locator(".sheet-id")).toHaveCount(0);
      await page.keyboard.press("Shift+Tab");
      await expect(close).toBeFocused();
      await page.keyboard.press("Shift+Tab");
      await expect(control).toBeFocused();
      await expect(control).toHaveCSS("outline-style", "solid");
      await expect(control).toHaveCSS("outline-width", "2px");
      if (isMobile)
        expect((await rectangleOf(control)).height).toBeGreaterThanOrEqual(44);
      await sheet.locator(".pane-body").focus();
      await expect(control).toHaveCSS("outline-style", "none");

      await control.click();
      await expect(control).toHaveText("Copied");
      await expect(control).toHaveAccessibleName("Copied");
      await expect(control).toHaveAttribute("title", referenceName(of));
      lines.push(line);
      expect(await copied()).toEqual(lines);
      await expect(sheet).toBeVisible();
      await expect(control).toBeFocused();

      await page.clock.runFor(COPIED_MS);
      await expect(control).toHaveText(short);
      await expect(control).toHaveAccessibleName(referenceName(of));

      await page.keyboard.press("Enter");
      await expect(control).toHaveText("Copied");
      lines.push(line);
      expect(await copied()).toEqual(lines);

      /* What one step's control says is gone with its sheet. */
      await closeSheet(page);
      await openStep(page, stepRow(page, 86, task));
      await expect(control).toHaveText(short);
      await closeSheet(page);
    });
});

test("over plain HTTP the reference is copied, and a refused copy is said until one succeeds", async ({
  page,
  sessions,
}) => {
  const command = await standInForCopyCommand(page);
  const sid = await addNumberedPlan(sessions);
  await page.clock.install();
  await openPlan(page, sid);
  await openStep(page, stepRow(page, 86, 21));
  const sheet = openedSheet(page);
  const control = referenceControl(page);

  await control.click();
  await expect(control).toHaveText("Copied");
  expect(await command.copied()).toEqual([TASK_LINE]);
  await expect(control).toBeFocused();
  await expect(page.locator("textarea.clipboard-buffer")).toHaveCount(0);

  await command.refuse(true);
  await control.click();
  await expect(control).toHaveText("Not copied");
  await expect(control).toHaveAccessibleName("Not copied");
  await expect(control).toHaveAttribute("title", referenceName("task"));
  await expect(sheet.getByRole("alert")).toHaveText(
    "The reference could not be copied to the clipboard.",
  );
  await expect(control).toBeFocused();
  await page.clock.runFor(COPIED_MS);
  await expect(control).toHaveText("Not copied");

  await command.refuse(false);
  await control.click();
  await expect(control).toHaveText("Copied");
  await expect(sheet.getByRole("alert")).toHaveCount(0);
  expect(await command.copied()).toEqual([TASK_LINE, TASK_LINE]);
});

for (const [way, standIn] of [
  [
    "with the clipboard API",
    async (page: Page) => void (await standInForClipboard(page)),
  ],
  [
    "over plain HTTP",
    async (page: Page) => void (await standInForCopyCommand(page)),
  ],
] as const)
  test(`copying a reference ${way} scrolls neither the sheet nor the page behind it`, async ({
    page,
    isMobile,
    sessions,
  }, { project }) => {
    test.skip(
      !isMobile,
      "a phone's sheet and lists are what a copy could move",
    );
    await standIn(page);
    const sid = await addNumberedPlan(sessions, {
      description: "Every card is scanned.\n\n".repeat(60),
      others: 30,
    });
    await page.setViewportSize({ width: 375, height: 667 });
    await openPlan(page, sid);
    const lists = listsScroller(page, project.name);
    await lists.evaluate((element) =>
      element.scrollBy({ top: 60, behavior: "instant" }),
    );
    await openStep(page, stepRow(page, 4));
    await closeSheet(page);
    await openStep(page, stepRow(page, 86, 21));
    const body = openedSheet(page).locator(".pane-body");
    await body.evaluate((element) =>
      element.scrollTo({ top: 200, behavior: "instant" }),
    );
    const places = async () => [
      (await scrollOf(lists)).top,
      (await scrollOf(body)).top,
    ];
    const before = await places();
    for (const top of before) expect(top).toBeGreaterThan(0);

    const control = referenceControl(page);
    await control.click();
    await expect(control).toHaveText("Copied");
    await expect(openedSheet(page)).toBeVisible();
    await expect(control).toBeFocused();
    expect(await places()).toEqual(before);
  });

const PHONE_SIZES = [
  { width: 375, height: 667 },
  { width: 320, height: 568 },
];

/** Runs `check` at each size of a phone, in the page's own font and then in a wide one. */
async function atEachPhoneSize(
  page: Page,
  check: () => Promise<void>,
): Promise<void> {
  for (const font of ["the page's", "a wide"]) {
    if (font === "a wide") await useWideFont(page);
    for (const size of PHONE_SIZES)
      await test.step(`at ${size.width} px in ${font} font`, async () => {
        await page.setViewportSize(size);
        await check();
      });
  }
}

const LONG_IDS = {
  phase: "card-index-of-the-reading-room-and-of-the-cellar",
  task: "scan-every-drawer-of-the-east-wing-before-the-winter",
};

test("on a phone the head of a task and of a phase with long ids is one row, in which the short form is cut", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "the head is narrow on a phone");
  const { phase, task } = LONG_IDS;
  const sid = await addNumberedPlan(sessions, LONG_IDS);
  await openPlan(page, sid);

  await atEachPhoneSize(page, async () => {
    for (const row of [stepRow(page, phase, task), stepRow(page, phase)]) {
      await openStep(page, row);
      await expectHeadInOneRow(openedSheet(page));
      await closeSheet(page);
    }
  });
});

test("on a phone the short form and what the control says after a press are whole, in a head that keeps its height", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "the head is narrow on a phone");
  const command = await standInForCopyCommand(page);
  const sid = await addNumberedPlan(sessions);
  await openPlan(page, sid);

  await atEachPhoneSize(page, async () => {
    await openStep(page, stepRow(page, 86, 21));
    const head = openedSheet(page).locator(".pane-head");
    const control = referenceControl(page);
    const { height } = await rectangleOf(head);
    const expectWhole = async (words: string) => {
      await expect(control).toHaveText(words);
      for (const part of [
        head.locator(".sheet-kind"),
        control.locator(".icon"),
        head.getByRole("button", { name: "Close", exact: true }),
      ])
        await expect(part).toBeInViewport({ ratio: 1 });
      const text = await scrollOf(control.locator(".idc-text"));
      expect(text.width, `${words} is whole`).toBeLessThanOrEqual(
        text.visibleWidth,
      );
      expect((await rectangleOf(head)).height, `with ${words}`).toBe(height);
    };

    await expectWhole("P86 T21");
    await command.refuse(true);
    await control.click();
    await expectWhole("Not copied");
    await command.refuse(false);
    await control.click();
    await expectWhole("Copied");
    await closeSheet(page);
  });
});

/** How wide the first space of a control's words is drawn, and one character of the word before. */
const spaceOf = (control: Locator) =>
  control.locator(".idc-text").evaluate((element) => {
    const words = element.firstChild as Text;
    const space = words.data.indexOf(" ");
    const boxOf = (start: number, end: number) => {
      const range = document.createRange();
      range.setStart(words, start);
      range.setEnd(words, end);
      return range.getBoundingClientRect();
    };
    const before = boxOf(0, space);
    return {
      gap: boxOf(space + 1, words.length).left - before.right,
      character: before.width / space,
    };
  });

for (const { phase, task } of [
  { phase: 86, task: 21 },
  { phase: 153, task: 12 },
])
  test(`on a phone "P${phase} T${task}" is drawn as one word, with a narrow space between its parts`, async ({
    page,
    isMobile,
    sessions,
  }) => {
    test.skip(!isMobile, "the head is narrow on a phone");
    const command = await standInForCopyCommand(page);
    const sid = await addNumberedPlan(sessions, { phase, task });
    await openPlan(page, sid);
    const short = `P${phase} T${task}`;

    await atEachPhoneSize(page, async () => {
      await openTask(page, stepRow(page, phase, task));
      const head = openedSheet(page).locator(".pane-head");
      const control = referenceControl(page);
      const close = head.getByRole("button", { name: "Close", exact: true });
      expect(await control.textContent()).toBe(short);
      await expect(control).toHaveAccessibleName(referenceName("task"));

      const { gap, character } = await spaceOf(control);
      expect(gap, "the parts are apart").toBeGreaterThan(1);
      expect(gap, "the parts read as one").toBeLessThan(character / 2);
      const text = await scrollOf(control.locator(".idc-text"));
      expect(text.width, `${short} is whole`).toBeLessThanOrEqual(
        text.visibleWidth,
      );

      const kindBox = await rectangleOf(head.locator(".sheet-kind"));
      const controlBox = await rectangleOf(control);
      const closeBox = await rectangleOf(close);
      expect(kindBox.right).toBeLessThanOrEqual(controlBox.left + 0.5);
      expect(controlBox.right).toBeLessThanOrEqual(closeBox.left + 0.5);
      for (const box of [kindBox, controlBox]) {
        expect(box.top).toBeLessThan(closeBox.bottom);
        expect(box.bottom).toBeGreaterThan(closeBox.top);
      }

      await command.refuse(true);
      await control.click();
      await expect(control).toHaveText("Not copied");
      const refused = await spaceOf(control);
      expect(refused.gap, "two words").toBeGreaterThanOrEqual(
        refused.character - 0.5,
      );
      await closeSheet(page);
    });
  });

/** Presses the control in the sheet of each of `steps`, with a refused copy and with one that
 * succeeds, and holds that it is never narrower than at rest and that nothing beside it moves. */
async function expectControlKeepsItsPlace(
  page: Page,
  command: Awaited<ReturnType<typeof standInForCopyCommand>>,
  steps: { of: "task" | "phase"; row: Locator }[],
): Promise<void> {
  for (const { of, row } of steps) {
    await (of === "task" ? openTask : openStep)(page, row);
    const head = openedSheet(page).locator(".pane-head");
    const control = referenceControl(page);
    const close = head.getByRole("button", { name: "Close", exact: true });
    const places = async () => ({
      control: await rectangleOf(control),
      close: await rectangleOf(close),
      headHeight: (await rectangleOf(head)).height,
    });
    const short = (await control.textContent())!;
    const rest = await places();

    for (const { refused, words } of [
      { refused: true, words: "Not copied" },
      { refused: false, words: "Copied" },
    ]) {
      await command.refuse(refused);
      await control.click();
      await expect(control).toHaveText(words);
      const now = await places();
      expect(
        now.control.width,
        `"${words}" is as wide as "${short}" or wider`,
      ).toBeGreaterThanOrEqual(rest.control.width - 0.5);
      for (const [what, moved] of [
        ["the control's right edge", now.control.right - rest.control.right],
        [`"Close" sideways`, now.close.left - rest.close.left],
        [`"Close" up or down`, now.close.top - rest.close.top],
        ["the head's height", now.headHeight - rest.headHeight],
      ] as const)
        expect(Math.abs(moved), `${what}, with "${words}"`).toBeLessThanOrEqual(
          0.5,
        );
    }

    await page.clock.runFor(COPIED_MS);
    await expect(control).toHaveText(short);
    expect(await places()).toEqual(rest);
    await closeSheet(page);
  }
}

test("the control is never narrower after a press than before it, and stays in its place", async ({
  page,
  sessions,
}) => {
  const command = await standInForCopyCommand(page);
  const sid = await addNumberedPlan(sessions);
  await page.clock.install();
  await openPlan(page, sid);

  await expectControlKeepsItsPlace(page, command, [
    { of: "task", row: stepRow(page, 86, 21) },
    { of: "phase", row: stepRow(page, 86) },
  ]);
});

test("on a phone a control whose short form is cut is never narrower after a press, and stays in its place", async ({
  page,
  isMobile,
  sessions,
}) => {
  test.skip(!isMobile, "the head is narrow on a phone");
  const { phase, task } = LONG_IDS;
  const command = await standInForCopyCommand(page);
  const sid = await addNumberedPlan(sessions, LONG_IDS);
  await page.clock.install();
  await openPlan(page, sid);

  await atEachPhoneSize(page, () =>
    expectControlKeepsItsPlace(page, command, [
      { of: "task", row: stepRow(page, phase, task) },
      { of: "phase", row: stepRow(page, phase) },
    ]),
  );
});

/** A phase in progress as the server sends it, with `done` of `total` tasks done. */
const underWay = (
  id: string,
  done: number,
  total: number,
  more: object = {},
) => ({
  id,
  title: `Shelf ${id}`,
  status: "in_progress",
  waitsFor: [],
  startedAt: minutesAgo(125),
  says: { text: "working", mark: "running", short: "" },
  tasks: tasksDone(done, total),
  ...more,
});

const BAR_PHASES = [
  underWay("1", 3, 7, { title: LONG_TITLE }),
  underWay("2", 1, 2, {
    says: { text: "waits for you", mark: "waiting", short: LONG_WAIT },
  }),
  underWay("3", 9, 16),
  underWay("4", 1, 200),
  underWay("5", 199, 200, {
    says: { text: LEFT_ALONE, mark: "warn", short: LONG_WAIT },
  }),
  underWay("6", 200, 200),
  underWay("7", 0, 0, {
    says: {
      text: "not split into tasks yet",
      mark: "running",
      short: "not split into tasks yet",
    },
  }),
  {
    id: "8",
    title: "Reminders",
    status: "completed",
    waitsFor: [],
    says: { text: "CI failed", mark: "warn" },
    tasks: tasksDone(2, 2),
  },
  {
    id: "9",
    title: "Fines",
    status: "pending",
    waitsFor: ["1"],
    says: { text: "not started", mark: "open" },
    tasks: tasksDone(0, 4),
  },
];

async function openBarPlan(page: Page, sid: string): Promise<void> {
  await page.route(PLAN_REQUEST, async (route) => {
    const response = await route.fetch();
    const sent = await response.json();
    await route.fulfill({ response, json: { ...sent, phases: BAR_PHASES } });
  });
  await openPlan(page, sid);
}

const barOf = (page: Page, phase: number) =>
  stepRow(page, phase).locator(".meter");

/** How much taller a row of a phase in progress is for its bar, in px. */
const BAR_GROWTH = 8;

/** How far a bar ends before the column of text does, in px. */
const BAR_CLEARANCE = 4;

/** Every row in progress has a bar and no other row has one. A bar lies between its row's title and
 * line, from where the titles begin to just before where the column of text ends, the same on every
 * row, and the lines begin where those of rows without a bar do. */
async function expectBarsAlike(page: Page): Promise<void> {
  expect(
    await section(page)
      .locator("[data-step]:has(.meter)")
      .evaluateAll((rows) =>
        rows
          .map((row) => row.getAttribute("data-step")!.split("/phase/")[1])
          .sort(),
      ),
  ).toEqual(["1", "2", "3", "4", "5", "6", "7"]);

  const rows = [1, 2, 3, 4, 5, 6, 7, 8, 9].map((phase) => stepRow(page, phase));
  await expectTitlesAligned(rows);
  expectOnePlace(
    await Promise.all(
      rows.map(
        async (row) =>
          (await rectangleOf(row.locator(".grouped-line-words > :first-child")))
            .left,
      ),
    ),
    "the starts of the lines, with and without a bar",
  );

  const places = [];
  for (const row of rows.slice(0, 7))
    places.push(
      await row.evaluate((button) => {
        const rectangleOf = (part: string) =>
          button.querySelector(part)!.getBoundingClientRect();
        const bar = button.querySelector<HTMLElement>(".meter")!;
        const { left, right, width, top, bottom, height } =
          bar.getBoundingClientRect();
        const words = document.createRange();
        words.selectNodeContents(button.querySelector(".grouped-title")!);
        const withBar = button.getBoundingClientRect().height;
        bar.style.display = "none";
        const withoutBar = button.getBoundingClientRect().height;
        bar.style.display = "";
        return {
          left,
          right,
          width,
          height,
          fromTitle: left - words.getBoundingClientRect().left,
          fromColumnEnd: rectangleOf(".grouped-text").right - right,
          belowTitle: top - rectangleOf(".grouped-title").bottom,
          aboveLine: rectangleOf(".grouped-line").top - bottom,
          growth: withBar - withoutBar,
        };
      }),
    );
  expectOnePlace(
    places.map(({ left }) => left),
    "the left edges of the bars",
  );
  expectOnePlace(
    places.map(({ right }) => right),
    "the right ends of the bars",
  );
  for (const place of places) {
    expect(place.fromTitle, "from the title's left edge").toBeCloseTo(0, 0);
    expect(place.fromColumnEnd, "from the column's end").toBeCloseTo(
      BAR_CLEARANCE,
      0,
    );
    expect(place.belowTitle, "between the title and a bar").toBeGreaterThan(0);
    expect(place.aboveLine, "between a bar and the line").toBeGreaterThan(0);
    expect(place.height, "the height of a bar").toBeCloseTo(4, 1);
    expect(place.growth, "what a row grows by").toBeCloseTo(BAR_GROWTH, 1);
  }
}

/** A bar as drawn: each of its pixels named by the colour of the bar that it is nearest to, how many
 * px of its middle line are filled, and what stands in the column through its middle. */
async function drawnBar(bar: Locator) {
  const png = await bar.screenshot({ scale: "css", animations: "disabled" });
  return bar.evaluate(async (_, png) => {
    const bytes = Uint8Array.from(atob(png), (byte) => byte.charCodeAt(0));
    const image = await createImageBitmap(new Blob([bytes]));
    const context = new OffscreenCanvas(image.width, image.height).getContext(
      "2d",
    )!;
    context.drawImage(image, 0, 0);
    const probe = document.body.appendChild(document.createElement("i"));
    const colours = Object.entries({
      fill: "--mark-good",
      ground: "--figure-ground",
      edge: "--figure-edge",
    }).map(([part, name]) => {
      probe.style.color = `var(${name})`;
      const colour = getComputedStyle(probe).color.match(/\d+/g)!.map(Number);
      return { part, colour };
    });
    probe.remove();
    const partAt = (x: number, y: number) => {
      const pixel = context.getImageData(x, y, 1, 1).data;
      const from = (colour: number[]) =>
        colour.reduce(
          (sum, value, channel) => sum + Math.abs(pixel[channel] - value),
          0,
        );
      return colours.sort((a, b) => from(a.colour) - from(b.colour))[0].part;
    };
    const filled = Array.from({ length: image.width }, (_, x) =>
      partAt(x, Math.floor(image.height / 2)),
    ).filter((part) => part === "fill").length;
    const column = Array.from({ length: image.height }, (_, y) =>
      partAt(Math.floor(image.width / 2), y),
    );
    return { filled, width: image.width, column };
  }, png.toString("base64"));
}

/** How far a bar ends inside the row's tint, which fills the row, and inside the outline of the row
 * when it is selected. */
async function barClearance(page: Page, phase: number) {
  const row = stepRow(page, phase);
  await row.evaluate((button) =>
    (button as HTMLElement).focus({ focusVisible: true }),
  );
  return row.evaluate((button) => {
    const { right } = button.getBoundingClientRect();
    const bar = button.querySelector(".meter")!.getBoundingClientRect();
    const { outlineStyle, outlineOffset } = getComputedStyle(button);
    return {
      outlineStyle,
      tint: right - bar.right,
      /* The offset is negative: the inner edge of the outline is that far inside the row. */
      outline: right + parseFloat(outlineOffset) - bar.right,
    };
  });
}

test("every phase in progress has a bar of its done tasks, all bars under each other and clear of a row's outline and tint", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    initiative: {
      name: NAME,
      phases: [{ title: "Card index", status: "in_progress" }],
    },
  });
  if (project.name === "phone")
    await page.setViewportSize({ width: 375, height: 667 });
  await openBarPlan(page, sid);
  await expect(barOf(page, 7)).toBeVisible();

  expect(await phasesIn(page, "waiting")).toEqual([2]);
  expect(await phasesIn(page, "work")).toEqual([8, 6, 5, 3, 1, 4, 7]);
  expect(await phasesIn(page, "next")).toEqual([9]);
  await expect(stepRow(page, 1, 1).locator(".meter")).toHaveCount(0);
  await expect(stepRow(page, 9).locator(".line-part").first()).toHaveText(
    "0 of 4 tasks",
  );
  await expectBarsAlike(page);

  const drawn = [];
  for (const phase of [7, 4, 5, 6])
    drawn.push(await drawnBar(barOf(page, phase)));
  const [none, one, allButOne, all] = drawn;
  expect(none!.filled, "nothing done").toBe(0);
  expect(one!.filled, "one of 200 done").toBeGreaterThanOrEqual(2);
  expect(one!.filled, "one of 200 done").toBeLessThanOrEqual(3);
  expect(allButOne!.filled, "199 of 200 done").toBeLessThanOrEqual(
    allButOne!.width - 2,
  );
  expect(all!.filled, "all done").toBeGreaterThanOrEqual(all!.width - 1);
  expect(none!.column, "an unfilled part").toEqual([
    "edge",
    "ground",
    "ground",
    "edge",
  ]);
  expect(all!.column, "a filled part").toEqual([
    "fill",
    "fill",
    "fill",
    "fill",
  ]);

  /* The bar is for the eye alone: the row's text says the count, once. */
  const row = stepRow(page, 1);
  await expect(barOf(page, 1)).toHaveAttribute("aria-hidden", "true");
  await expect(section(page).getByRole("progressbar")).toHaveCount(0);
  await expect(row).toHaveAccessibleName(/3 of 7 tasks done/);
  expect((await row.ariaSnapshot()).match(/3 of 7/g)).toHaveLength(1);

  for (const phase of [1, 2, 3, 4, 5, 6, 7]) {
    const { outlineStyle, outline, tint } = await barClearance(page, phase);
    expect(outlineStyle, "a selected row has an outline").toBe("solid");
    expect(outline, "inside the outline").toBeGreaterThanOrEqual(2);
    expect(tint, "inside the hover tint").toBeGreaterThanOrEqual(2);
  }

  for (const phase of [1, 7]) {
    await stepRow(page, phase).hover();
    const { edge, ground } = await barOf(page, phase).evaluate((bar) => {
      const probe = bar.appendChild(document.createElement("i"));
      probe.style.color = "var(--figure-edge)";
      const edge = getComputedStyle(probe).color;
      probe.remove();
      return {
        edge,
        ground: getComputedStyle(bar.closest("button")!).backgroundColor,
      };
    });
    expect((await drawnBar(barOf(page, phase))).column.at(-1)).toBe("edge");
    expect(edge, "the edge of a hovered row's bar").not.toBe(ground);
  }
  await expectNoSidewaysScrolling(page);

  if (project.name === "phone") {
    await useWideFont(page);
    await expectBarsAlike(page);
    await expectRowsWhole(page);
    await expectNoSidewaysScrolling(page);
  }
});

test("a phase that a finished task moves up leaves the rows it does not pass where they were, and no redraw moves a row", async ({
  page,
  board,
  sessions,
}, { project }) => {
  /* A task in progress, so that the phase's line says how long it has been worked on. */
  const drawers = (done: number) => ({
    status: "in_progress",
    startedAt: minutesAgo(12.2),
    tasks: tasksDone(done, 4).map((task, index) =>
      index === done ? { ...task, status: "in_progress" } : task,
    ),
  });
  const { sid } = await sessions.add({
    initiative: longPlan({ 4: drawers(1), 12: drawers(0) }),
  });
  await page.clock.install();
  await openPlan(page, sid);
  await page.addStyleTag({ content: "* { overflow-anchor: none }" });
  expect((await phasesIn(page, "work")).slice(0, 4)).toEqual([4, 2, 3, 5]);

  const read = stepRow(page, 6);
  const edge = await topOfLists(page, project.name);
  await scrollRowTo(listsScroller(page, project.name), read, edge - 4);
  const seen = await rowsBelow(page, project.name, read);
  const phaseOf = (name: string) => Number(name.split("/phase/")[1]);
  /* The rows the moving phase does not pass: those behind its old place close up. */
  const between = seen.filter(({ name }) => phaseOf(name) < 12);
  expect(between.length, "rows in sight below").toBeGreaterThan(3);
  const expectInPlace = async (rows: typeof seen) => {
    for (const { element, name, top } of rows) {
      const now = await element.evaluate(
        (item: Element) => item.getBoundingClientRect().top,
      );
      expect(Math.abs(now - top), `how far ${name} moved`).toBeLessThanOrEqual(
        1,
      );
    }
  };

  await page.clock.fastForward("02:00");
  await expect(stepRow(page, 4)).toContainText("working for 14 min");
  await expectInPlace(seen);

  board.changeInitiative(sid, longPlan({ 4: drawers(1), 12: drawers(2) }));
  await expect(async () => {
    await poll(page);
    expect((await phasesIn(page, "work")).slice(0, 4)).toEqual([12, 4, 2, 3]);
  }).toPass({ timeout: 15000 });
  await expectInPlace(between);
});
