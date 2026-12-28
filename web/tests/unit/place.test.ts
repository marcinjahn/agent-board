import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { ListsSnapshot } from "../../src/overview-lists.ts";

const MOCKED = [
  "../../src/page.tsx",
  "../../src/frame.ts",
  "../../src/components/tracked-row.ts",
];

beforeEach(() => vi.resetModules());

afterEach(() => {
  vi.unstubAllGlobals();
  for (const module of MOCKED) vi.doUnmock(module);
});

/* A column scrolled to `from`, which can be scrolled to `end` once the change is made, with a
   header whose top is at 500. `grown` is how far down the change and the browser leave it. */
async function underHeader({
  from,
  end,
  grown,
}: {
  from: number;
  end: number;
  grown: number;
}) {
  let top = 500;
  const column = {
    scrollTop: from,
    getBoundingClientRect: () => ({ top: 0, bottom: 800 }),
    scrollBy({ top: by }: { top: number }) {
      const to = Math.min(Math.max(column.scrollTop + by, 0), end);
      top -= to - column.scrollTop;
      column.scrollTop = to;
    },
  };
  const header = { id: "made-up/fold", getBoundingClientRect: () => ({ top }) };
  vi.doMock("../../src/page.tsx", () => ({
    mainScroll: () => column,
    pagePane: () => null,
  }));
  vi.doMock("../../src/frame.ts", () => ({
    drawnAs: (arrangement: string) => arrangement === "desk",
  }));
  vi.doMock("../../src/components/tracked-row.ts", () => ({
    rowElement: () => null,
  }));
  vi.stubGlobal("document", { getElementById: () => header });
  const { keepPlace } = await import("../../src/place.ts");
  const DrawingStore = await import("../../src/stores/drawing.ts");
  const { readLists } = await import("../../src/overview-lists.ts");
  DrawingStore.lists.value = readLists(
    { id: "a", live: true },
    null,
  ) as ListsSnapshot;
  const change = () => {
    /* The browser keeps the scroll within the page. */
    const within = Math.min(column.scrollTop, end);
    top += grown + column.scrollTop - within;
    column.scrollTop = within;
  };
  keepPlace(change, header as unknown as Element);
  return { header: top, scroll: column.scrollTop };
}

/* What scrolls the Overview in `arrangement` and where its lists are seen, in a window 900 high. */
async function overviewIn(arrangement: string) {
  const box = (name: string, top: number, bottom: number) => ({
    name,
    getBoundingClientRect: () => ({ top, bottom }),
  });
  const column = box("column", 0, 880);
  vi.doMock("../../src/page.tsx", () => ({
    mainScroll: () => column,
    pagePane: () => box("pane", 48, 500),
  }));
  vi.doMock("../../src/frame.ts", () => ({
    drawnAs: (name: string) => name === arrangement,
  }));
  vi.doMock("../../src/components/tracked-row.ts", () => ({
    rowElement: () => null,
  }));
  vi.stubGlobal("document", {
    scrollingElement: box("document", -300, 2000),
    documentElement: { clientHeight: 900 },
  });
  const { areaSeen, scrollerOf } = await import("../../src/place.ts");
  const scroller = scrollerOf(column as unknown as Element);
  return {
    scroller: (scroller as unknown as typeof column).name,
    area: areaSeen(),
  };
}

test("on a phone the pane scrolls, and the lists are seen in its box", async () => {
  assert.deepStrictEqual(await overviewIn("phone"), {
    scroller: "pane",
    area: { top: 48, bottom: 500 },
  });
});

test("in a narrow window the document scrolls, and the lists are seen in all of the window", async () => {
  assert.deepStrictEqual(await overviewIn("narrow"), {
    scroller: "document",
    area: { top: 0, bottom: 900 },
  });
});

test("at the desk each column scrolls, and the lists are seen in the box of theirs", async () => {
  assert.deepStrictEqual(await overviewIn("desk"), {
    scroller: "column",
    area: { top: 0, bottom: 880 },
  });
});

test("a pressed header is scrolled back to where it was", async () => {
  assert.deepStrictEqual(
    await underHeader({ from: 300, end: 900, grown: -70 }),
    {
      header: 500,
      scroll: 230,
    },
  );
});

test("a pressed header moves down by what the page has become too short to be scrolled", async () => {
  assert.deepStrictEqual(await underHeader({ from: 300, end: 260, grown: 0 }), {
    header: 540,
    scroll: 260,
  });
});
