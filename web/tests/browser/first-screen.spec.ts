import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { backToList, openPlace } from "./navigation";
import { rowOf, sessionName } from "./overview";
import { isAmber } from "./support/amber";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

const DECISION = {
  kind: "decision",
  title: "How long may a member keep a borrowed book?",
  options: [{ label: "Three weeks" }, { label: "Four weeks" }],
  order: 1,
};

const pullRequest = (number: number, title: string, more = {}) => ({
  kind: "pr",
  title,
  url: `https://github.com/example-library/lending-library/pull/${number}`,
  ...more,
});

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

const header = (page: Page) => page.locator("#session");

/** What says how the session is doing: the bar where it heads the page, else the header. */
const stateOf = (page: Page, project: string) =>
  page.locator(
    project === "desk" ? "#session .state-label .line-parts" : "#bar-label",
  );

/** The elements in the order of the page also stand below one another. */
async function expectBelowOneAnother(parts: Locator): Promise<void> {
  const tops = await parts.evaluateAll((all) =>
    all.map((part) => part.getBoundingClientRect().top),
  );
  expect(tops).toEqual([...tops].sort((one, other) => one - other));
}

test("what is open stands above what is finished, and the initiative in a place of its own", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": DECISION,
      "renewal-pr": pullRequest(41, "Let members renew a loan online"),
      "barcode-supplier": { kind: "waiting", title: "The barcode labels" },
      "fines-pr": pullRequest(38, "Count the fines per day", {
        status: "done",
      }),
      "fine-table": {
        kind: "action",
        title: "Confirm the fines",
        status: "done",
      },
      "night-run": {
        kind: "report",
        title: "The night run",
        body: "All letters went out.",
        status: "done",
      },
    },
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Member records", status: "in_progress" }],
    },
  });
  await page.goto(`/#${sid}`);

  for (const fold of ["read-reports", "finished-items", "finished-prs"])
    await page.locator(`#${fold}-toggle`).click();
  const headings = page.locator(
    "#main-items .grouped-label > span:first-child",
  );
  await expect(headings).toHaveText([
    "Needs you",
    "Pull requests, in merge order",
    "Waiting on others",
    "Read reports",
    "Finished items",
    "Closed pull requests",
  ]);
  await expectBelowOneAnother(headings);

  /* The desk shows the initiative beside the terminal; a phone goes to it. */
  if (isMobile) await openPlace(page, "initiative");
  else await page.goto(`/#${sid}/initiative`);
  await expect(page.locator("#main-initiative")).toContainText(
    "catalogue-migration",
  );
});

test("a session that works and waits says both, with its decision on the first screen", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: { "loan-period": DECISION },
    turn: {
      state: "working",
      minutes: 2,
      description: "Writing the renewal form",
    },
  });
  const decision = rowOf(page, "loan-period");
  await page.goto(`/#${sid}`);

  /* The bar says the state alone; how long it has lasted has no room there. */
  await expect(stateOf(page, project.name)).toHaveText(
    project.name === "desk"
      ? /^Claude is working for\s\d+\smin$/
      : "Claude is working",
  );
  /* The mark beside the state is that of the state alone, unlike the one of the row below. */
  const mark = page.locator(
    project.name === "desk" ? "#session-mark" : "#bar-mark",
  );
  await expect(mark).toHaveClass(/\baccent\b/);
  expect(await isAmber(mark), "the state's mark is amber").toBe(false);
  /* What Claude does at the moment is not said. */
  await expect(header(page)).not.toContainText("Writing the renewal form");
  await expect(header(page).locator(".caption")).toHaveCount(0);
  await expect(page.locator("#items-needs")).toContainText("Needs you");
  await expect(decision).toBeInViewport({ ratio: 1 });

  if (project.name === "phone") {
    const upright = page.viewportSize()!;
    await page.setViewportSize({ width: 844, height: 390 });
    await expect(decision).toBeInViewport({ ratio: 1 });
    await page.setViewportSize(upright);
    await backToList(page);
  }
  const listed = page.locator(`[id="tab-${sid}"]`);
  await expect(listed.locator(".grouped-mark")).toHaveClass(/\bneeds\b/);
  await expect(listed.locator(".line-part")).toHaveText([
    "1 needs you",
    /^Working for\s\d+\smin$/,
  ]);
  await expect(listed.locator(".count")).toHaveText("1");
});

test("the header of a session at your turn has none of Claude's last message, and that of finished work its result", async ({
  page,
  sessions,
}, { project }) => {
  const EXCERPT = "The renewal form is ready to be looked at.";
  const { sid, title } = await sessions.add({
    turn: { state: "stopped", minutes: 4 },
  });
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  replies.change((reply) => changeSession(reply, sid, { excerpt: EXCERPT }));
  await page.goto(`/#${sid}`);

  await expect(sessionName(page, project.name)).toHaveText(title);
  const desk = project.name === "desk";
  await expect(stateOf(page, project.name)).toHaveText(
    desk ? /^Your turn for\s\d+\smin$/ : "Your turn",
  );
  await expect(header(page)).not.toContainText("Updated");
  await expect(header(page).locator(".result-line")).toHaveCount(0);
  await expect(page.locator("body")).not.toContainText(EXCERPT);

  const NOTE = "Members can renew a loan online.";
  replies.change((reply) =>
    changeSession(reply, sid, {
      excerpt: EXCERPT,
      finishedAt: new Date().toISOString(),
      finishedNote: NOTE,
    }),
  );
  await replies.read();
  const state = stateOf(page, project.name);
  if (desk)
    await expect(state.locator(".line-part")).toHaveText([
      "Finished",
      /^finished \d+\smin\sago$/,
    ]);
  else await expect(state).toHaveText("Finished");
  const result = header(page).locator(".result-line");
  await expect(result.locator(".caption")).toHaveText("Result");
  await expect(result.locator(".result")).toHaveText(NOTE);
  await expect(page.locator("body")).not.toContainText(EXCERPT);
});

/* The desk's window leaves the Overview and the Control view 1118 px together. */
for (const { width, split } of [
  { width: 380, split: "0.3399" },
  { width: 466, split: "0.4168" },
])
  test(`the header is as high however long ago its session was updated, in an Overview of ${width} px`, async ({
    page,
    sessions,
  }, { project }) => {
    test.skip(project.name !== "desk", "a phone has no Overview of that width");
    const { sid } = await sessions.add({
      turn: { state: "stopped", minutes: 4 },
    });
    await page.clock.install();
    await page.addInitScript(
      (share) => localStorage.setItem("agent-board.split", share),
      split,
    );
    const replies = await BoardReplies.of(page);
    await page.goto(`/#${sid}`);
    const overview = page.locator("#main-scroll");
    await expect
      .poll(async () => (await rectangleOf(overview)).width)
      .toBe(width);

    const heights: Record<string, number> = {};
    for (const { round, age } of [
      { round: 1, age: 0 },
      { round: 2, age: 59 * MINUTE },
      { round: 3, age: 23 * HOUR },
      { round: 4, age: 120 * DAY },
    ]) {
      const now = await page.evaluate(() => Date.now());
      /* A name of its own tells when the reply is on the page. */
      const name = `Reading room ${round}`;
      replies.change((reply) =>
        changeSession(reply, sid, {
          displayedTitle: name,
          updatedAt: new Date(now - age).toISOString(),
        }),
      );
      await replies.read();
      await expect(sessionName(page, project.name)).toHaveText(name);
      await expect(header(page)).not.toContainText("Updated");
      heights[name] = (await rectangleOf(header(page))).height;
    }
    expect(
      new Set(Object.values(heights)).size,
      `heights by round: ${JSON.stringify(heights)}`,
    ).toBe(1);
  });
