/* How a custom view starts in each arrangement of the page, what the user's own choice makes of it,
   and when its detail is asked for. */

import assert from "node:assert";
import type { VNode } from "preact";
import { afterEach, beforeEach, test, vi } from "vitest";

import { changeFold, readStoredFolds } from "../../src/folds.ts";
import type { Session } from "../../src/payloads.ts";
import type { Arrangement } from "../../src/rules/page-layout.ts";
import type { Place } from "../../src/rules/places.ts";
import { getJson } from "../../src/server.ts";
import * as BoardStore from "../../src/stores/board.ts";
import * as DrawingStore from "../../src/stores/drawing.ts";
import * as LayoutStore from "../../src/stores/layout.ts";
import * as Remembered from "../../src/stores/remembered.ts";
import * as SelectionStore from "../../src/stores/selection.ts";
import { askForDetails } from "../../src/view-details.ts";
import { framedView } from "../../src/view-frames.ts";
import initiative from "../../src/views/initiative.ts";
import { register } from "../../src/views.ts";
import type { ViewModule } from "../../src/views.ts";

vi.mock("../../src/page.tsx", () => ({ drawRowValues: () => {} }));
vi.mock("../../src/place.ts", () => ({ keepPlace: () => {} }));
vi.mock("../../src/redraw.ts", () => ({
  redraw: () => {},
  requestRedraw: () => {},
}));
vi.mock("../../src/server.ts", () => ({
  getJson: vi.fn(() => new Promise(() => {})),
}));

const ARRANGEMENTS: Arrangement[] = ["phone", "narrow", "desk"];
const STORED = "agent-board.initiative-folds";

/* Another view that starts folded, with a group that starts open. */
const other: ViewModule = {
  name: "other",
  folds: "agent-board.other-folds",
  startsFolded: true,
  summary: () => ({}),
  model: (_summary, _detail, folds) => ({
    title: "Other",
    count: 1,
    empty: "",
    rows: [
      {
        key: "group",
        rowMark: "group",
        foldable: true,
        open: folds.open("group", true),
        defaultOpen: true,
      },
    ],
  }),
  draw: () => null as unknown as VNode,
};

register(initiative);
register(other);

const SESSION: Session = {
  id: "s",
  needsYou: 0,
  live: true,
  controllable: false,
  items: [],
  views: ["initiative"],
  initiative: {
    slug: "made-up",
    stamp: "1",
    total: 2,
    counts: { completed: 1, pending: 1 },
    current: null,
    currentCount: 0,
    problem: null,
  },
};

let storage: Map<string, string>;

beforeEach(() => {
  storage = new Map();
  vi.stubGlobal("window", {
    localStorage: {
      getItem: (key: string) => storage.get(key) ?? null,
      setItem: (key: string, value: string) => storage.set(key, value),
      removeItem: (key: string) => storage.delete(key),
    },
  });
  vi.stubGlobal("document", { hidden: false });
  vi.mocked(getJson).mockClear();
  BoardStore.sessions.value = [SESSION];
  BoardStore.detailRequest.value = null;
  SelectionStore.sid.value = SESSION.id;
  SelectionStore.place.value = "initiative";
  DrawingStore.lists.value = {} as typeof DrawingStore.lists.value;
  readStoredFolds();
});

afterEach(() => vi.unstubAllGlobals());

function isOpen(view: ViewModule, key = "section"): boolean | undefined {
  const row = framedView(SESSION, view)!.rows.find((one) => one.key === key);
  return row && "open" in row ? row.open : undefined;
}

function openIn(view: ViewModule): Arrangement[] {
  return ARRANGEMENTS.filter((arrangement) => {
    LayoutStore.arrangement.value = arrangement;
    return isOpen(view);
  });
}

/* The user presses the head, or the row `key`. */
function press(
  view: ViewModule,
  arrangement: Arrangement,
  key = "section",
): void {
  LayoutStore.arrangement.value = arrangement;
  changeFold(SESSION.id, view, key, !isOpen(view, key), {} as Element);
}

function store(open: boolean): void {
  storage.set(STORED, JSON.stringify([["made-up", { section: open }]]));
  readStoredFolds();
}

function asksAt(arrangement: Arrangement, place: Place): boolean {
  vi.mocked(getJson).mockClear();
  BoardStore.detailRequest.value = null;
  LayoutStore.arrangement.value = arrangement;
  SelectionStore.place.value = place;
  askForDetails();
  return vi.mocked(getJson).mock.calls.length > 0;
}

test("the initiative starts open where one pane is in sight, and folded elsewhere", () => {
  assert.deepStrictEqual(openIn(initiative), ["phone"]);
});

test("another view that starts folded does so in every arrangement", () => {
  assert.deepStrictEqual(openIn(other), []);
});

test("a stored choice wins in every arrangement", () => {
  store(true);
  assert.deepStrictEqual(openIn(initiative), ARRANGEMENTS);
  store(false);
  assert.deepStrictEqual(openIn(initiative), []);
});

test("unfolded at the desk, then folded and unfolded on a phone, the initiative is open everywhere", () => {
  press(initiative, "desk");
  press(initiative, "phone");
  assert.deepStrictEqual(openIn(initiative), []);
  press(initiative, "phone");
  assert.deepStrictEqual(openIn(initiative), ARRANGEMENTS);
  readStoredFolds();
  assert.deepStrictEqual(openIn(initiative), ARRANGEMENTS);
});

test("unfolded and folded back at the desk, the initiative is folded everywhere", () => {
  press(initiative, "desk");
  press(initiative, "desk");
  assert.deepStrictEqual(openIn(initiative), []);
  readStoredFolds();
  assert.deepStrictEqual(openIn(initiative), []);
});

test("the choice is stored as whether the head is open, under the initiative's name", () => {
  press(initiative, "phone");
  assert.strictEqual(storage.get(STORED), '[["made-up",{"section":false}]]');
  press(initiative, "phone");
  assert.strictEqual(storage.get(STORED), '[["made-up",{"section":true}]]');
});

test("any other fold set back to its default is no longer stored", () => {
  for (const key of ["section", "group"]) {
    if (key === "group") press(other, "phone");
    const before = storage.get(other.folds!) ?? "[]";
    press(other, "phone", key);
    assert.notStrictEqual(storage.get(other.folds!), before, key);
    press(other, "phone", key);
    assert.strictEqual(storage.get(other.folds!), before, key);
  }
});

test("another arrangement alone stores no choice", () => {
  openIn(initiative);
  assert.strictEqual(storage.size, 0);
  assert.deepStrictEqual(Remembered.folds.value.initiative, []);
});

test("where one pane is in sight, the plan is asked for at the place Initiative alone", () => {
  assert.strictEqual(asksAt("phone", "items"), false);
  assert.strictEqual(asksAt("phone", "initiative"), true);
  store(true);
  assert.strictEqual(asksAt("phone", "items"), false);
  store(false);
  assert.strictEqual(asksAt("phone", "initiative"), false);
});

test("elsewhere the plan is asked for while the head is open, at any place", () => {
  for (const arrangement of ["narrow", "desk"] as const) {
    store(false);
    assert.strictEqual(asksAt(arrangement, "initiative"), false, arrangement);
    store(true);
    assert.strictEqual(asksAt(arrangement, "items"), true, arrangement);
  }
});
