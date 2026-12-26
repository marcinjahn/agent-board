import {
  listsScroller,
  poll,
  rowOf,
  scrollRowTo,
  shelves,
} from "./decisions-view";
import { rectangleOf, scrollOf } from "./support/geometry";
import { expect, test } from "./support/test";

const LAYOUTS = [
  { layout: "beside the Control view", project: "desk", closed: false },
  { layout: "with the Control view closed", project: "desk", closed: true },
  { layout: "on a phone", project: "phone", closed: false },
];

for (const { layout, project, closed } of LAYOUTS)
  for (const anchoring of [true, false])
    test(`the row being read stays in place while rows above it change, ${layout}, ${
      anchoring ? "with" : "without"
    } the browser's scroll anchoring`, async ({
      page,
      board,
      sessions,
    }, testInfo) => {
      test.skip(testInfo.project.name !== project, `the layout of ${project}`);
      const { sid } = await sessions.add({ items: shelves() });
      const change = (id: string, item: object) =>
        board.cli("item", "--session", sid, id, JSON.stringify(item));
      await page.clock.install();
      await page.goto(`/#${sid}`);
      if (closed) await page.locator("#terminal-close").click();
      if (project === "desk")
        await expect(page.locator("#control")).toBeVisible({
          visible: !closed,
        });
      if (!anchoring)
        await page.addStyleTag({ content: "* { overflow-anchor: none }" });
      const read = rowOf(page, "shelf-10");
      await scrollRowTo(listsScroller(page, project), read, 250);
      const { top } = await rectangleOf(read);
      const element = await read.elementHandle();
      const stays = async (after: string) => {
        await expect
          .poll(async () => Math.abs((await rectangleOf(read)).top - top), {
            message: `how far the row is from its place after ${after}`,
          })
          .toBeLessThanOrEqual(1);
        expect(
          await read.evaluate((now, before) => now === before, element),
          `the row keeps its element after ${after}`,
        ).toBe(true);
      };

      await change("new-shelf", {
        kind: "action",
        title: "Clear the shelf by the door",
        why: "Three boxes stand in front of it.",
        order: 1,
      });
      await poll(page);
      await expect(rowOf(page, "new-shelf")).toHaveCount(1);
      await expect(read.locator(".ord")).toHaveText("11");
      await stays("a row was added above");

      const longer = "Two of the labels have the wrong colour.\n".repeat(6);
      await change("shelf-02", { why: longer });
      await poll(page);
      await expect(rowOf(page, "shelf-02")).toContainText("the wrong colour");
      await stays("a row above became higher");

      await change("shelf-03", { status: "dropped" });
      await poll(page);
      await expect(read.locator(".ord")).toHaveText("10");
      await stays("a row above was removed");
    });

test("at the very top of the page new rows push the others down", async ({
  page,
  board,
  sessions,
}, testInfo) => {
  const { sid } = await sessions.add({ items: shelves() });
  await page.clock.install();
  await page.goto(`/#${sid}`);
  const first = rowOf(page, "shelf-01");
  const { top } = await rectangleOf(first);

  await board.cli(
    "item",
    "--session",
    sid,
    "new-shelf",
    JSON.stringify({ kind: "action", title: "Clear the door", order: 1 }),
  );
  await poll(page);

  const added = rowOf(page, "new-shelf");
  await expect(added).toBeInViewport();
  expect((await rectangleOf(added)).top).toBeCloseTo(top, 0);
  expect((await rectangleOf(first)).top).toBeGreaterThan(top + 10);
  const scroller = listsScroller(page, testInfo.project.name);
  expect((await scrollOf(scroller)).top).toBe(0);
});
