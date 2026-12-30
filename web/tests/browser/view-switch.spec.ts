import type { Locator, Page } from "@playwright/test";

import { BoardReplies, changeSession } from "./board-replies";
import { expectPlaceChosen, openPlace, placeButton } from "./navigation";
import { openedSheet, rowOf, scrollRowTo, shelves } from "./overview";
import { inkOf, rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";
import { useWideFont } from "./support/wide-font";

const INITIATIVE = {
  name: "catalogue-migration",
  phases: [{ title: "Export the records", status: "in_progress" }],
};
const ONE_WAITS = { waiting: 1, work: 0, next: 0, completed: 0 };

const rowOfTabs = (page: Page) =>
  page.getByRole("tablist", { name: "Places of the session" });

/** On how many lines the word of a tab stands: the first text in it, before any count. */
const linesOfWord = (tab: Locator) =>
  tab.evaluate((node) => {
    const word = document
      .createTreeWalker(node, NodeFilter.SHOW_TEXT)
      .nextNode();
    if (!word) return 0;
    const range = document.createRange();
    range.selectNodeContents(word);
    return range.getClientRects().length;
  });

/** All that a part of the page says: its text and the names it gives to assistive technology and to
    a pointer, hidden parts included. */
const saidBy = (part: Locator) =>
  part.evaluate((root) =>
    [root, ...root.querySelectorAll("*")]
      .flatMap((element) => [
        element.textContent,
        element.getAttribute("aria-label"),
        element.getAttribute("aria-valuetext"),
        element.getAttribute("title"),
      ])
      .join("\n"),
  );

/** Changes fields of the summary that every reply gives of the session's initiative. */
function changeSummary(
  replies: BoardReplies,
  sid: string,
  fields: Record<string, unknown>,
): void {
  replies.change((reply) => {
    const session = reply.sessions.find(({ id }) => id === sid);
    changeSession(reply, sid, {
      initiative: { ...(session?.initiative as object), ...fields },
    });
  });
}

/* A mouse's window too narrow for panes, so it shows one place at a time, as a phone does. */
test.use({
  viewport: async ({ isMobile, viewport }, use) => {
    await use(isMobile ? viewport : { width: 880, height: 700 });
  },
});

test("a desk's tabs show the initiative beside the terminal, and an address opens its place", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(isMobile, "only a desk has tabs beside the terminal");
  await page.setViewportSize({ width: 1400, height: 900 });
  const { sid } = await sessions.add({
    items: shelves(),
    initiative: INITIATIVE,
  });
  const items = page.locator("#main-items");
  const initiative = page.locator('#main-initiative [data-view="initiative"]');
  const control = page.locator("#control");
  const expectPlace = async (place: "items" | "initiative") => {
    await expectPlaceChosen(page, place);
    await expect(items).toBeVisible({ visible: place === "items" });
    await expect(initiative).toBeVisible({ visible: place === "initiative" });
    await expect(control).toBeVisible();
  };

  await page.goto(`/#${sid}`);
  await expect(page.locator(".wrap")).toHaveAttribute("data-view", "both");
  await expectPlace("items");
  await openPlace(page, "initiative");
  await expect(page).toHaveURL(new RegExp(`#${sid}/initiative$`));
  await expectPlace("initiative");
  await openPlace(page, "items");
  await expect(page).toHaveURL(new RegExp(`#${sid}$`));
  await expectPlace("items");

  const open = async (address: string) => {
    await page.goto("about:blank");
    await page.goto(address);
  };
  await open(`/#${sid}/control`);
  await expectPlace("items");
  await expect(
    page.locator('.message-box[data-place="control"]'),
  ).toBeVisible();
  await open(`/#${sid}/item/shelf-10`);
  await expectPlace("items");
  await expect(rowOf(page, "shelf-10")).toHaveAttribute("data-landed", "");
  await expect(openedSheet(page)).toContainText("Label shelf 10");
});

test("the first place is named Inbox, and no control names it Items or Overview", async ({
  page,
  sessions,
  terminal,
  isMobile,
}) => {
  const expectNoOtherName = async (part: Locator) => {
    const said = await saidBy(part);
    expect(said).not.toContain("Items");
    expect(said).not.toContain("Overview");
  };
  if (!isMobile) await page.setViewportSize({ width: 1400, height: 900 });
  const { sid } = await sessions.add({
    items: shelves(),
    initiative: INITIATIVE,
  });
  await page.goto(`/#${sid}`);
  await expect(placeButton(page, "items")).toContainText("Inbox");

  let parts = [page.locator("#places-bar")];
  if (!isMobile) {
    await terminal.connected();
    await page.keyboard.press("?");
    const shortcuts = page.locator("#shortcuts");
    await expect(shortcuts).toContainText("Inbox");
    await expectNoOtherName(shortcuts);
    await page.keyboard.press("Escape");
    await page.locator("#terminal-frame").click();
    await expect(page.locator("#control-keys")).toContainText("Inbox");
    parts = [
      rowOfTabs(page),
      page.locator("#control-bar"),
      page.locator("#divider"),
    ];
  }
  for (const part of parts) {
    await expect(part).toBeVisible();
    await expectNoOtherName(part);
  }
});

test("the row being read stands where it stood after a visit to the Control view, which leaves no focus in the lists", async ({
  page,
  sessions,
  isMobile,
}) => {
  const { sid } = await sessions.add({ items: shelves() });
  await page.goto(`/#${sid}`);
  const read = rowOf(page, "shelf-10");
  await scrollRowTo(page.locator("#page-pane"), read, 250);
  await read.focus();
  const { top } = await rectangleOf(read);

  /* A click on the bar would take the focus itself, so a mouse's window goes by the address. */
  const show = async (place: "items" | "control") => {
    if (isMobile) await openPlace(page, place);
    else
      await page.evaluate(
        (address) => {
          location.hash = address;
        },
        place === "control" ? `${sid}/control` : sid,
      );
  };
  const focusInLists = () =>
    page
      .locator("#main-items")
      .evaluate((lists) => lists.contains(document.activeElement));
  expect(await focusInLists()).toBe(true);

  await show("control");
  await expect(
    page.locator('.message-box[data-place="control"]'),
  ).toBeVisible();
  await expect(read).toBeHidden();
  await expect.poll(focusInLists).toBe(false);

  await show("items");
  await expect(read).toBeVisible();
  await expect
    .poll(async () => Math.abs((await rectangleOf(read)).top - top), {
      message: "how far the row is from its place",
    })
    .toBeLessThanOrEqual(1);
});

test.describe("the row of tabs", () => {
  test.skip(({ isMobile }) => isMobile, "a phone has the floating bar");
  test.use({ viewport: { width: 1400, height: 900 } });

  test("it is the lower edge of the header, over its whole width, and a press, 1 and 2 choose a tab", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({
      items: shelves(),
      initiative: INITIATIVE,
    });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const row = rowOfTabs(page);
    const items = placeButton(page, "items");
    const initiative = placeButton(page, "initiative");

    const header = await rectangleOf(page.locator("#session"));
    const before = await rectangleOf(row);
    expect(before.left).toBeCloseTo(header.left, 0);
    expect(before.right).toBeCloseTo(header.right, 0);
    expect(before.bottom).toBeCloseTo(header.bottom, 0);
    await expect(row).toHaveCSS("border-bottom-width", "1px");
    await expect(page.locator("#session")).toHaveCSS(
      "border-bottom-width",
      "0px",
    );
    for (const tab of [items, initiative]) {
      const { width, height } = await rectangleOf(tab);
      expect(height).toBe(44);
      expect(width).toBeGreaterThanOrEqual(112);
    }
    expect((await rectangleOf(items)).left).toBeCloseTo(header.left, 0);
    expect((await rectangleOf(items.locator(".icon"))).left).toBeCloseTo(
      (await rectangleOf(page.locator("#session h1"))).left,
      0,
    );

    const barOf = (tab: typeof items) =>
      tab.evaluate((button) => {
        const { content, height } = getComputedStyle(button, "::after");
        return content === "none" ? null : height;
      });
    const expectChosen = async (
      place: "items" | "initiative",
      other: "items" | "initiative",
    ) => {
      await expectPlaceChosen(page, place);
      await expect(placeButton(page, other)).toHaveAttribute(
        "aria-selected",
        "false",
      );
      expect(await barOf(placeButton(page, place))).toBe("3px");
      expect(await barOf(placeButton(page, other))).toBeNull();
      expect((await rectangleOf(row)).height).toBe(before.height);
    };
    await expectChosen("items", "initiative");
    await page.keyboard.press("2");
    await expectChosen("initiative", "items");
    await expect(row.locator(":focus")).toHaveCount(0);
    await page.keyboard.press("1");
    await expectChosen("items", "initiative");
    await expect(row.locator(":focus")).toHaveCount(0);
    await initiative.click();
    await expectChosen("initiative", "items");
    await expect(initiative).toBeFocused();
  });

  test("with the focus on a tab the arrows choose among the tabs, and the page's keys do what they always do", async ({
    page,
    sessions,
    terminal,
  }) => {
    const plan = { items: shelves(), initiative: INITIATIVE };
    const [{ sid }, { sid: next }] = await sessions.addAll([plan, plan]);
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const items = placeButton(page, "items");
    const initiative = placeButton(page, "initiative");
    const atInitiative = new RegExp(`#${sid}/initiative$`);

    await items.focus();
    for (const [key, tab] of [
      ["ArrowRight", initiative],
      ["ArrowRight", items],
      ["ArrowLeft", initiative],
      ["Home", items],
      ["End", initiative],
      ["1", items],
      ["2", initiative],
    ] as const) {
      await page.keyboard.press(key);
      await expect(tab, `after ${key}`).toBeFocused();
      await expect(tab).toHaveAttribute("aria-selected", "true");
      await expect(page).toHaveURL(
        tab === initiative ? atInitiative : new RegExp(`#${sid}$`),
      );
    }

    /* A real press could also be the browser's own way back in its history. */
    const leftToTheBrowser = await initiative.evaluate((tab) =>
      tab.dispatchEvent(
        new KeyboardEvent("keydown", {
          key: "ArrowLeft",
          altKey: true,
          bubbles: true,
          cancelable: true,
        }),
      ),
    );
    expect(leftToTheBrowser).toBe(true);
    await expect(initiative).toBeFocused();
    await expect(initiative).toHaveAttribute("aria-selected", "true");
    await expect(page).toHaveURL(atInitiative);

    await page.keyboard.press("l");
    await expect(page).toHaveURL(new RegExp(`#${next}(/|$)`));
  });

  test("the Tab key stops at the chosen tab alone, between the header and the search field", async ({
    page,
    sessions,
    terminal,
  }) => {
    const { sid } = await sessions.add({
      items: shelves(),
      initiative: INITIATIVE,
    });
    await page.goto(`/#${sid}`);
    await terminal.connected();
    const items = placeButton(page, "items");

    await items.focus();
    await page.keyboard.press("Tab");
    await expect(page.locator("#q")).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(items).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(page.locator("#session :focus")).toHaveCount(1);
    await expect(rowOfTabs(page).locator(":focus")).toHaveCount(0);
  });

  test("it names the blocks it leads to, and a session without an initiative has none", async ({
    page,
    sessions,
  }) => {
    const [{ sid }, { sid: plain }] = await sessions.addAll([
      { items: shelves(), initiative: INITIATIVE },
      { items: shelves() },
    ]);
    await page.goto(`/#${sid}`);
    await expect(rowOfTabs(page).getByRole("tab")).toHaveText([
      /^Inbox/,
      "Initiative",
    ]);
    for (const place of ["items", "initiative"] as const) {
      await openPlace(page, place);
      const block = page.locator(`#main-${place}`);
      await expect(block).toHaveRole("tabpanel");
      await expect(block).toHaveAttribute("aria-labelledby", `place-${place}`);
      await expect(placeButton(page, place)).toHaveAttribute(
        "aria-controls",
        `main-${place}`,
      );
    }

    await page.goto(`/#${plain}`);
    await expect(rowOf(page, "shelf-01")).toBeVisible();
    await expect(page.locator("#session")).toBeVisible();
    await expect(page.getByRole("tablist")).toHaveCount(0);
    await expect(page.locator("#main-items")).not.toHaveAttribute("role");
    await expect(page.locator("#main-items")).not.toHaveAttribute(
      "aria-labelledby",
    );
  });

  test("the tab of the initiative has a mark while a phase waits for the user", async ({
    page,
    sessions,
  }) => {
    const { sid } = await sessions.add({
      items: shelves(),
      initiative: INITIATIVE,
    });
    await page.clock.install();
    const replies = await BoardReplies.of(page);
    changeSummary(replies, sid, { groups: ONE_WAITS });
    await page.goto(`/#${sid}`);
    const tab = placeButton(page, "initiative");
    const mark = tab.locator(".place-mark");
    const words = "1 phase waits for you";

    await expect(tab).toHaveAccessibleName(`Initiative ${words}`);
    await expect(tab).toHaveAttribute("title", words);
    await expect(tab).toHaveText("Initiative");
    const { width, height } = await rectangleOf(mark);
    expect([width, height]).toEqual([8, 8]);
    const marked = await rectangleOf(rowOfTabs(page));

    changeSummary(replies, sid, { groups: undefined });
    await replies.read();
    await expect(mark).toHaveCount(0);
    await expect(tab).toHaveAccessibleName("Initiative");
    await expect(tab).not.toHaveAttribute("title", /./);
    expect((await rectangleOf(rowOfTabs(page))).height).toBe(marked.height);
  });

  for (const anchoring of [true, false])
    test(`the row being read stays in place while the tabs go and come back, ${
      anchoring ? "with" : "without"
    } the browser's scroll anchoring`, async ({ page, sessions }) => {
      const { sid } = await sessions.add({
        items: shelves(40),
        initiative: INITIATIVE,
      });
      await page.clock.install();
      const replies = await BoardReplies.of(page);
      await page.goto(`/#${sid}`);
      const row = rowOfTabs(page);
      await expect(row).toBeVisible();
      if (!anchoring)
        await page.addStyleTag({ content: "* { overflow-anchor: none }" });
      const read = rowOf(page, "shelf-15");
      await scrollRowTo(page.locator("#main-scroll"), read, 300);
      const { top } = await rectangleOf(read);
      const stays = async (after: string) =>
        expect(
          Math.abs((await rectangleOf(read)).top - top),
          `how far the row is from its place after ${after}`,
        ).toBeLessThanOrEqual(1);

      replies.change((reply) =>
        changeSession(reply, sid, { initiative: undefined }),
      );
      await replies.read();
      await expect(row).toHaveCount(0);
      await stays("the tabs went");

      replies.change(() => {});
      await replies.read();
      await expect(row).toHaveCount(1);
      await stays("the tabs came back");
    });

  test.describe("by touch, with the Overview at its least width", () => {
    test.use({ viewport: { width: 1133, height: 744 }, hasTouch: true });

    test("the tabs are higher, each word on one line and whole, also in a wide font", async ({
      page,
      sessions,
    }) => {
      const { sid } = await sessions.add({
        items: shelves(),
        initiative: INITIATIVE,
      });
      const replies = await BoardReplies.of(page);
      changeSummary(replies, sid, { groups: ONE_WAITS });
      await page.goto(`/#${sid}`);
      const row = rowOfTabs(page);
      const tabs = row.getByRole("tab");
      await expect(row.locator(".place-mark")).toBeVisible();
      await expect(tabs.first()).toContainText("20");
      expect((await rectangleOf(page.locator("#main-scroll"))).width).toBe(380);

      const expectWhole = async () => {
        await expect(tabs).toHaveCount(2);
        const { right } = await rectangleOf(row);
        for (const tab of await tabs.all()) {
          const box = await rectangleOf(tab);
          expect(box.height).toBe(48);
          expect(box.right).toBeLessThanOrEqual(right + 0.5);
          expect((await inkOf(tab, tab)).cutOff).toBeLessThanOrEqual(0.5);
          expect(await linesOfWord(tab), "lines of the word").toBe(1);
        }
      };
      await expectWhole();
      await useWideFont(page);
      await expectWhole();
    });
  });
});

test("the floating bar's buttons keep their size and say which place is on screen, and the blocks are no tab panels", async ({
  page,
  sessions,
  isMobile,
}) => {
  test.skip(!isMobile, "a desk has the row of tabs");
  await page.setViewportSize({ width: 375, height: 667 });
  const { sid } = await sessions.add({
    items: shelves(),
    initiative: INITIATIVE,
  });
  await page.goto(`/#${sid}`);
  const places = ["items", "initiative", "control"] as const;
  for (const chosen of ["initiative", "items"] as const) {
    await placeButton(page, chosen).click();
    for (const place of places) {
      const button = placeButton(page, place);
      if (place === chosen)
        await expect(button).toHaveAttribute("aria-current", "true");
      else await expect(button).not.toHaveAttribute("aria-current");
      await expect(button).not.toHaveAttribute("role");
      await expect(button).not.toHaveAttribute("aria-selected");
      const { width, height } = await rectangleOf(button);
      expect(height, place).toBe(48);
      /* A third of the window less the row's insets, the message button and its gap, and the bar's
         padding and gaps. */
      expect(width, place).toBeCloseTo((375 - 24 - 64 - 8 - 8) / 3, 1);
    }
    await expect(page.locator(`#main-${chosen}`)).toBeVisible();
    await expect(page.locator(`#main-${chosen}`)).not.toHaveAttribute("role");
  }
  await expect(page.getByRole("tablist")).toHaveCount(0);
});
