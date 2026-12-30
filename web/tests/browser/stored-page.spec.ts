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
        {
          title: "Card index",
          status: "in_progress",
          tasks: [{ id: 1, title: "Scan the drawers", status: "in_progress" }],
        },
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
      /* Against the defaults, which fold the completed phases and unfold the first phase in progress.
         Nothing folds the place as a whole by a stored value. */
      "agent-board.initiative-folds": JSON.stringify([
        [PLAN, { section: true, completed: true, "phase/2": false }],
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
    /^Reading view 33%/,
  );
  await openPlace(page, "initiative");
  const section = page.locator('[data-view="initiative"]');
  await expect(section.locator('[data-step$="/phase/2"]')).toBeVisible();
  await expect(
    section.getByRole("button", { name: "Tasks of phase 2" }),
  ).toHaveAttribute("aria-expanded", "false");
  await expect(section.locator('[data-step$="/phase/2/task/1"]')).toHaveCount(
    0,
  );
  await expect(page.locator("#initiative-completed-toggle")).toHaveAttribute(
    "aria-expanded",
    "true",
  );
  await expect(section.locator('[data-step$="/phase/1"]')).toBeVisible();
});
