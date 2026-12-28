import { backToList } from "./navigation";
import {
  boardRead,
  holdSaves,
  listsScroller,
  poll,
  rowOf,
  shelves,
} from "./overview";
import { scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

test(
  "an action is ticked, and a tick the session takes back goes also while an answer is typed",
  { tag: "@any-size" },
  async ({ page, board, sessions }) => {
    const { sid, title } = await sessions.add({
      items: {
        "shelf-codes": { kind: "action", title: "Apply the codes", order: 1 },
        "loan-period": {
          kind: "decision",
          title: "How long is a loan?",
          order: 2,
        },
      },
    });
    await page.clock.install();
    await page.goto(`/#${sid}`);
    const row = rowOf(page, "shelf-codes");
    const tick = row.getByRole("checkbox");
    await expect(tick).not.toBeChecked();
    const count = page.locator("#session .needs-band .count");
    const listed = page.locator(`[id="tab-${sid}"] .needs-band .count`);
    await expect(count).toHaveText("2");
    await expect(listed).toHaveText("2");
    await expect(page).toHaveTitle(`(2) ${title} - agent-board`);
    const letSave = await holdSaves(page);
    const posted = page.waitForRequest(
      (request) => request.method() === "POST" && /\/user$/.test(request.url()),
    );

    await tick.click();

    expect((await posted).postDataJSON()).toEqual({ done: true });
    const expectTicked = async () => {
      await expect(tick).toBeChecked();
      await expect(row).toContainText("Marked done. Sending.");
      await expect(count).toHaveText("1");
      await expect(listed).toHaveText("1");
      await expect(page).toHaveTitle(`(1) ${title} - agent-board`);
    };
    await expectTicked();

    await test.step("a second press while the tick is on its way changes and sends nothing", async () => {
      let sentAgain = false;
      page.on("request", (request) => {
        if (/\/user$/.test(request.url())) sentAgain = true;
      });
      await tick.click();
      await expectTicked();
      expect(sentAgain).toBe(false);
    });

    /* The changed title shows that a board without the tick is drawn. */
    const question = rowOf(page, "loan-period");
    await board.cli(
      "item",
      "--session",
      sid,
      "loan-period",
      JSON.stringify({ title: "How long may a loan be?" }),
    );
    await poll(page);
    await expect(question).toContainText("How long may a loan be?");
    await expectTicked();

    const reread = boardRead(page);
    await letSave();
    await reread;
    await expectTicked();

    const answer = question.getByRole("textbox", { name: "Your answer" });
    await answer.fill("Three weeks");
    /* Opening an action again takes its tick back only once the action was closed. */
    for (const change of [
      { status: "done" },
      { status: "open", note: "The import stopped half way." },
    ])
      await board.cli(
        "item",
        "--session",
        sid,
        "shelf-codes",
        JSON.stringify(change),
      );
    await poll(page);

    await expect(tick).not.toBeChecked();
    await expect(row).not.toContainText("Marked done.");
    await expect(row).toContainText("The import stopped half way.");
    await expect(answer).toBeFocused();
    await expect(answer).toHaveValue("Three weeks");
  },
);

test("an archived session is off the list once another is chosen, which comes on screen at its top", async ({
  page,
  board,
  sessions,
}, testInfo) => {
  const [first, second] = await sessions.addAll([
    { items: shelves() },
    { items: shelves() },
  ]);
  await page.goto(`/#${first.sid}`);
  await expect(rowOf(page, "shelf-01")).toBeVisible();
  const scroller = listsScroller(page, testInfo.project.name);
  const archive = page.getByRole("button", { name: "Archive session" });
  const confirm = page.getByRole("button", { name: "Archive this session" });
  const archived = async () => {
    const { sessions: all } = await board.request("api/board");
    return all.find(({ id }: { id: string }) => id === first.sid).archived;
  };

  await archive.click();
  await page.getByRole("button", { name: "Keep" }).click();
  await expect(confirm).toHaveCount(0);
  expect(await archived()).toBe(false);

  await archive.click();
  await confirm.click();
  await expect.poll(archived).toBe(true);
  await expect(archive).toBeVisible();
  await expect(
    page.locator("#session h1"),
    "the address still names the archived session",
  ).toContainText(first.title);
  expect((await scrollOf(scroller)).top).toBeGreaterThan(0);

  if (testInfo.project.name === "phone") await backToList(page);
  await page.locator(`#tab-${second.sid}`).click();

  await expect(page.locator("#session h1")).toContainText(second.title);
  await expect.poll(async () => (await scrollOf(scroller)).top).toBe(0);
  await expect(page.locator(`#tab-${first.sid}`)).toHaveCount(0);
  await expect(page.locator(`#tab-${second.sid}`)).toHaveCount(1);
});
