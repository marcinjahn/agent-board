import { openPlace } from "./navigation";
import { rectangleOf } from "./support/geometry";
import { expect, test } from "./support/test";

test.skip(({ isMobile }) => isMobile, "a phone has no columns");

const PLAN = "catalogue-migration";

test("the view, the folds and the widths that a browser has stored are what the page opens with", async ({
  page,
  sessions,
  terminal,
}) => {
  const { sid } = await sessions.add({
    initiative: {
      name: PLAN,
      phases: [
        { title: "Old ledger", status: "completed" },
        { title: "Card index", status: "in_progress" },
      ],
    },
  });
  /* The keys and the texts as they lie in a browser, each value chosen against its default. */
  await page.addInitScript(
    (stored) => {
      for (const [key, value] of Object.entries(stored))
        localStorage.setItem(key, value);
    },
    {
      "agent-board.views": JSON.stringify({ [sid]: "control" }),
      "agent-board.initiative-folds": JSON.stringify([
        [PLAN, { section: true, completed: true }],
      ]),
      "agent-board.sessions": "300",
      "agent-board.split": "0.3300",
    },
  );
  /* Side by side, an address without a session opens the first one at its stored view. */
  await page.goto("/");

  const wrap = page.locator(".wrap");
  await expect(page).toHaveURL(new RegExp(`#${sid}/control$`));
  await terminal.connected();

  /* Room for one view only, so the page has to choose one. */
  await page.setViewportSize({ width: 880, height: 768 });

  await expect(wrap).toHaveAttribute("data-view", "control");
  await expect(page).toHaveURL(new RegExp(`#${sid}/control$`));

  await page.setViewportSize({ width: 1800, height: 900 });

  await expect(wrap).toHaveAttribute("data-view", "both");
  await expect
    .poll(async () => (await rectangleOf(page.locator("#sessions"))).width)
    .toBeCloseTo(300, 0);
  await expect(page.locator("#divider")).toHaveAttribute(
    "aria-valuetext",
    /^Overview 33%/,
  );
  await openPlace(page, "initiative");
  const section = page.locator('[data-view="initiative"]');
  /* The row's title: the section's note on the phase in progress holds the words too. */
  await expect(
    section.locator(".title", { hasText: /^Card index$/ }),
  ).toBeVisible();
  await expect(
    section.getByRole("button", { name: /Completed phases/ }),
  ).toHaveAttribute("aria-expanded", "true");
});
