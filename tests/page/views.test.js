"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const {
  register,
  registered,
  compose,
  rowMark,
  folds,
  readFolds,
  foldsText,
  chosenFolds,
  toggled,
} = require(path.join(__dirname, "..", "..", "views.js"));

function view(name, more = {}) {
  return {
    name,
    summary: () => null,
    model: () => ({ rows: [] }),
    draw: () => null,
    ...more,
  };
}

const names = (views) => views.map((module) => module.name);

test("a registered module is listed, and the list is a copy", () => {
  const module = view("listed");

  register(module);
  registered().length = 0;

  assert.ok(registered().includes(module));
});

test("a second module of one name is refused", () => {
  register(view("twice"));

  assert.throws(() => register(view("twice")), /two view modules.*'twice'/);
  assert.strictEqual(
    registered().filter((module) => module.name === "twice").length,
    1,
  );
});

test("a module without a required member is refused, naming the member", () => {
  for (const member of ["name", "summary", "model", "draw"]) {
    const module = view(`lacks-${member}`);
    delete module[member];

    assert.throws(() => register(module), new RegExp(`'${member}'`), member);
    assert.ok(!registered().includes(module), member);
  }
  assert.throws(() => register(view("")), /'name'/);
  assert.throws(
    () => register(view("no-function", { draw: "li" })),
    /function 'draw'/,
  );
});

test("the modules of a session come in the order it names them", () => {
  const all = [view("first"), view("second"), view("third")];

  assert.deepStrictEqual(names(compose({ views: ["third", "first"] }, all)), [
    "third",
    "first",
  ]);
});

test("a name without a module is ignored", () => {
  const all = [view("known")];

  assert.deepStrictEqual(names(compose({ views: ["newer", "known"] }, all)), [
    "known",
  ]);
});

test("a session without views has no modules", () => {
  for (const session of [null, {}, { views: [] }, { views: "known" }]) {
    assert.deepStrictEqual(compose(session, [view("known")]), []);
  }
});

test("a row's mark is of all its fields but the mark", () => {
  const row = { key: "a", title: "A", runs: [{ state: "queued" }] };
  const mark = rowMark(row);

  assert.strictEqual(rowMark({ ...row, rowMark: mark }), mark);
  assert.notStrictEqual(rowMark({ ...row, title: "B" }), mark);
  assert.notStrictEqual(
    rowMark({ ...row, runs: [{ state: "running" }] }),
    mark,
  );
});

test("a fold is as chosen, else as it is by default", () => {
  const chosen = folds({ opened: true, closed: false });

  assert.strictEqual(chosen.open("opened", false), true);
  assert.strictEqual(chosen.open("closed", true), false);
  assert.strictEqual(chosen.open("untouched", true), true);
  assert.strictEqual(chosen.open("untouched", false), false);
});

test("only what differs from the default is remembered", () => {
  const opened = toggled([], "scope", "section", false);
  assert.deepStrictEqual(chosenFolds(opened, "scope"), { section: true });
  assert.deepStrictEqual(chosenFolds(opened, "other"), {});
  assert.deepStrictEqual(toggled(opened, "scope", "section", false), []);

  const folded = toggled([], "scope", "phase/1", true);
  assert.deepStrictEqual(chosenFolds(folded, "scope"), { "phase/1": false });
  assert.deepStrictEqual(toggled(folded, "scope", "phase/1", true), []);
});

test("the 50 scopes used last are remembered", () => {
  let memory = [];
  for (let n = 1; n <= 50; n++) {
    memory = toggled(memory, `s${n}`, "section", false);
  }
  memory = toggled(memory, "s1", "completed", false);
  memory = toggled(memory, "s51", "section", false);
  assert.strictEqual(memory.length, 50);
  assert.deepStrictEqual(chosenFolds(memory, "s2"), {});
  assert.deepStrictEqual(chosenFolds(memory, "s1"), {
    section: true,
    completed: true,
  });
  assert.deepStrictEqual(readFolds(foldsText(memory)), memory);
});

test("a stored value of an unknown shape is as none", () => {
  for (const stored of [
    null,
    "",
    "{",
    '"text"',
    "{}",
    "[1]",
    '[["scope"]]',
    '[["scope",{"section":"yes"}]]',
    '[[1,{"section":true}]]',
  ]) {
    assert.deepStrictEqual(readFolds(stored), [], String(stored));
  }
});
