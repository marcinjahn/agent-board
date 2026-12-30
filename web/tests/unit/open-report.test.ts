/* The text of the report whose sheet is open, over the redraws that happen meanwhile. */

import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { ListsSnapshot } from "../../src/overview-lists.ts";
import type { Item } from "../../src/payloads.ts";
import { heldReport, shownReport } from "../../src/rules/read-reports.ts";

const OF = { sid: "s", id: "a" };

beforeEach(() => {
  vi.resetModules();
  vi.doMock("../../src/page.tsx", () => ({ drawRowValues: () => {} }));
  vi.doMock("../../src/place.ts", () => ({
    keepPlace: (change: () => void) => change(),
  }));
});

afterEach(() => {
  vi.doUnmock("../../src/page.tsx");
  vi.doUnmock("../../src/place.ts");
  vi.unstubAllGlobals();
});

function read(seq: number, fields: Partial<Item> = {}): Item {
  return {
    id: OF.id,
    kind: "report",
    status: "done",
    title: "The desk is open",
    seq,
    ...fields,
  };
}

/* Only what is read of the lists is there. */
const sheetOf = (entry: object | null) =>
  ({
    sid: OF.sid,
    opened: entry && { kind: "item", key: "s/a", entry, gone: false },
  }) as unknown as ListsSnapshot;
const drawn = (item: Item) => sheetOf({ item });

/* The page with a server that answers when the test says so. */
async function loaded() {
  const asked: {
    url: string;
    answer: (body: unknown, status?: number) => Promise<void>;
  }[] = [];
  vi.stubGlobal("fetch", (url: string) => {
    const { promise, resolve } = Promise.withResolvers<Response>();
    asked.push({
      url,
      answer: async (body, status = 200) => {
        resolve(new Response(JSON.stringify(body), { status }));
        await new Promise((done) => setImmediate(done));
      },
    });
    return promise;
  });
  const { followOpenedReport } = await import("../../src/report-bodies.ts");
  const { itemAt, keyOf } = await import("../../src/item-place.ts");
  const RowStore = await import("../../src/stores/rows.ts");
  const BoardStore = await import("../../src/stores/board.ts");
  return {
    asked,
    follow: followOpenedReport,
    BoardStore,
    itemAt,
    shown: (item: Item, onScreen: string | null = null) =>
      shownReport(
        heldReport(item, RowStore.readReports.value[keyOf(OF)]),
        onScreen,
      ),
  };
}

const text = (words: string) => ({ state: "text", text: words });

test("a report with a new version is asked for once more, and the late answer of the earlier one changes nothing", async () => {
  const { asked, follow, shown } = await loaded();
  follow(drawn(read(1)), { again: true });
  follow(drawn(read(2)));
  follow(drawn(read(2)));
  assert.strictEqual(asked.length, 2);

  await asked[0]!.answer({ body: "The first text" });
  assert.deepStrictEqual(shown(read(2)), { state: "loading" });
  await asked[1]!.answer({ body: "The second text" });
  assert.deepStrictEqual(shown(read(2)), text("The second text"));

  follow(drawn(read(2)));
  assert.strictEqual(asked.length, 2);
});

test("a text that failed to load is not asked for by a redraw, only by opening the report or by a new version", async () => {
  const { asked, follow, shown } = await loaded();
  follow(drawn(read(1)));
  await asked[0]!.answer({ error: "out of order" }, 500);
  assert.deepStrictEqual(shown(read(1)), { state: "failed" });
  follow(drawn(read(1)));
  follow(drawn(read(1)));
  assert.strictEqual(asked.length, 1);

  follow(drawn(read(1)), { again: true });
  assert.strictEqual(asked.length, 2);
  await asked[1]!.answer({ error: "out of order" }, 500);

  follow(drawn(read(2)));
  follow(drawn(read(2)));
  assert.strictEqual(asked.length, 3);
});

test("an unread report that is read while it is open is asked for", async () => {
  const { asked, follow, shown } = await loaded();
  follow(drawn(read(1, { status: "open", body: "The text" })));
  assert.strictEqual(asked.length, 0);
  follow(drawn(read(2)));
  assert.deepStrictEqual(
    asked.map(({ url }) => url),
    ["api/sessions/s/items/a"],
  );
  assert.deepStrictEqual(shown(read(2), "The text"), text("The text"));
});

test("the version asked for is that of the report on screen, though the board has a later one", async () => {
  const { asked, follow, shown, BoardStore, itemAt } = await loaded();
  BoardStore.sessions.value = [
    { id: OF.sid, needsYou: 0, live: true, controllable: false, items: [] },
  ];
  BoardStore.itemsBy.value = { s: [read(2)] };
  assert.strictEqual(itemAt(OF)?.seq, 2);

  follow(drawn(read(1)));
  await asked[0]!.answer({ body: "The text" });
  assert.deepStrictEqual(shown(read(1)), text("The text"));
});

test("without the sheet of a read report nothing is asked for", async () => {
  const { asked, follow } = await loaded();
  follow(null);
  follow(sheetOf(null));
  follow(sheetOf({ mirrored: {} }));
  follow(drawn(read(1, { status: "open" })));
  follow(drawn(read(1, { kind: "decision" })));
  assert.strictEqual(asked.length, 0);
});

test("a read report on the kept board is asked for only after the first read", async () => {
  const { asked, follow, BoardStore } = await loaded();
  BoardStore.phase.value = "kept";
  follow(drawn(read(1)), { again: true });
  assert.strictEqual(asked.length, 0);

  BoardStore.phase.value = "ready";
  follow(drawn(read(1)));
  assert.strictEqual(asked.length, 1);
});

test("the text on screen stands until the next one has come or failed, and the sheet is never blank", () => {
  const held = { version: "2", open: true, body: null, asked: true };
  for (const waiting of [null, held]) {
    assert.deepStrictEqual(shownReport(waiting, null), { state: "loading" });
    assert.deepStrictEqual(shownReport(waiting, "Before"), text("Before"));
  }
  assert.deepStrictEqual(
    shownReport({ ...held, body: "", asked: false }, "Before"),
    text(""),
  );
  assert.deepStrictEqual(shownReport({ ...held, asked: false }, "Before"), {
    state: "failed",
  });
});
