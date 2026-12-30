import assert from "node:assert";
import { afterEach, beforeEach, test, vi } from "vitest";

import type { ListsSnapshot } from "../../src/overview-lists.ts";
import type { Item } from "../../src/payloads.ts";
import type { Place } from "../../src/rules/places.ts";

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
    placesBarRoom: () => 0,
    overviewFootRoom: () => 0,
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

/* What scrolls the Overview in `arrangement` and where its lists are seen, with a bar of the places
   that takes `placesRoom` and a foot of the Overview that takes `footRoom`, the room of that bar included. */
async function overviewIn(
  arrangement: string,
  placesRoom: number,
  footRoom = 0,
) {
  const box = (name: string, top: number, bottom: number) => ({
    name,
    getBoundingClientRect: () => ({ top, bottom }),
  });
  const column = box("column", 0, 880);
  vi.doMock("../../src/page.tsx", () => ({
    mainScroll: () => column,
    pagePane: () => box("pane", 48, 500),
    placesBarRoom: () => placesRoom,
    overviewFootRoom: () => footRoom,
  }));
  vi.doMock("../../src/frame.ts", () => ({
    drawnAs: (name: string) => name === arrangement,
  }));
  vi.doMock("../../src/components/tracked-row.ts", () => ({
    rowElement: () => null,
  }));
  const { areaSeen, scrollerOf } = await import("../../src/place.ts");
  const scroller = scrollerOf(column as unknown as Element);
  return {
    scroller: (scroller as unknown as typeof column).name,
    area: areaSeen(),
  };
}

/* The Overview of sessions with items 100 high one below the other, in a column 800 high. `draw` is
   what a redraw does once the reader is at `place` of `sid`. */
async function scrolledPlaces() {
  const column = {
    scrollTop: 0,
    getBoundingClientRect: () => ({ top: 0, bottom: 800 }),
    scrollBy({ top }: { top: number }) {
      column.scrollTop += top;
    },
    scrollTo({ top }: { top: number }) {
      column.scrollTop = top;
    },
  };
  vi.doMock("../../src/page.tsx", () => ({
    mainScroll: () => column,
    pagePane: () => null,
    placesBarRoom: () => 0,
    overviewFootRoom: () => 0,
  }));
  vi.doMock("../../src/frame.ts", () => ({
    drawnAs: (arrangement: string) => arrangement === "desk",
  }));
  vi.doMock("../../src/components/tracked-row.ts", () => ({
    rowElement(key: string) {
      const number = /item-(\d+)$/.exec(key)?.[1];
      if (number === undefined) return null;
      const box = () => {
        const top = Number(number) * 100 - column.scrollTop;
        return { top, bottom: top + 100 };
      };
      return { getBoundingClientRect: box };
    },
  }));
  const { noteRedraw, settleAfter } = await import("../../src/place.ts");
  const Board = await import("../../src/stores/board.ts");
  const Drawing = await import("../../src/stores/drawing.ts");
  const Selection = await import("../../src/stores/selection.ts");
  const { readLists } = await import("../../src/overview-lists.ts");
  const items = Array.from({ length: 30 }, (_, number): Item => ({
    id: "item-" + number,
    kind: "action",
    status: "open",
    title: "Made up",
  }));
  const draw = (sid: string, place: Place) =>
    settleAfter(() => {
      noteRedraw();
      Board.itemsBy.value = { [sid]: items };
      Selection.sid.value = sid;
      Selection.items.value = items;
      Selection.place.value = place;
      Drawing.lists.value = readLists(
        { id: sid, live: true },
        Drawing.lists.value,
      );
    }, true);
  return { column, draw };
}

test("each place of the Overview keeps its own scroll while its session is on screen", async () => {
  const { column, draw } = await scrolledPlaces();
  draw("a", "items");
  column.scrollTop = 350;
  draw("a", "initiative");
  assert.strictEqual(column.scrollTop, 0);
  draw("a", "items");
  assert.strictEqual(column.scrollTop, 350);
});

test("a session that comes on screen starts at its top", async () => {
  const { column, draw } = await scrolledPlaces();
  draw("a", "items");
  column.scrollTop = 350;
  draw("b", "items");
  assert.strictEqual(column.scrollTop, 0);
  draw("a", "items");
  assert.strictEqual(column.scrollTop, 0);
});

test("on a phone the pane scrolls, and the lists are seen in its box down to the bar of the places", async () => {
  assert.deepStrictEqual(await overviewIn("phone", 76), {
    scroller: "pane",
    area: { top: 48, bottom: 424 },
  });
});

test("without the bar of the places the lists are seen in the whole pane", async () => {
  assert.deepStrictEqual(await overviewIn("phone", 0), {
    scroller: "pane",
    area: { top: 48, bottom: 500 },
  });
});

test("at the desk each column scrolls, and the lists are seen in the box of theirs", async () => {
  assert.deepStrictEqual(await overviewIn("desk", 0), {
    scroller: "column",
    area: { top: 0, bottom: 880 },
  });
});

test.each([
  { arrangement: "phone", placesRoom: 76, footRoom: 128, bottom: 372 },
  { arrangement: "desk", placesRoom: 0, footRoom: 60, bottom: 820 },
])(
  "the lists are seen down to the foot of the Overview, in the $arrangement arrangement",
  async ({ arrangement, placesRoom, footRoom, bottom }) => {
    const { area } = await overviewIn(arrangement, placesRoom, footRoom);
    assert.strictEqual(area.bottom, bottom);
  },
);

/* The room the end of the lists keeps once the foot is `foot` high, where it kept `written` and
   there is `left` to scroll. */
async function roomKept(state: {
  scrollTop: number;
  left: number;
  written: number;
  foot: number;
}): Promise<number> {
  let written = state.written;
  vi.doMock("../../src/page.tsx", () => ({
    mainScroll: () => ({
      scrollTop: state.scrollTop,
      scrollHeight: state.scrollTop + 800 + state.left,
      clientHeight: 800,
    }),
    overviewFootHeight: () => state.foot,
  }));
  vi.doMock("../../src/frame.ts", () => ({
    drawnAs: (arrangement: string) => arrangement === "desk",
    writtenFootHeight: () => written,
    writeFootHeight: (height: number) => (written = height),
  }));
  vi.doMock("../../src/components/tracked-row.ts", () => ({
    rowElement: () => null,
  }));
  const { measureFoot } = await import("../../src/place.ts");
  measureFoot();
  return written;
}

test.each([
  ["grows", { scrollTop: 300, left: 0, written: 44, foot: 120 }, 120],
  [
    "shrinks far from the end",
    { scrollTop: 300, left: 500, written: 120, foot: 44 },
    44,
  ],
  [
    "shrinks close to the end",
    { scrollTop: 300, left: 30, written: 120, foot: 44 },
    90,
  ],
  ["goes at the end", { scrollTop: 300, left: 0, written: 44, foot: 0 }, 44],
  [
    "shrinks under a page at its top",
    { scrollTop: 0, left: 0, written: 120, foot: 44 },
    44,
  ],
] as const)(
  "the end of the lists keeps the room that nothing in sight moves for when the foot %s",
  async (_, state, kept) => {
    assert.strictEqual(await roomKept(state), kept);
  },
);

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
