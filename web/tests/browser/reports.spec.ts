import type { Locator, Page } from "@playwright/test";

import { listsScroller, poll, rowOf, scrollRowTo } from "./decisions-view";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";

const LOAN_PERIOD = {
  kind: "decision",
  title: "How long may a member keep a borrowed book?",
  options: [{ label: "Three weeks" }, { label: "Four weeks" }],
  order: 1,
};

const report = (title: string, body: string, more = {}) => ({
  kind: "report",
  title,
  body,
  ...more,
});

const COLUMNS = [
  "Branch",
  "Members",
  "First run",
  "Second run",
  "Letters",
  "Refunds",
  "Complaints",
  "Apologies",
  "Follow-up",
  "Checked by",
  "Checked at",
  "Remarks",
];

const tableLine = (cells: string[]) => `| ${cells.join(" | ")} |`;

const SCRIPT = '<script>document.title = "taken over"</script>';
const SCRIPT_LINK = "[open the log](javascript:alert(1))";
const LOG = "https://example.org/runs/renewals";

const EVERY_BLOCK = `# Renewal reminders went out twice

The nightly job ran **two times** after the restore, so some members got the same letter *twice*. Nobody lost a loan.

## What was affected

- 42 members of the harbour branch
- the reading room
  - its two public screens

1. The job was started by hand.
2. The timer ran it again.

\`\`\`
renew --branch harbour --since 2026-03-04 --dry-run --report /var/tmp/renewals/harbour-first-and-second-run.csv --verbose
\`\`\`

${tableLine(COLUMNS)}
${tableLine(COLUMNS.map(() => "---"))}
${tableLine(COLUMNS.map((_, index) => `entry ${index + 1}`))}

${SCRIPT}
<img src="tag-from-report.png">
![cover](picture-from-report.png)
${SCRIPT_LINK}

The job's page is [the run log](${LOG}).`;

const forYou = (page: Page) => page.getByRole("region", { name: "For you" });
const tabOf = (page: Page, sid: string) => page.locator(`[id="tab-${sid}"]`);

async function expectNoSidewaysScrolling(page: Page): Promise<void> {
  for (const scroller of ["html", "#main-scroll"]) {
    const { width, visibleWidth } = await scrollOf(page.locator(scroller));
    expect(width, `the width of ${scroller}`).toBeLessThanOrEqual(visibleWidth);
  }
}

/** `inner` lies within `outer`, to the pixel. */
async function expectWithin(inner: Locator, outer: Locator): Promise<void> {
  const [part, room] = [await rectangleOf(inner), await rectangleOf(outer)];
  expect(part.width).toBeGreaterThan(0);
  expect(part.left).toBeGreaterThanOrEqual(room.left - 1);
  expect(part.right).toBeLessThanOrEqual(room.right + 1);
  expect(part.top).toBeGreaterThanOrEqual(room.top - 1);
  expect(part.bottom).toBeLessThanOrEqual(room.bottom + 1);
}

async function expectFingerSize(row: Locator, ...buttons: string[]): Promise<void> {
  for (const name of buttons) {
    const { height } = await rectangleOf(row.getByRole("button", { name }));
    expect(height, `the height of ${name}`).toBeGreaterThanOrEqual(44);
  }
}

test("an unread report shows its first lines, and all of its blocks where it stands", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": LOAN_PERIOD,
      renewals: report("Two reminders per member", EVERY_BLOCK, {
        tone: "warning",
        order: 1,
      }),
      /* Room to scroll: the row read is not the last one. */
      ...Object.fromEntries(
        Array.from({ length: 6 }, (_, index) => [
          `later-${index + 1}`,
          report(`Later note ${index + 1}`, "Nothing to add.", { order: 2 }),
        ]),
      ),
    },
    initiative: {
      name: "catalogue-migration",
      phases: [{ title: "Card index", status: "in_progress" }],
    },
  });
  const requested: string[] = [];
  page.on("request", (request) => requested.push(request.url()));
  await page.goto(`/#${sid}`);
  const row = rowOf(page, "renewals");
  const text = row.locator(".report-text");
  const code = text.locator("pre");
  const table = text.getByRole("region", { name: "Table" });
  const all = row.getByRole("button", { name: "Show all" });

  await expect(forYou(page).locator('[data-item="renewals"]')).toBeVisible();
  await expect(row.locator(".warning-mark")).toHaveText("Warning");
  const tops = [];
  for (const part of [
    rowOf(page, "loan-period"),
    forYou(page),
    page.locator('[data-view="initiative"]'),
  ])
    tops.push((await rectangleOf(part)).top);
  expect(tops).toEqual([...tops].sort((one, other) => one - other));

  await expect(all).toHaveAttribute("aria-expanded", "false");
  const lineHeight = await text.evaluate((element) =>
    parseFloat(getComputedStyle(element).lineHeight),
  );
  const cut = await rectangleOf(text);
  expect(cut.height).toBeCloseTo(6 * lineHeight, 0);
  expect((await rectangleOf(code)).top).toBeGreaterThanOrEqual(cut.bottom);
  await expectNoSidewaysScrolling(page);
  if (project.name === "phone")
    await expectFingerSize(row, "Got it", "Reply…", "Show all");

  await scrollRowTo(listsScroller(page, project.name), row, 120);
  const { top } = await rectangleOf(row);
  await all.click();

  const less = row.getByRole("button", { name: "Show less" });
  await expect(less).toHaveAttribute("aria-expanded", "true");
  expect((await rectangleOf(row)).top).toBeCloseTo(top, 0);
  await expect(text.locator("h3")).toHaveText(
    "Renewal reminders went out twice",
  );
  await expect(text.locator("h4")).toHaveText("What was affected");
  await expect(text.locator("strong")).toHaveText("two times");
  await expect(text.locator("em")).toHaveText("twice");
  await expect(text.locator("ul ul li")).toHaveText("its two public screens");
  await expect(text.locator("ol li")).toHaveCount(2);
  await expect(table.getByRole("columnheader")).toHaveText(COLUMNS);

  for (const block of [code, table]) {
    const { width, visibleWidth } = await scrollOf(block);
    expect(width).toBeGreaterThan(visibleWidth);
  }
  await expectNoSidewaysScrolling(page);

  await expect(text).toContainText(SCRIPT);
  await expect(text).toContainText('<img src="tag-from-report.png">');
  await expect(text).toContainText("![cover](picture-from-report.png)");
  await expect(text).toContainText(SCRIPT_LINK);
  await expect(text.locator("script, img, iframe")).toHaveCount(0);
  await expect(text.getByRole("link")).toHaveCount(1);
  await expect(text.getByRole("link")).toHaveAttribute("href", LOG);
  await expect(text.locator(".address")).toHaveText(`(${LOG})`);
  expect(requested.filter((url) => url.includes("from-report"))).toEqual([]);

  await less.click();
  await expect(all).toHaveAttribute("aria-expanded", "false");
  expect((await rectangleOf(text)).height).toBeCloseTo(cut.height, 0);
});

test("a report that was read is a finished item, whose text is fetched when it is opened", async ({
  page,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      "loan-period": LOAN_PERIOD,
      "overdue-run": report(
        "The overdue run is through",
        "Every member with a late book got a letter.",
      ),
      "shelf-move": report("The shelves are moved", "Nothing was left over."),
    },
  });
  await page.goto(`/#${sid}`);
  const numbers = [
    tabOf(page, sid).locator(".tab-read"),
    page.locator("#session .to-read"),
    ...(project.name === "phone" ? [page.locator(".bar-read")] : []),
  ];
  const needs = [
    tabOf(page, sid).locator(".needs-band"),
    page.locator("#session .needs-band"),
  ];
  const expectNumbers = async (toRead: string | null) => {
    for (const number of numbers)
      if (toRead) await expect(number).toHaveText(toRead);
      else await expect(number).toHaveCount(0);
    for (const band of needs) await expect(band).toContainText("1 Needs you");
  };
  await expectNumbers("2 to read");

  const posted = page.waitForRequest(
    (request) => request.method() === "POST" && /\/user$/.test(request.url()),
  );
  const row = rowOf(page, "overdue-run");
  await row.getByRole("button", { name: "Got it" }).click();
  expect((await posted).postDataJSON()).toEqual({ close: true });
  await expectNumbers("1 to read");

  await rowOf(page, "shelf-move")
    .getByRole("button", { name: "Got it" })
    .click();
  await expectNumbers(null);
  await expect(forYou(page)).toHaveCount(0);

  const fetched = /\/items\/overdue-run$/;
  await page.route(fetched, (route) =>
    route.fulfill({ status: 500, json: { error: "out of order" } }),
  );
  await page.locator("#done-toggle").click();
  const fold = row.getByRole("button", {
    name: "Details of The overdue run is through",
  });
  await expect(fold).toHaveAttribute("aria-expanded", "false");
  await fold.click();
  await expect(row).toContainText("The report could not be loaded.");

  await page.unroute(fetched);
  await row.getByRole("button", { name: "Try again" }).click();
  await expect(row.locator(".report-body")).toHaveText(
    "Every member with a late book got a letter.",
  );
});

test("a reply to a report is typed through polls and saved as the user's words", async ({
  page,
  board,
  sessions,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      renewals: report(
        "Two reminders per member",
        "The nightly job ran two times.",
      ),
    },
  });
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const row = rowOf(page, "renewals");
  const field = row.getByRole("textbox", { name: "Your reply" });

  const nothingToDo = page.locator("#main-items").getByText(/needs you/);
  await expect(nothingToDo).toHaveText(
    "No decision or action needs you, but there is something to read under “For you”.",
  );
  await row.getByRole("button", { name: "Reply…" }).click();
  await expect(field).toBeFocused();
  /* Each of these is a key of the view where no field has the focus. */
  const words = "jk hi / l, send one apology";
  await page.keyboard.type(words);
  await expect(field).toHaveValue(words);
  expect(new URL(page.url()).hash).toBe(`#${sid}`);

  await board.cli(
    "item",
    "--session",
    sid,
    "renewals",
    JSON.stringify({ title: "Two letters per member" }),
  );
  const answered = page.waitForResponse(/\/api\/board(\?|$)/);
  await poll(page);
  await answered;
  await expect(field).toBeFocused();
  await expect(field).toHaveValue(words);
  if (project.name === "phone") await expectFingerSize(row, "Send reply");

  const posted = page.waitForRequest(
    (request) => request.method() === "POST" && /\/user$/.test(request.url()),
  );
  await row.getByRole("button", { name: "Send reply" }).click();
  expect((await posted).postDataJSON()).toEqual({ answer: words });
  await expect(row).toContainText(`Your reply: ${words}`);
  await expect(row).toContainText("Saved. Sending.");
  await expect(row.getByRole("button", { name: "Got it" })).toHaveCount(0);
  await expect(row.getByRole("button", { name: "Copy reply" })).toBeVisible();
  await expect(nothingToDo).toHaveText("Nothing needs you right now.");
});

test("the number of reports to read stands beside what needs the user, in a wide font too", async ({
  page,
  sessions,
}, { project }) => {
  const reports = Object.fromEntries(
    Array.from({ length: 12 }, (_, index) => [
      `note-${index + 1}`,
      report(`Note ${index + 1}`, "Nothing to add."),
    ]),
  );
  const { sid } = await sessions.add({
    title: "Moving the local history archive and its card index downstairs",
    items: { "loan-period": LOAN_PERIOD, ...reports },
    turn: { state: "stopped", minutes: 12 },
  });
  await page.goto(`/#${sid}`);
  await useWideFont(page);

  const head = page.locator("#session");
  await expect(head.locator(".to-read")).toHaveText("12 to read");
  await expect(head.locator(".needs-band")).toContainText("1 Waiting for you");
  await expect(head.locator(".to-read")).toBeInViewport({ ratio: 1 });
  for (const part of ["h1", ".needs-band", ".to-read"])
    await expectWithin(head.locator(part), head);
  await expectNoSidewaysScrolling(page);

  if (project.name === "phone") {
    const state = page.locator("#bar-state");
    await expect(state.locator(".bar-read")).toHaveText("12 to read");
    await expectWithin(state, page.locator("#phone-bar"));
    /* The state gives way to the number, which is all a remembered Control view shows of it. */
    await expectWithin(state.locator(".bar-read"), state);
    await page.locator("#bar-views").getByRole("button", { name: "Control" }).click();
    await expect(head).toBeHidden();
    await expectWithin(state.locator(".bar-read"), state);
    await page.locator("#sessions-switch").click();
  }

  const tab = tabOf(page, sid);
  const parts = [".tab-title", ".tab-read", ".needs-band"].map((part) =>
    tab.locator(part),
  );
  await expect(parts[1]!).toHaveText("12 to read");
  for (const part of parts) await expectWithin(part, tab);
  for (const [index, part] of parts.slice(1).entries())
    expect((await rectangleOf(part)).top).toBeGreaterThanOrEqual(
      (await rectangleOf(parts[index]!)).bottom - 1,
    );
});
