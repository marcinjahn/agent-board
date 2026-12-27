import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { rowOf } from "./decisions-view";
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

const header = (page: Page) => page.locator("#session");

/** The elements in the order of the page also stand below one another. */
async function expectBelowOneAnother(parts: Locator): Promise<void> {
  const tops = await parts.evaluateAll((all) =>
    all.map((part) => part.getBoundingClientRect().top),
  );
  expect(tops).toEqual([...tops].sort((one, other) => one - other));
}

test("what is open stands above the initiative, and what is finished below it", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": DECISION,
      "renewal-pr": pullRequest(41, "Let members renew a loan online"),
      "barcode-supplier": { kind: "waiting", title: "The barcode labels" },
      "fines-pr": pullRequest(38, "Count the fines per day", { status: "done" }),
      "fine-table": { kind: "action", title: "Confirm the fines", status: "done" },
    },
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Member records", status: "in_progress" }],
    },
  });
  await page.goto(`/#${sid}`);

  const headings = page.locator(
    "#main-items :is(.view-name, .group h3, .group.finished h2)",
  );
  await expect(headings).toHaveText([
    "Items",
    "Needs you",
    "Pull requests, in merge order",
    "Waiting on others",
    "catalogue-migration",
    "Merged and closed",
    "Done",
  ]);
  await expectBelowOneAnother(headings);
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
  const option = rowOf(page, "loan-period").getByRole("button", {
    name: "Three weeks",
  });
  await page.goto(`/#${sid}`);

  await expect(header(page).locator(".state")).toHaveText("Claude is working");
  await expect(header(page).locator(".needs-band")).toHaveText("1 Needs you");
  await expect(header(page)).toContainText("Writing the renewal form");
  await expect(option).toBeInViewport({ ratio: 1 });

  if (project.name === "phone") {
    const upright = page.viewportSize()!;
    await page.setViewportSize({ width: 844, height: 390 });
    await expect(option).toBeInViewport({ ratio: 1 });
    await page.setViewportSize(upright);
    await page.locator("#sessions-switch").click();
  }
  const listed = page.locator(`[id="tab-${sid}"]`);
  await expect(listed.locator(".mark")).toHaveAttribute(
    "title",
    "Claude is working",
  );
  await expect(listed.locator(".needs-band")).toHaveText("1 Needs you");
});

test("the header of a session at your turn has none of Claude's last message", async ({
  page,
  sessions,
}) => {
  const EXCERPT = "The renewal form is ready to be looked at.";
  const { sid, title } = await sessions.add({
    turn: { state: "stopped", minutes: 4 },
  });
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  replies.change((reply) => changeSession(reply, sid, { excerpt: EXCERPT }));
  await page.goto(`/#${sid}`);

  await expect(header(page).locator("h1")).toHaveText(title);
  await expect(header(page).locator(".state")).toHaveText("Your turn");
  await expect(header(page).locator(".since")).toHaveText("4 min ago");
  await expect(header(page).locator(".ago")).toHaveText(/^Updated /);
  await expect(page.locator("body")).not.toContainText(EXCERPT);
});

test("the header is as high with any number of things waiting", async ({
  page,
  sessions,
}) => {
  const { sid } = await sessions.add({
    turn: { state: "working", minutes: 2, description: "Reading the scans" },
  });
  await page.clock.install();
  const replies = await BoardReplies.of(page);
  await page.goto(`/#${sid}`);
  await expect(header(page).locator(".state")).toBeVisible();

  for (const state of ["working", "your_turn"]) {
    const heights: Record<number, number> = {};
    for (const count of [0, 1, 12, 1234]) {
      const items = Array.from({ length: count }, (_, index) => ({
        id: `shelf-${index}`,
        kind: "action",
        title: `Label shelf ${index}`,
        status: "open",
      }));
      replies.change((reply) =>
        changeSession(reply, sid, {
          items,
          needsYou: count,
          derivedState: { state, since: new Date().toISOString() },
        }),
      );
      await replies.read();
      const band = header(page).locator(".needs-band .count");
      if (count) await expect(band).toHaveText(String(count));
      else await expect(band).toHaveCount(0);
      heights[count] = (await rectangleOf(header(page))).height;
    }
    expect(new Set(Object.values(heights)).size, JSON.stringify(heights)).toBe(1);
  }
});
