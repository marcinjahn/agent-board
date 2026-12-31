import { describe, expect, it } from "vitest";

import { newsOf } from "../../src/rules/arrivals.ts";
import type { Block, Drawing, Sign } from "../../src/rules/arrivals.ts";

const row = (key: string, group = "open", area = "items"): Block => ({
  key,
  area,
  group,
});

const mark = (owner: string, value: string): Sign => ({
  key: owner + "/mark",
  area: "items",
  owner,
  value,
  counted: null,
});

const count = (owner: string, counted: number): Sign => ({
  key: owner + "/count",
  area: "items",
  owner,
  value: String(counted),
  counted,
});

function drawing(
  blocks: Block[],
  signs: Sign[] = [],
  areas: Record<string, string> = { items: "session-one" },
): Drawing {
  return { areas: new Map(Object.entries(areas)), blocks, signs };
}

function nothingNew(before: Drawing, after: Drawing) {
  const news = newsOf(before, after);
  expect([...news.arrived]).toEqual([]);
  expect([...news.changed]).toEqual([]);
  expect([...news.grew]).toEqual([]);
}

describe("what a drawing brings", () => {
  it("tells a row that came", () => {
    const news = newsOf(drawing([row("a")]), drawing([row("b"), row("a")]));
    expect([...news.arrived]).toEqual([["b", "new"]]);
  });

  it("counts a row that moved to another group as arrived there", () => {
    const news = newsOf(
      drawing([row("a", "open")]),
      drawing([row("a", "waiting")]),
    );
    expect([...news.arrived]).toEqual([["a", "moved"]]);
  });

  it("tells a changed mark", () => {
    const news = newsOf(
      drawing([row("a")], [mark("a", "idle")]),
      drawing([row("a")], [mark("a", "done")]),
    );
    expect([...news.changed]).toEqual(["a/mark"]);
    expect([...news.grew]).toEqual([]);
  });

  it("tells a count that grew from one that fell", () => {
    const before = drawing(
      [row("a"), row("b")],
      [count("a", 1), count("b", 3)],
    );
    const after = drawing([row("a"), row("b")], [count("a", 2), count("b", 2)]);
    const news = newsOf(before, after);
    expect([...news.grew]).toEqual(["a/count"]);
    expect([...news.changed]).toEqual(["b/count"]);
  });

  it("takes a count that appears on a row for one that grew", () => {
    const news = newsOf(
      drawing([row("a")]),
      drawing([row("a")], [count("a", 1)]),
    );
    expect([...news.grew]).toEqual(["a/count"]);
  });

  it("leaves the signs of a row that has just come alone", () => {
    const news = newsOf(
      drawing([]),
      drawing([row("a")], [mark("a", "idle"), count("a", 2)]),
    );
    expect([...news.changed]).toEqual([]);
    expect([...news.grew]).toEqual([]);
  });
});

describe("what a drawing takes away", () => {
  it("tells a row that is gone", () => {
    const news = newsOf(drawing([row("a"), row("b")]), drawing([row("b")]));
    expect([...news.left]).toEqual(["a"]);
  });

  it("does not take a row that moved to another group for one that left", () => {
    const news = newsOf(
      drawing([row("a", "open")]),
      drawing([row("a", "finished")]),
    );
    expect([...news.left]).toEqual([]);
  });

  it.each([
    ["at the first drawing", {}],
    ["after a switch or a search", { items: "session-two" }],
  ])("tells none %s", (_, was: Record<string, string>) => {
    const news = newsOf(drawing([row("a")], [], was), drawing([]));
    expect([...news.left]).toEqual([]);
  });

  it("tells none of an area that is no longer on screen", () => {
    const news = newsOf(drawing([row("a")]), drawing([], [], {}));
    expect([...news.left]).toEqual([]);
  });
});

describe("a mark that changes its colour", () => {
  const toned = (tone: string): Sign => ({ ...mark("a", "bell"), tone });
  const changed = (was: string, is: string) => [
    ...newsOf(
      drawing([row("a")], [toned(was)]),
      drawing([row("a")], [toned(is)]),
    ).changed,
  ];

  it("is no change from amber to grey", () => {
    expect(changed("grouped-mark needs", "grouped-mark idle")).toEqual([]);
  });

  it("is a change between other colours", () => {
    expect(changed("grouped-mark idle", "grouped-mark needs")).toEqual([
      "a/mark",
    ]);
  });
});

describe("what counts as nothing new", () => {
  const rows = [row("a"), row("b")];
  const signs = [mark("a", "done"), count("b", 2)];

  it("at the first drawing", () => {
    nothingNew(drawing([], [], {}), drawing(rows, signs));
  });

  it.each([
    ["the first live read after the kept board", "kept", "ready"],
    ["a switch of session", "session-one", "session-two"],
    ["coming back to a place", "shown 1", "shown 3"],
    ["a search typed", "query=", "query=fix"],
    ["a search cleared", "query=fix", "query="],
    ["a fold, group or rail opened", "open=", "open=finished"],
    ["a change of arrangement", "desk", "phone"],
  ])("at %s", (_, was, is) => {
    nothingNew(
      drawing([row("a")], [mark("a", "idle"), count("b", 1)], { items: was }),
      drawing(rows, signs, { items: is }),
    );
  });

  it("in an area that was not on screen, whatever else was", () => {
    const news = newsOf(
      drawing([], [], { sessions: "" }),
      drawing([row("a"), row("tab", "sessions", "sessions")], [], {
        sessions: "",
        items: "session-one",
      }),
    );
    expect([...news.known]).toEqual(["sessions"]);
    expect([...news.arrived]).toEqual([["tab", "new"]]);
  });
});
