/* The message box at the foot of the Overview. Its session and what the server says of a message are
   stand-ins, so nothing is typed into any session. */

import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { leaveControl, openControl, returnToControl } from "./control-view";
import { backToList, openPlace, placeButton } from "./navigation";
import {
  closeSheet,
  endOfLists,
  itemRows,
  listsScroller,
  openedSheet,
  openItem,
  overviewFoot,
  rowOf,
  scrollRowTo,
  shelves,
} from "./overview";
import { PhoneKeyboard } from "./phone-keyboard";
import { standInForClipboard } from "./support/clipboard";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

/* Past every settle time of the page. */
const SETTLED_MS = 1000;

const MANY_LINES = Array.from(
  { length: 14 },
  (_, index) => `Shelf ${index + 1} is labelled.`,
).join("\n");

const INITIATIVE = {
  name: "catalogue-migration",
  phases: [{ title: "Export the records", status: "in_progress" }],
};

const boxIn = (page: Page, place: "overview" | "control") =>
  page.locator(`.message-box[data-place="${place}"]`);
const fieldIn = (page: Page, place: "overview" | "control") =>
  boxIn(page, place).locator(".message-text");
const boxesInSight = (page: Page) => page.locator(".message-box:visible");
const sendButton = (page: Page) =>
  boxIn(page, "overview").locator(".message-send");

type Listed = {
  id: string;
  state: "sending" | "delivered" | "failed" | "unconfirmed";
  error?: string;
};

/** Stands in for the server's delivery of messages to one session, which takes them. */
class StandInDelivery {
  /** The messages that came, in their order. */
  readonly texts: string[] = [];
  /** Why the next messages are refused, or null while they are taken. */
  refusal: string | null = null;
  #listed: Listed[] = [];
  readonly #replies: BoardReplies;

  private constructor(replies: BoardReplies) {
    this.#replies = replies;
  }

  /** To be called before the page is opened. */
  static async to(page: Page, sid: string): Promise<StandInDelivery> {
    const replies = await BoardReplies.of(page);
    const delivery = new StandInDelivery(replies);
    replies.change((reply) =>
      changeSession(reply, sid, {
        takesMessages: true,
        images: true,
        messages: delivery.#listed,
      }),
    );
    await page.route("**/api/sessions/*/messages", async (route) => {
      const { text } = route.request().postDataJSON() as { text: string };
      const id = `m-${delivery.texts.push(text)}`;
      if (delivery.refusal !== null) {
        await route.fulfill({ status: 409, json: { error: delivery.refusal } });
        return;
      }
      delivery.#listed.push({ id, state: "sending" });
      await route.fulfill({ json: { id } });
    });
    return delivery;
  }

  /** Has the page read that the last message is now in `state`. */
  async becomes(state: Listed["state"]): Promise<void> {
    this.#listed.at(-1)!.state = state;
    await this.#replies.read();
  }

  /** Has the page read a board that knows none of the messages, as after a restart. */
  async forgets(): Promise<void> {
    this.#listed = [];
    await this.#replies.read();
  }
}

/** Closes Control at the desk, where the Overview has a box only without it. */
async function showOverviewAlone(page: Page, isMobile: boolean) {
  if (!isMobile) await page.locator("#terminal-close").click();
  await expect(boxIn(page, "control")).toBeHidden();
}

async function expectAboveKeyboard(page: Page, keyboard: PhoneKeyboard) {
  const foot = await keyboard.inVisibleArea(overviewFoot(page));
  expect(
    Math.abs(foot.bottom - foot.areaHeight),
    "how far the foot is from the keyboard",
  ).toBeLessThanOrEqual(1);
  const field = await keyboard.inVisibleArea(fieldIn(page, "overview"));
  expect(field.top, "the field's top").toBeGreaterThanOrEqual(0);
  expect(field.bottom, "the field's end").toBeLessThanOrEqual(foot.areaHeight);
}

/** That the last line of the text, where the caret is, stands inside the field. */
async function expectEndOfTextInSight(field: Locator) {
  const { below, grown } = await field.evaluate((element) => ({
    below: element.scrollHeight - element.scrollTop - element.clientHeight,
    grown: element.clientHeight,
  }));
  expect(grown, "the field has grown").toBeGreaterThan(44);
  expect(below, "what is hidden below the caret's line").toBeLessThan(10);
}

/** Types in the box above the keyboard and leaves it, and expects the row to stand still. */
async function typeAboveKeyboard(
  page: Page,
  keyboard: PhoneKeyboard,
  { row, areas }: { row: Locator; areas: { height: number; top: number }[] },
) {
  const field = fieldIn(page, "overview");
  const { top } = await rectangleOf(row);
  const { height } = await rectangleOf(field);
  const expectRowStill = async (when: string) =>
    expect(
      Math.abs((await rectangleOf(row)).top - top),
      `how far the row has moved ${when}`,
    ).toBeLessThanOrEqual(1);

  await field.tap();
  await keyboard.leaves(areas[0]);
  await page.clock.runFor(SETTLED_MS);
  await expectAboveKeyboard(page, keyboard);
  await expectRowStill("with the keyboard");

  await field.fill(MANY_LINES);
  await keyboard.slides(areas.slice(1), 60);
  await page.clock.runFor(SETTLED_MS);
  await expectAboveKeyboard(page, keyboard);
  await expectEndOfTextInSight(field);
  await expectRowStill("with a long text");
  expect(
    (await rectangleOf(row)).bottom,
    "the row's end above the foot",
  ).toBeLessThanOrEqual((await rectangleOf(overviewFoot(page))).top);

  await field.blur();
  await keyboard.closes();
  await page.clock.runFor(SETTLED_MS);
  await expect(field).toHaveValue(MANY_LINES);
  expect((await rectangleOf(field)).height, "one line again").toBeCloseTo(
    height,
    0,
  );
  await expectRowStill("after the keyboard");
}

test.describe("in the phone's arrangement", () => {
  test.skip(({ isMobile }) => !isMobile, "a phone has one view at a time");

  for (const { viewport, areas } of [
    {
      viewport: { width: 375, height: 667 },
      areas: [
        { height: 420, top: 0 },
        { height: 380, top: 0 },
      ],
    },
    {
      viewport: { width: 744, height: 1133 },
      areas: [
        { height: 800, top: 0 },
        { height: 740, top: 0 },
      ],
    },
  ])
    test.describe(`${viewport.width}x${viewport.height}`, () => {
      test.use({ viewport });

      test("the box stands on the floating bar, and on the keyboard while it is typed in", async ({
        page,
        sessions,
      }) => {
        const keyboard = await PhoneKeyboard.of(page);
        const { sid } = await sessions.add({ items: shelves(30) });
        await StandInDelivery.to(page, sid);
        await page.clock.install();
        await page.goto(`/#${sid}`);
        const foot = overviewFoot(page);
        const places = page.locator("#places-bar");
        const expectOnBar = async () => {
          const gap =
            (await rectangleOf(places)).top - (await rectangleOf(foot)).bottom;
          expect(Math.abs(gap), "between the foot and the bar").toBeLessThan(1);
        };

        await expect(boxIn(page, "overview")).toBeVisible();
        const idle = await rectangleOf(fieldIn(page, "overview"));
        expect(idle.height, "one line").toBeCloseTo(44, 0);
        await expectOnBar();

        const row = rowOf(page, "shelf-10");
        await scrollRowTo(page.locator("#page-pane"), row, 100);
        await typeAboveKeyboard(page, keyboard, { row, areas });
        await expect(places).toBeVisible();
        await expectOnBar();

        const search = page.getByRole("searchbox", { name: "Search items" });
        await search.tap();
        await keyboard.leaves(areas[0]);
        await page.clock.runFor(SETTLED_MS);
        await expect(foot).toBeHidden();
        await search.blur();
        await keyboard.closes();
        await page.clock.runFor(SETTLED_MS);
        await expect(foot).toBeVisible();
      });
    });

  test("the box stands in the items and the initiative alone, and no terminal is resized for its keyboard", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add({
      items: shelves(),
      initiative: INITIATIVE,
    });
    await StandInDelivery.to(page, sid);
    await openControl(page, terminal, sid);
    await expect(boxesInSight(page)).toHaveCount(1);
    await expect(boxIn(page, "control")).toBeVisible();

    for (const place of ["initiative", "items"] as const) {
      await openPlace(page, place);
      await expect(boxIn(page, "overview")).toBeVisible();
      await expect(boxesInSight(page)).toHaveCount(1);
    }

    await page.clock.runFor(SETTLED_MS);
    const fits = terminal.frames("fit").length;
    await fieldIn(page, "overview").tap();
    await keyboard.leaves({ height: 480, top: 0 });
    await page.clock.runFor(SETTLED_MS);
    await expectAboveKeyboard(page, keyboard);
    expect(terminal.frames("fit")).toHaveLength(fits);

    await fieldIn(page, "overview").blur();
    await keyboard.closes();
    await page.clock.runFor(SETTLED_MS);
    await backToList(page);
    await expect(overviewFoot(page)).toBeHidden();
  });

  test("a sheet covers the box, and the row of a tapped notification lands above it", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}/item/shelf-12`);
    const row = rowOf(page, "shelf-12");
    await expect(row).toHaveAttribute("data-landed", "");
    await expect(openedSheet(page)).toBeVisible();

    const { left, right, top, bottom } = await rectangleOf(
      boxIn(page, "overview"),
    );
    const middle = { x: (left + right) / 2, y: (top + bottom) / 2 };
    const sheetIsHit = () =>
      openedSheet(page).evaluate(
        (sheet, { x, y }) => sheet.contains(document.elementFromPoint(x, y)),
        middle,
      );
    await expect.poll(sheetIsHit).toBe(true);

    await closeSheet(page);
    expect(await sheetIsHit()).toBe(false);
    const landed = await rectangleOf(row);
    expect(landed.top, "the row's top").toBeGreaterThanOrEqual(
      (await rectangleOf(page.locator("#phone-bar"))).bottom,
    );
    expect(landed.bottom, "the row's end").toBeLessThanOrEqual(
      (await rectangleOf(overviewFoot(page))).top,
    );

    await openItem(page, "shelf-12");
    await expect.poll(sheetIsHit).toBe(true);
  });
});

test.describe("on a tablet with panes", () => {
  test.skip(({ isMobile }) => isMobile, "a phone has one view at a time");
  test.use({ viewport: { width: 1133, height: 744 }, hasTouch: true });

  test("with Control closed the box stands on the keyboard, and what is read stays in its place", async ({
    page,
    sessions,
    terminal,
  }) => {
    const keyboard = await PhoneKeyboard.of(page);
    const { sid } = await sessions.add({ items: shelves(30) });
    await StandInDelivery.to(page, sid);
    await page.clock.install();
    await page.goto(`/#${sid}`);
    await terminal.connected();
    await showOverviewAlone(page, false);
    await expect(boxIn(page, "overview")).toBeVisible();
    await page.clock.runFor(SETTLED_MS);

    const row = rowOf(page, "shelf-10");
    await scrollRowTo(page.locator("#main-scroll"), row, 200);
    await typeAboveKeyboard(page, keyboard, {
      row,
      areas: [
        { height: 520, top: 0 },
        { height: 480, top: 0 },
      ],
    });
  });
});

test.describe("at a desk", () => {
  test.skip(({ isMobile }) => isMobile, "a phone has no keys");
  test.use({ viewport: { width: 1400, height: 900 } });

  test("one box is in sight with Control open and closed, with the same draft, and it keeps every key", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({ items: shelves() });
    await StandInDelivery.to(page, sid);
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const field = fieldIn(page, "overview");
    await expect(boxesInSight(page)).toHaveCount(1);
    await fieldIn(page, "control").fill("Label shelf 3 first. ");

    await leaveControl(page, false);
    await expect(boxesInSight(page)).toHaveCount(1);
    await expect(field).toHaveValue("Label shelf 3 first. ");
    const { width } = await rectangleOf(boxIn(page, "overview"));
    expect(width, "the box's width").toBeLessThanOrEqual(760);

    const row = rowOf(page, "shelf-02");
    await row.focus();
    await page.keyboard.press("m");
    await expect(field).toBeFocused();
    await page.keyboard.press("Control+End");
    await page.keyboard.type("jkhl/ 123n?[]m");
    const draft = "Label shelf 3 first. jkhl/ 123n?[]m";
    await expect(field).toHaveValue(draft);
    for (const key of ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight"])
      await page.keyboard.press(key);
    await expect(field).toBeFocused();
    await expect(page.locator("#shortcuts")).toBeHidden();
    await expect(page.locator("#start-panel")).toBeHidden();
    await expect(boxIn(page, "control")).toBeHidden();

    await page.keyboard.press("Escape");
    await expect(field).not.toBeFocused();
    await expect(field).toHaveValue(draft);

    await returnToControl(page, false);
    await expect(boxesInSight(page)).toHaveCount(1);
    await expect(fieldIn(page, "control")).toHaveValue(draft);
  });
});

test("the last row and the last fold scroll clear of the foot, whatever it says", async ({
  page,
  sessions,
  isMobile,
}, { project }) => {
  const { sid } = await sessions.add({
    items: {
      ...shelves(),
      "count-done": {
        kind: "action",
        title: "Count the returns",
        status: "done",
      },
    },
  });
  await StandInDelivery.to(page, sid);
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  await expect(boxIn(page, "overview")).toBeVisible();
  const scroller = listsScroller(page, project.name);
  const expectClear = (last: Locator, what: string) =>
    expect
      .poll(
        async () => {
          await scroller.evaluate(
            (element) => (element.scrollTop = element.scrollHeight),
          );
          const { bottom } = await rectangleOf(last);
          return bottom - (await endOfLists(page, project.name));
        },
        { message: `how far ${what} reaches under the foot` },
      )
      .toBeLessThanOrEqual(0);
  const fold = page.locator("#finished-items-toggle");
  await expectClear(fold, "the fold");

  const { height } = await rectangleOf(overviewFoot(page));
  await fieldIn(page, "overview").fill("Count them again, please.");
  await sendButton(page).click();
  await expect(page.locator(".overview-foot .sent-message")).toBeVisible();
  await fieldIn(page, "overview").blur();
  await expect
    .poll(async () => (await rectangleOf(overviewFoot(page))).height)
    .toBeGreaterThan(height);
  await expectClear(fold, "the fold with a state line");

  await fold.click();
  await expect(rowOf(page, "count-done")).toBeVisible();
  await expectClear(itemRows(page).last(), "the last row with a state line");
});

test("a message says what became of it, and one that did not arrive is left to the user", async ({
  page,
  sessions,
  isMobile,
}) => {
  const copied = await standInForClipboard(page);
  const { sid } = await sessions.add({ items: shelves() });
  const delivery = await StandInDelivery.to(page, sid);
  await page.clock.install();
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  const field = fieldIn(page, "overview");
  const line = page.locator(".overview-foot .sent-message");
  const press = (name: string) =>
    line.getByRole("button", { name, exact: true }).click();
  const send = async (text: string) => {
    await field.fill(text);
    await sendButton(page).click();
    await expect(field).toHaveValue("");
  };

  await send("Label shelf 3 first.");
  await expect(line).toContainText("Label shelf 3 first.");
  await expect(line).toContainText("Sending.");
  await expect(line.getByRole("button")).toHaveCount(0);
  await delivery.becomes("delivered");
  await expect(line).toContainText("Delivered.");
  await field.fill("Then");
  await expect(line).toHaveCount(0);

  delivery.refusal = "The session has just ended.";
  await send("Then label shelf 4.");
  await expect(line).toContainText(
    "Could not deliver. The session has just ended.",
  );
  await press("Copy");
  await expect(
    line.getByRole("button", { name: "Copied", exact: true }),
  ).toBeVisible();
  expect(await copied()).toEqual(["Then label shelf 4."]);

  delivery.refusal = null;
  await press("Send again");
  await expect(line).toContainText("Sending.");
  await expect(line).toHaveCount(1);
  expect(delivery.texts).toEqual([
    "Label shelf 3 first.",
    "Then label shelf 4.",
    "Then label shelf 4.",
  ]);
  await delivery.forgets();
  await expect(line).toContainText("Not known whether it arrived.");
  await press("Discard");
  await expect(line).toHaveCount(0);

  await send("Is shelf 4 done?");
  await expect(line).toContainText("Sending.");
  await delivery.becomes("unconfirmed");
  await expect(line).toContainText("Sent, not confirmed.");
  await press("Open Control");
  await expect(boxIn(page, "control")).toBeVisible();
  expect(delivery.texts).toHaveLength(4);
});

test("what only the terminal takes leads to Control with the text", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: shelves() });
  const delivery = await StandInDelivery.to(page, sid);
  await page.goto(`/#${sid}`);
  await showOverviewAlone(page, isMobile);
  const foot = overviewFoot(page);

  for (const text of ["/compact", "!ls shelves"])
    await test.step(text, async () => {
      await fieldIn(page, "overview").fill(text);
      await expect(foot).toContainText(
        "Input that begins with / or ! goes to the terminal.",
      );
      await expect(sendButton(page)).toBeDisabled();
      await foot.getByRole("button", { name: "Open Control" }).click();
      await expect(fieldIn(page, "control")).toHaveValue(text);
      await leaveControl(page, isMobile);
    });

  await fieldIn(page, "overview").fill("This is the shelf.");
  await boxIn(page, "overview")
    .getByRole("button", { name: "Add images" })
    .click();
  await expect(boxIn(page, "control")).toBeVisible();
  await expect(fieldIn(page, "control")).toHaveValue("This is the shelf.");
  expect(delivery.texts).toEqual([]);
});

test("only a live session that takes messages has a box", async ({
  page,
  sessions,
  isMobile,
}) => {
  const holding = (item: string) => ({
    items: { [item]: { kind: "decision", title: "How long?" } },
  });
  const [refusing, older, paused, ended] = await sessions.addAll([
    holding("of-refusing"),
    holding("of-older"),
    holding("of-paused"),
    { ...holding("of-ended"), ended: true },
  ]);
  const itemOf: Record<string, string> = {
    [refusing.sid]: "of-refusing",
    [older.sid]: "of-older",
    [paused.sid]: "of-paused",
    [ended.sid]: "of-ended",
  };
  const replies = await BoardReplies.of(page);
  const askedAt = new Date().toISOString();
  replies.change((reply) => {
    changeSession(reply, refusing.sid, { takesMessages: false });
    changeSession(reply, older.sid, { takesMessages: undefined });
    changeSession(reply, paused.sid, {
      takesMessages: true,
      pause: { askedAt, pausedAt: askedAt, state: "paused", words: "Paused" },
    });
  });
  const foot = overviewFoot(page);
  const box = boxIn(page, "overview");
  const show = async ({ sid }: { sid: string }) => {
    await page.evaluate((address) => (location.hash = address), sid);
    await expect(rowOf(page, itemOf[sid])).toBeVisible();
  };

  await page.goto(`/#${refusing.sid}`);
  await showOverviewAlone(page, isMobile);
  await expect(foot).toContainText(
    "This session takes no messages from the board.",
  );
  await expect(box).toHaveCount(0);

  await show(paused);
  await expect(box).toBeVisible();
  await show(older);
  await expect(foot).toHaveCount(0);
  await show(paused);
  await expect(box).toBeVisible();
  await show(ended);
  await expect(box).toHaveCount(0);
  expect(
    await page.getByText("This session has ended").count(),
    "how often the reason is given",
  ).toBeLessThanOrEqual(1);

  await show(refusing);
  await foot.getByRole("button", { name: "Open Control" }).click();
  if (isMobile)
    await expect(placeButton(page, "control")).toHaveAttribute(
      "aria-current",
      "true",
    );
  await expect(boxIn(page, "control")).toBeVisible();
  await expect(foot).toHaveCount(0);
});
