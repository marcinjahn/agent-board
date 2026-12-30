import { openControl, terminalRows, terminalShows } from "./control-view";
import { expect, test, testOnKeptSession } from "./support/test";

testOnKeptSession(
  "a lost terminal is connected again after a growing delay and shows the session's screen",
  { tag: "@any-size" },
  async ({ page, keptSession: { sid }, terminal }) => {
    terminal.screen = "Before the break";
    await openControl(page, terminal, sid);
    const state = page.locator("#control-state");
    await expect(state).toHaveText("Connected");
    await page
      .locator('.message-box[data-place="control"] .message-text')
      .fill("Still here");

    terminal.refuse();
    await terminal.close();

    await expect(state).toHaveText("Reconnecting… (attempt 1)");
    await expect(
      page.locator('.message-box[data-place="control"] .message-send'),
    ).toBeDisabled();
    await page.clock.runFor(999);
    expect(terminal.asked).toHaveLength(1);
    await page.clock.runFor(1);
    await expect(state).toHaveText("Reconnecting… (attempt 2)");
    expect(terminal.asked).toHaveLength(2);

    terminal.accept();
    terminal.screen = "After the break";
    await page.clock.runFor(1999);
    expect(terminal.asked).toHaveLength(2);
    await page.clock.runFor(1);
    await expect(state).toHaveText("Connected");
    expect(terminal.asked).toEqual([sid, sid, sid]);
    await terminalShows(page, "After the break");
    expect((await terminalRows(page)).join("\n")).not.toContain(
      "Before the break",
    );
    await expect(
      page.locator('.message-box[data-place="control"] .message-text'),
    ).toHaveValue("Still here");
    await expect(
      page.locator('.message-box[data-place="control"] .message-send'),
    ).toBeEnabled();

    await test.step("the next break starts with the shortest delay again", async () => {
      await terminal.close();
      await expect(state).toHaveText("Reconnecting… (attempt 1)");
      await page.clock.runFor(1000);
      await expect(state).toHaveText("Connected");
    });
  },
);

testOnKeptSession(
  "a silent connection is given up, and a network that is back is used at once",
  { tag: "@any-size" },
  async ({ page, keptSession: { sid }, terminal }) => {
    await openControl(page, terminal, sid);
    const state = page.locator("#control-state");

    await page.clock.runFor(6000);
    terminal.send("Working");
    await terminalShows(page, "Working");
    await page.clock.runFor(9000);
    await expect(state).toHaveText("Connected");
    await page.clock.runFor(1000);
    await expect(state).toHaveText("Reconnecting… (attempt 1)");

    await page.evaluate(() => window.dispatchEvent(new Event("online")));
    await expect(state).toHaveText("Connected");
    expect(terminal.asked).toEqual([sid, sid]);
  },
);

testOnKeptSession(
  "output and sizes are taken in the order they were sent, also after a reconnection",
  async ({ page, keptSession: { sid }, terminal }) => {
    terminal.takesSize = false;
    await openControl(page, terminal, sid);
    await terminal.close();
    await page.clock.runFor(1000);
    await terminal.connected();

    /* The cursor goes to the last row there is, so each letter tells the size it was written at. */
    const toLastRow = "\x1b[999;1H";
    terminal.send(`${toLastRow}first`);
    terminal.tell({ type: "size", cols: 80, rows: 30 });
    terminal.send(`${toLastRow}second`);
    terminal.tell({ type: "size", cols: 80, rows: 36 });
    terminal.send(`${toLastRow}third`);
    await terminalShows(page, "third");

    const rows = await terminalRows(page);
    expect(rows).toHaveLength(36);
    expect(
      ["first", "second", "third"].map((word) =>
        rows.findIndex((row) => row.startsWith(word)),
      ),
    ).toEqual([23, 29, 35]);
  },
);
