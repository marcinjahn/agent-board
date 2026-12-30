import assert from "node:assert";
import { describe, test } from "vitest";

import { readFragment, writeFragment } from "../../src/rules/fragment.ts";
import type { Address } from "../../src/rules/fragment.ts";
import {
  decide,
  entryState,
  isBack,
  isKnownState,
  readEntry,
  readPosition,
  sightAt,
  whileGoingBack,
} from "../../src/rules/page-history.ts";
import type {
  Entry,
  Happening,
  Overlay,
} from "../../src/rules/page-history.ts";
import type { Arrangement } from "../../src/rules/page-layout.ts";

function address(fragment: string): Address {
  const named = readFragment(fragment);
  assert.ok(named);
  return named;
}

type Kept = { fragment: string; state: unknown };

/* A browser tab in which the page was opened at `fragment`, after an entry that is not the page's.
   It does what the rule says, as the page has to. */
class Tab {
  arrangement: Arrangement;
  entries: Kept[];
  at = 0;
  over: readonly Overlay[] = [];

  constructor(arrangement: Arrangement, fragment = "") {
    this.arrangement = arrangement;
    this.entries = [{ fragment, state: null }];
  }

  get current(): Kept {
    return this.entries[this.at];
  }

  /* What the entry says is in sight, as `<fragment> <overlays>`. */
  seen(at = this.at): string {
    const { fragment, state } = this.entries[at];
    const sight = sightAt(fragment, state);
    return [writeFragment(sight.address), ...sight.over].join(" ");
  }

  /* All that going back shows, from the current entry to the first. */
  way(): string[] {
    return this.entries
      .slice(0, this.at + 1)
      .map((_entry, at) => this.seen(at))
      .reverse();
  }

  does(happening: Happening): this {
    if (happening.what === "closed")
      this.over = this.over.filter((over) => over !== happening.over);
    const step = decide({
      arrangement: this.arrangement,
      entry: readEntry(this.current.state),
      sight: { ...sightAt(this.current.fragment, null), over: this.over },
      happening,
    });
    if (step.do === "nothing") return this;
    if (step.do === "back") {
      this.go(-step.by);
      return step.then ? this.does(step.then) : this;
    }
    if (step.do === "forward") return this.go(1);
    const position = this.at + (step.do === "push" ? 1 : 0);
    const kept = {
      fragment: writeFragment(step.address),
      state: structuredClone(entryState(step.entry, position)),
    };
    if (step.do === "push") this.entries.splice(++this.at, Infinity, kept);
    else this.entries[this.at] = kept;
    return this.arrive();
  }

  go(by: number): this {
    this.at += by;
    assert.ok(this.at >= 0, "the page went back past its first entry");
    return this.arrive();
  }

  arrive(): this {
    this.over = sightAt(this.current.fragment, this.current.state).over;
    return this;
  }

  turn(arrangement: Arrangement): this {
    this.arrangement = arrangement;
    return this.does({ what: "arranged" });
  }
}

const enter = (to: string): Happening => ({
  what: "entered",
  address: address(to),
});
const change = (to: string): Happening => ({
  what: "switched",
  address: address(to),
});
const correct = (to: string): Happening => ({
  what: "corrected",
  address: readFragment(to),
});
const start = (to: string): Happening => ({
  what: "started",
  address: address(to),
});
const open = (over: Overlay): Happening => ({ what: "opened", over });
const close = (over: Overlay): Happening => ({ what: "closed", over });
const LEFT: Happening = { what: "left" };

test("a whole way on a phone makes no entry twice and ends outside the page", () => {
  const tab = new Tab("phone");
  tab.does(enter("a"));
  assert.deepStrictEqual(tab.way(), ["a", ""]);
  tab.does(open("sheet"));
  assert.deepStrictEqual(tab.way(), ["a sheet", "a", ""]);
  tab.go(-1);
  tab.does(change("a/control"));
  assert.deepStrictEqual(tab.way(), ["a/control", ""]);
  tab.does(open("settings"));
  assert.deepStrictEqual(tab.way(), ["a/control settings", "a/control", ""]);
  tab.go(-1);
  assert.strictEqual(tab.seen(), "a/control");
  tab.go(-1);
  assert.strictEqual(tab.seen(), "");
  assert.strictEqual(tab.at, 0);
});

describe("with one pane in sight", () => {
  test("another session or place takes the place of the open one", () => {
    const tab = new Tab("phone").does(enter("a")).does(change("a/initiative"));
    assert.deepStrictEqual(tab.does(change("b")).way(), ["b", ""]);
  });

  test("a tapped notice makes no entry, also from the list", () => {
    const tab = new Tab("phone").does(change("a"));
    assert.deepStrictEqual(tab.way(), ["a"]);
    assert.deepStrictEqual(tab.does(LEFT).way(), [""]);
  });

  test("a tapped notice closes what lies over the page first", () => {
    const tab = new Tab("phone").does(enter("a")).does(open("settings"));
    assert.deepStrictEqual(tab.does(change("b")).way(), ["b", ""]);
  });

  test("the arrow goes back where the list lies below", () => {
    const tab = new Tab("phone").does(enter("a")).does(LEFT);
    assert.deepStrictEqual(tab.way(), [""]);
    assert.strictEqual(tab.entries.length, 2);
  });

  test("the arrow turns an address that was opened directly into the list", () => {
    const tab = new Tab("phone", "a/control").does(LEFT);
    assert.deepStrictEqual(tab.way(), [""]);
    assert.strictEqual(tab.entries.length, 1);
  });

  test("a session that is gone leads to the list, which is not there twice", () => {
    const tab = new Tab("phone").does(enter("a")).does(correct(""));
    assert.deepStrictEqual(tab.way(), [""]);
  });

  test("a started session takes the place of the form", () => {
    const tab = new Tab("phone").does(open("form")).does(start("starting:x"));
    assert.deepStrictEqual(tab.way(), ["starting:x", ""]);
  });

  test("a session started from a form without an entry adds none, and the arrow leads to the list", () => {
    const tab = new Tab("phone").does(start("starting:x"));
    assert.deepStrictEqual(tab.way(), ["starting:x"]);
    assert.deepStrictEqual(tab.does(LEFT).way(), [""]);
  });

  test("a session entered with something over the list takes over its entry", () => {
    const tab = new Tab("phone").does(open("form")).does(enter("a"));
    assert.deepStrictEqual(tab.way(), ["a", ""]);
    const deeper = new Tab("phone").does(open("form")).does(open("settings"));
    assert.deepStrictEqual(deeper.does(enter("a")).way(), ["a", ""]);
  });
});

describe("side by side", () => {
  const arrangement = "desk";

  test("a switch of the session makes no entry", () => {
    const tab = new Tab(arrangement, "a").does(enter("b")).does(change("c"));
    assert.deepStrictEqual(tab.way(), ["c"]);
  });

  test("going back closes what lies over the page", () => {
    const tab = new Tab(arrangement, "a").does(open("settings"));
    assert.deepStrictEqual(tab.way(), ["a settings", "a"]);
  });

  test("the entry of the form is taken back before the started session replaces the address", () => {
    const happening = start("starting:x");
    assert.deepStrictEqual(
      decide({
        arrangement,
        entry: ["form"],
        sight: { address: address("a"), over: ["form"] },
        happening,
      }),
      {
        do: "back",
        by: 1,
        then: { what: "switched", address: address("starting:x") },
      },
    );
    const tab = new Tab(arrangement, "a").does(open("form")).does(happening);
    assert.deepStrictEqual(tab.way(), ["starting:x"]);
  });

  test("an entry made for a session on a phone is taken back", () => {
    const tab = new Tab("phone").does(enter("a")).turn(arrangement);
    assert.deepStrictEqual(tab.way(), ["a"]);
  });

  test("what lies over the page outlasts a change of the arrangement", () => {
    const tab = new Tab("phone").does(enter("a")).does(open("settings"));
    tab.turn(arrangement);
    assert.strictEqual(tab.seen(), "a settings");
    tab.go(-1).turn(arrangement);
    assert.deepStrictEqual(tab.way(), ["a"]);
  });
});

test("a session that goes on under another id keeps its entry and what lies over it", () => {
  const tab = new Tab("phone").does(enter("a")).does(open("settings"));
  tab.does(correct("b"));
  assert.strictEqual(tab.seen(), "b settings");
  assert.strictEqual(tab.entries.length, 3);
});

test("what is open is not opened again", () => {
  const tab = new Tab("phone").does(open("settings")).does(open("settings"));
  assert.deepStrictEqual(tab.way(), [" settings", ""]);
});

test("what opens in the place of something closed takes over its entry", () => {
  const tab = new Tab("phone", "a").does(open("sheet"));
  tab.over = [];
  assert.deepStrictEqual(tab.does(open("settings")).way(), ["a settings", "a"]);
});

test("closing takes back the entry only while it is the current one", () => {
  const tab = new Tab("phone").does(enter("a")).does(open("settings"));
  tab.does(open("sheet"));
  assert.deepStrictEqual(
    decide({
      arrangement: "phone",
      entry: readEntry(tab.current.state),
      sight: { address: address("a"), over: ["sheet"] },
      happening: close("settings"),
    }),
    { do: "nothing" },
  );
  assert.strictEqual(tab.does(close("sheet")).seen(), "a settings");
  assert.strictEqual(tab.does(close("settings")).seen(), "a");
});

test("a form that returns after a failed start makes no entry, nor does closing it take one", () => {
  const tab = new Tab("phone").does(open("form")).does(close("form"));
  tab.does({ what: "formReturned" });
  tab.over = ["form"];
  assert.deepStrictEqual(tab.way(), [""]);
  assert.deepStrictEqual(tab.does(close("form")).way(), [""]);
});

describe("a row opened by itself", () => {
  test.each<[Arrangement, string[]]>([
    ["phone", ["a", ""]],
    ["desk", ["a"]],
  ])(
    "by a press has one entry over the session, which closing takes back: %s",
    (arrangement, session) => {
      const start = () =>
        arrangement === "phone"
          ? new Tab(arrangement).does(enter("a"))
          : new Tab(arrangement, "a");
      const tab = start().does(open("opened"));
      assert.deepStrictEqual(tab.way(), ["a opened", ...session]);
      assert.deepStrictEqual(tab.does(close("opened")).way(), session);
      assert.deepStrictEqual(
        start().does(open("opened")).go(-1).way(),
        session,
      );
    },
  );

  test("by a tapped notice has no entry, and closing it changes none", () => {
    const tab = new Tab("phone").does(enter("a")).does(change("b"));
    tab.over = ["opened"];
    assert.deepStrictEqual(tab.does(close("opened")).way(), ["b", ""]);
  });

  test("gives its entry back when another session or place comes on screen", () => {
    for (const to of ["b", "a/initiative"]) {
      const tab = new Tab("phone").does(enter("a")).does(open("opened"));
      assert.deepStrictEqual(tab.does(change(to)).way(), [to, ""]);
    }
  });

  test("is followed by the list when its session is gone or left", () => {
    for (const happening of [correct(""), LEFT]) {
      const tab = new Tab("phone").does(enter("a")).does(open("opened"));
      assert.deepStrictEqual(tab.does(happening).way(), [""]);
    }
  });
});

describe("an entry of the deploys, which has an address of its own", () => {
  const openEntry: Happening = {
    what: "opened",
    over: "opened",
    address: address("deploys/7"),
  };
  const closeEntry: Happening = {
    what: "closed",
    over: "opened",
    address: address("deploys"),
  };

  test.each<[Arrangement, string[]]>([
    ["phone", ["deploys", ""]],
    ["desk", ["deploys"]],
  ])(
    "is one entry over the deploys, which closing takes back: %s",
    (arrangement, deploys) => {
      const start = () =>
        arrangement === "phone"
          ? new Tab(arrangement).does(enter("deploys"))
          : new Tab(arrangement, "a").does(enter("deploys"));
      const tab = start().does(openEntry);
      assert.deepStrictEqual(tab.way(), ["deploys/7 opened", ...deploys]);
      assert.deepStrictEqual(tab.does(closeEntry).way(), deploys);
      assert.deepStrictEqual(start().does(openEntry).go(-1).way(), deploys);
    },
  );

  test("opened by its address alone, closes to the deploys without a new entry", () => {
    const tab = new Tab("phone", "deploys/7");
    tab.over = ["opened"];
    assert.deepStrictEqual(tab.does(closeEntry).way(), ["deploys"]);
    assert.strictEqual(tab.entries.length, 1);
  });

  test("gives its entry back when a session comes on screen", () => {
    const tab = new Tab("phone").does(enter("deploys")).does(openEntry);
    assert.deepStrictEqual(tab.does(change("a")).way(), ["a", ""]);
  });
});

test("no way through the page shows the same thing twice or goes back past its start", () => {
  const happenings: Happening[] = [
    enter("a"),
    change("b"),
    change("b/control"),
    correct(""),
    open("settings"),
    open("sheet"),
    open("form"),
    open("opened"),
    start("starting:x"),
    LEFT,
  ];
  const steps: ((tab: Tab) => void)[] = [
    ...happenings.map((happening) => (tab: Tab) => void tab.does(happening)),
    (tab) => {
      const top = tab.over.at(-1);
      if (top) tab.does(close(top));
    },
    (tab) => {
      if (tab.at) tab.go(-1);
    },
  ];
  const walk = (path: number[]): void => {
    for (const arrangement of ["phone", "desk"] as const) {
      const tab = new Tab(arrangement);
      for (const step of path) steps[step](tab);
      const way = tab.way();
      assert.deepStrictEqual(
        way,
        [...new Set(way)],
        `${arrangement}: ${path.join()}`,
      );
    }
    if (path.length < 4) steps.forEach((_step, next) => walk([...path, next]));
  };
  walk([]);
});

describe("what is in sight", () => {
  test("follows from the address and the entry alone, and is the same when worked out again", () => {
    const state = structuredClone(
      entryState(["session", "settings", "sheet"], 3),
    );
    const sight = sightAt("#a/control", state);
    assert.deepStrictEqual(sight, {
      address: address("a/control"),
      over: ["settings", "sheet"],
    });
    assert.deepStrictEqual(sightAt("#a/control", state), sight);
  });

  test.each([
    null,
    "settings",
    { entry: ["settings"] },
    { page: "other", entry: ["settings"] },
    { page: "agent-board", entry: "settings" },
    { page: "agent-board", entry: ["unknown"] },
    { page: "agent-board", entry: ["settings", "session"] },
  ])("an entry the page did not make has nothing over it: %j", (state) => {
    assert.deepStrictEqual(readEntry(state), []);
    assert.deepStrictEqual(sightAt("", state), { address: null, over: [] });
    assert.strictEqual(isKnownState(state), false);
  });

  test("an entry that the page has been at is known, also with nothing over it", () => {
    assert.strictEqual(isKnownState(structuredClone(entryState([], 0))), true);
    assert.deepStrictEqual(readEntry(entryState([], 0)), []);
  });
});

describe("the way that the reader went", () => {
  const at = (position: number | null) =>
    readPosition(structuredClone(entryState([], position)));

  test("is back only to an entry with a lower position", () => {
    assert.strictEqual(isBack(at(2), at(1)), true);
    assert.strictEqual(isBack(at(4), at(0)), true);
    assert.strictEqual(isBack(at(1), at(2)), false);
    assert.strictEqual(isBack(at(1), at(1)), false);
  });

  test.each([
    null,
    { page: "agent-board", entry: [] },
    { page: "agent-board", entry: [], position: "1" },
    { page: "other", entry: [], position: 1 },
  ])("is not known for an entry without a position: %j", (state) => {
    assert.strictEqual(readPosition(state), null);
    assert.strictEqual(isBack(at(2), readPosition(state)), false);
    assert.strictEqual(isBack(readPosition(state), at(0)), false);
  });
});

describe("coming back to an entry", () => {
  const cameBack = (
    arrangement: Arrangement,
    entry: Entry,
    over: Overlay[] = [],
  ) =>
    decide({
      arrangement,
      entry,
      sight: { address: address("a"), over },
      happening: { what: "cameBack", at: address("a") },
    });

  test.each<[Arrangement, Entry]>([
    ["phone", ["session", "form"]],
    ["phone", ["session", "sheet"]],
    ["phone", ["session", "opened"]],
    ["desk", ["opened"]],
    ["phone", ["settings"]],
    ["desk", ["settings"]],
    ["desk", ["sheet"]],
    ["desk", ["session", "settings"]],
    ["phone", ["settings", "sheet"]],
  ])("goes on to the one beneath what is closed: %s %j", (arrangement, entry) =>
    assert.deepStrictEqual(cameBack(arrangement, entry), {
      do: "back",
      by: 1,
      then: { what: "steppedOver", entry, address: address("a") },
    }),
  );

  test.each<[string, Entry, Overlay[]]>([
    ["what it was made for is still open", ["form"], ["form"]],
    ["nothing lay over the page", [], []],
    ["it is the session's own", ["session"], []],
  ])("stays where %s", (_name, entry, over) => {
    assert.deepStrictEqual(cameBack("phone", entry, over), { do: "nothing" });
  });

  test("returns from an entry beneath that shows another session", () => {
    const entry: Entry = ["settings"];
    const beneath = (fragment: string) =>
      decide({
        arrangement: "desk",
        entry: [],
        sight: { address: address(fragment), over: [] },
        happening: { what: "steppedOver", entry, address: address("a") },
      });
    assert.deepStrictEqual(beneath("a/control"), { do: "nothing" });
    assert.deepStrictEqual(beneath("b"), { do: "forward", entry });
  });

  test("goes on from the entry beneath only if what that one was made for is closed too", () => {
    const beneath = (fragment: string, over: Overlay[]) =>
      decide({
        arrangement: "desk",
        entry: ["form"],
        sight: { address: address(fragment), over },
        happening: {
          what: "steppedOver",
          entry: ["form", "sheet"],
          address: address("a"),
        },
      });
    assert.deepStrictEqual(beneath("a/control", []), {
      do: "back",
      by: 1,
      then: {
        what: "steppedOver",
        entry: ["form"],
        address: address("a/control"),
      },
    });
    assert.deepStrictEqual(beneath("a", ["form"]), { do: "nothing" });
    assert.deepStrictEqual(beneath("b", []), {
      do: "forward",
      entry: ["form", "sheet"],
    });
  });
});

test("nothing that happens while the page is going back adds an entry afterwards", () => {
  const happenings: Happening[] = [
    enter("a"),
    change("b"),
    correct("c"),
    correct(""),
    start("starting:x"),
    open("settings"),
    close("form"),
    { what: "formReturned" },
    LEFT,
    { what: "arranged" },
  ];
  for (const waiting of [null, ...happenings])
    for (const happening of happenings) {
      const next = whileGoingBack(
        waiting && whileGoingBack(null, waiting),
        happening,
      );
      if (!next) continue;
      for (const arrangement of ["phone", "desk"] as const)
        for (const at of [null, address("a")])
          assert.notStrictEqual(
            decide({
              arrangement,
              entry: [],
              sight: { address: at, over: [] },
              happening: next,
            }).do,
            "push",
          );
    }
});
