"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const ItemRules = require(path.join(__dirname, "..", "..", "item-rules.js"));
const {
  commandBlocks,
  shownBlocks,
  idControl,
  blockControls,
  agentControl,
  isCopied,
  copyLabel,
  options,
  hasOption,
  searchText,
  freeText,
  isFinishedPr,
  pullRequests,
  byOrder,
  finishedAt,
  numbered,
  answerControl,
  answerDelivery,
  requestDelivery,
  handedBack,
  offersClose,
  isNotWatching,
} = ItemRules;

const SENTENCE =
  "This task is an item on a session board. Once you have done it and checked that it worked, mark it done there, with one line on what you did:";
const DONE = "sb done s a '<what you did>'";

const copied = ({ key, label, text }) => ({ key, label, text });

const BLOCKS = [
  { label: "On the host", text: "cd ~/x\n\tjj new  " },
  { text: "systemctl status" },
];

function action(overrides) {
  return {
    id: "a",
    kind: "action",
    title: "Update",
    status: "open",
    ...overrides,
  };
}

function pr(id, overrides) {
  return { id, kind: "pr", status: "open", prState: "open", ...overrides };
}

function all() {
  return true;
}

function ids(entries) {
  return entries.map((entry) => [entry.item.id, entry.n]);
}

test("well-formed blocks are read with their text unchanged", () => {
  assert.deepStrictEqual(commandBlocks(action({ commands: BLOCKS })), [
    { label: "On the host", text: "cd ~/x\n\tjj new  " },
    { label: "", text: "systemctl status" },
  ]);
});

test("a commands value that is no list gives no blocks", () => {
  for (const commands of [undefined, null, [], "ls", 3, { text: "ls" }]) {
    assert.deepStrictEqual(
      commandBlocks(action({ commands })),
      [],
      JSON.stringify(commands),
    );
  }
  for (const item of [null, undefined, "item", 1]) {
    assert.deepStrictEqual(commandBlocks(item), []);
  }
});

test("malformed entries are left out and a malformed label counts as none", () => {
  const commands = [
    null,
    "ls",
    7,
    [],
    {},
    { text: "" },
    { text: 4 },
    { text: null, label: "x" },
    { text: "one", label: 5 },
    { text: "two", label: null },
    { text: "three", label: "" },
    { text: "four", label: ["x"], other: true },
  ];
  assert.deepStrictEqual(
    commandBlocks(action({ commands })),
    ["one", "two", "three", "four"].map((text) => ({ label: "", text })),
  );
});

test("blocks are shown by status and kind", () => {
  for (const kind of ["action", "decision", "waiting", "deploy", "pr"]) {
    for (const [status, count] of [
      ["open", 2],
      [undefined, 2],
      ["done", 0],
      ["dropped", 0],
    ]) {
      assert.strictEqual(
        shownBlocks({ kind, status, commands: BLOCKS }).length,
        count,
        `${kind} ${status}`,
      );
    }
  }
  assert.strictEqual(
    shownBlocks(action({ user: { done: true }, commands: BLOCKS })).length,
    2,
  );
  for (const prState of ["merged", "closed"]) {
    assert.deepStrictEqual(
      shownBlocks(pr("p", { prState, commands: BLOCKS })),
      [],
    );
    assert.strictEqual(
      shownBlocks(action({ prState, commands: BLOCKS })).length,
      2,
    );
  }
  assert.deepStrictEqual(shownBlocks(null), []);
});

test("each control has its own key and copies its own text", () => {
  const item = action({ commands: BLOCKS });
  assert.strictEqual(idControl(item).key, "id-a");
  assert.strictEqual(idControl(item).text, "a");
  assert.deepStrictEqual(blockControls(item).map(copied), [
    { key: "cmd-a-0", label: "On the host", text: "cd ~/x\n\tjj new  " },
    { key: "cmd-a-1", label: "", text: "systemctl status" },
  ]);
  assert.strictEqual(
    agentControl(item, { link: null, doneCommand: DONE }).key,
    "copy-a",
  );
  assert.deepStrictEqual(blockControls(action({ status: "done" })), []);
});

test("a block's index is its place among the blocks drawn", () => {
  const item = action({ commands: [null, { text: "" }, { text: "ls" }] });
  assert.deepStrictEqual(blockControls(item).map(copied), [
    { key: "cmd-a-0", label: "", text: "ls" },
  ]);
});

test("only the control that was copied reads Copied", () => {
  const controls = ["a", "a-0"].flatMap((id) => {
    const item = action({ id, commands: BLOCKS });
    return [
      idControl(item),
      agentControl(item, { link: null, doneCommand: DONE }),
      ...blockControls(item),
    ];
  });
  assert.strictEqual(new Set(controls.map((c) => c.key)).size, controls.length);
  for (const one of controls) {
    assert.deepStrictEqual(
      controls.filter((control) => isCopied(one.key, control)),
      [one],
    );
  }
  assert.deepStrictEqual(
    controls.filter((control) => isCopied(null, control)),
    [],
  );
});

test("a copy control reads Copied only while it is the one copied last", () => {
  const item = action({ commands: BLOCKS });
  const [named, unnamed] = blockControls(item);
  const id = idControl(item);
  const agent = agentControl(item, { link: null, doneCommand: DONE });
  const idName = "Copy this item's id, to name it to its session";
  for (const [control, idle, done] of [
    [id, { text: "a", name: idName }, { text: "Copied", name: "Copied" }],
    [
      named,
      { text: "Copy", name: "Copy: On the host" },
      { text: "Copied", name: "Copied" },
    ],
    [
      unnamed,
      { text: "Copy", name: "Copy command" },
      { text: "Copied", name: "Copied" },
    ],
    [
      agent,
      { text: "Copy for agent", name: null },
      { text: "Copied", name: null },
    ],
  ]) {
    assert.deepStrictEqual(copyLabel(null, control), idle);
    assert.deepStrictEqual(copyLabel("other", control), idle);
    assert.deepStrictEqual(copyLabel(control.key, control), done);
  }
});

test("an item has an option only at its place and as it was shown", () => {
  const item = { options: [{ label: "Yes", detail: "Now" }, { label: "No" }] };
  const [yes, no] = options(item);
  assert.ok(hasOption(item, 0, yes));
  assert.ok(hasOption(item, 1, no));
  assert.ok(!hasOption(item, 1, yes));
  assert.ok(!hasOption(item, 2, no));
  assert.ok(!hasOption({ options: [{ label: "Yes", detail: "Later" }] }, 0, yes));
  assert.ok(!hasOption({}, 0, yes));
});

test("options keep their places, whatever is stored", () => {
  assert.deepStrictEqual(
    options({
      options: [
        { label: "Yes", detail: "  Now\n" },
        null,
        "no",
        { label: { toString: null }, detail: 3 },
      ],
    }),
    [
      { label: "Yes", detail: "Now" },
      { label: "", detail: "" },
      { label: "", detail: "" },
      { label: "", detail: "3" },
    ],
  );
  for (const item of [{}, { options: "Yes" }, null]) {
    assert.deepStrictEqual(options(item), []);
  }
});

test("the agent prompt without blocks", () => {
  assert.strictEqual(
    agentControl(action(), { link: null, doneCommand: DONE }).text,
    ["Update", "", SENTENCE, DONE].join("\n"),
  );
  assert.strictEqual(
    agentControl(
      action({
        why: "  Because\nreasons\n",
        unblocks: "Release",
        note: "kept out",
        commands: [],
      }),
      { link: "https://example.com/1", doneCommand: DONE },
    ).text,
    [
      "Update",
      "",
      "  Because\nreasons\n",
      "Unblocks: Release",
      "https://example.com/1",
      "",
      SENTENCE,
      DONE,
    ].join("\n"),
  );
});

test("the agent prompt lists the shown blocks after the link", () => {
  assert.strictEqual(
    agentControl(action({ why: "Why", commands: BLOCKS }), {
      link: "https://example.com/1",
      doneCommand: DONE,
    }).text,
    [
      "Update",
      "",
      "Why",
      "https://example.com/1",
      "",
      "Commands:",
      "On the host",
      "cd ~/x\n\tjj new  ",
      "",
      "systemctl status",
      "",
      SENTENCE,
      DONE,
    ].join("\n"),
  );
  assert.strictEqual(
    agentControl(action({ commands: [{ text: "ls\n" }] }), {
      link: null,
      doneCommand: DONE,
    }).text,
    ["Update", "", "Commands:", "ls\n", "", SENTENCE, DONE].join("\n"),
  );
  assert.strictEqual(
    agentControl(action({ status: "done", commands: BLOCKS }), {
      link: null,
      doneCommand: DONE,
    }).text,
    ["Update", "", SENTENCE, DONE].join("\n"),
  );
});

test("the search looks through the item's texts, id, blocks, pull request and runs", () => {
  const text = searchText(
    {
      id: "Host-Update",
      title: "Title",
      why: "Why",
      unblocks: "Unblocks",
      note: "Note",
      linkLabel: "Label",
      user: { answer: "Answer" },
      status: "done",
      commands: BLOCKS,
      url: "https://github.com/example-org/repo/pull/12",
      runs: [null, { label: "Build", stage: "Prod" }],
    },
  );
  for (const term of [
    "host-update",
    "title",
    "why",
    "unblocks",
    "note",
    "label",
    "answer",
    "on the host",
    "jj new",
    "systemctl",
    "example-org/repo#12",
    "build prod",
  ]) {
    assert.ok(text.includes(term), term);
  }
});

test("free text loses white space at its ends only", () => {
  assert.strictEqual(freeText("\n  one\n\n  two \n"), "one\n\n  two");
  assert.strictEqual(freeText(null), "");
  assert.strictEqual(freeText(undefined), "");
  assert.strictEqual(freeText(12), "12");
});

test("nothing a stored board can hold makes a rule throw", () => {
  const hostile = { toString: 1, valueOf: 1 };
  const item = {
    id: 3,
    kind: "pr",
    title: hostile,
    why: hostile,
    unblocks: 2,
    note: [hostile],
    linkLabel: null,
    user: "me",
    order: hostile,
    resolvedAt: hostile,
    updatedAt: 5,
    commands: "ls",
  };
  for (const value of [item, {}, null, undefined, 4, "x"]) {
    commandBlocks(value);
    shownBlocks(value);
    idControl(value);
    blockControls(value);
    options(value);
    agentControl(value, { link: null, doneCommand: DONE });
    searchText(value);
    freeText(value === item ? hostile : value);
    isFinishedPr(value);
  }
  byOrder(item, {});
  finishedAt(item);
  pullRequests([null, item, item, 3], all);
  pullRequests([pr("a", { resolvedAt: hostile, prState: "merged" })], all);
  pullRequests(null, all);
});

test("every status and prState falls in one part with its mark", () => {
  const states = [
    "open",
    "draft",
    "approved",
    "changes_requested",
    "merged",
    "closed",
    "unknown",
    undefined,
  ];
  const table = {
    open: [null, null, null, null, "✓", "×", null, null],
    missing: [null, null, null, null, "✓", "×", null, null],
    done: ["✓", "✓", "✓", "✓", "✓", "×", "✓", "✓"],
    dropped: ["×", "×", "×", "×", "✓", "×", "×", "×"],
  };
  for (const [name, marks] of Object.entries(table)) {
    const status = name === "missing" ? undefined : name;
    states.forEach((prState, index) => {
      const item = pr("p", { status, prState });
      const mark = marks[index];
      const parts = pullRequests([item], all);
      const label = `${name} ${prState}`;
      assert.strictEqual(isFinishedPr(item), mark !== null, label);
      assert.deepStrictEqual(
        ids(parts.toMerge),
        mark === null ? [["p", 1]] : [],
        label,
      );
      assert.deepStrictEqual(
        ids(parts.finished),
        mark === null ? [] : [["p", mark]],
        label,
      );
    });
  }
});

test("those to merge are numbered by place among all of them", () => {
  const items = [
    action(),
    pr("c", { order: 3 }),
    pr("merged", { order: 0, prState: "merged" }),
    pr("b", { order: 1 }),
    pr("a", { order: 1 }),
  ];
  assert.deepStrictEqual(ids(pullRequests(items, all).toMerge), [
    ["a", 1],
    ["b", 2],
    ["c", 3],
  ]);
  const searched = pullRequests(items, (item) => item.id === "c");
  assert.deepStrictEqual(ids(searched.toMerge), [["c", 3]]);
  assert.deepStrictEqual(searched.finished, []);
});

test("the finished are ordered latest first, then by id", () => {
  const items = [
    pr("old", { prState: "merged", resolvedAt: "2026-01-01T00:00:00Z" }),
    pr("updated", { prState: "merged", updatedAt: "2026-03-01T00:00:00Z" }),
    pr("resolved", {
      prState: "closed",
      resolvedAt: "2026-02-01T00:00:00Z",
      updatedAt: "2026-04-01T00:00:00Z",
    }),
    pr("y", { status: "dropped" }),
    pr("x", { status: "done" }),
  ];
  assert.deepStrictEqual(ids(pullRequests(items, all).finished), [
    ["updated", "✓"],
    ["resolved", "×"],
    ["old", "✓"],
    ["x", "✓"],
    ["y", "×"],
  ]);
  assert.deepStrictEqual(
    ids(pullRequests(items, (item) => item.id === "old").finished),
    [["old", "✓"]],
  );
});

test("a reopened pull request returns once neither its item nor it is closed", () => {
  const open = pullRequests([pr("p", { prState: "open" })], all);
  assert.deepStrictEqual(ids(open.toMerge), [["p", 1]]);
  const closed = pullRequests(
    [pr("p", { status: "done", prState: "open" })],
    all,
  );
  assert.deepStrictEqual(closed.toMerge, []);
  assert.deepStrictEqual(ids(closed.finished), [["p", "✓"]]);
});

test("with no pull request left to merge that part is empty", () => {
  assert.deepStrictEqual(
    pullRequests([pr("p", { prState: "merged" })], all).toMerge,
    [],
  );
  assert.deepStrictEqual(pullRequests([], all), { toMerge: [], finished: [] });
});

test("the list helpers order, date and number items", () => {
  const items = [{ id: "b" }, { id: "c", order: "-1" }, { id: "a" }];
  assert.deepStrictEqual(
    items.sort(byOrder).map((item) => item.id),
    ["c", "a", "b"],
  );
  assert.strictEqual(finishedAt({ resolvedAt: "r", updatedAt: "u" }), "r");
  assert.strictEqual(finishedAt({ updatedAt: "u" }), "u");
  assert.strictEqual(finishedAt({}), "");
  assert.deepStrictEqual(
    ids(numbered(items, (item) => item.id !== "a")),
    [
      ["c", 1],
      ["b", 3],
    ],
  );
});

const WATCHED = { live: true, unwatched: false };
const UNWATCHED = { live: true, unwatched: true };
const ENDED = { live: false, unwatched: true };
const TYPING = { live: true, unwatched: true, typedDelivery: true };

function answered(overrides) {
  return {
    id: "d",
    kind: "decision",
    status: "open",
    user: { answer: "Yes" },
    pending: true,
    deliveries: 0,
    ...overrides,
  };
}

function ticked(overrides) {
  return answered({ kind: "action", user: { done: true }, ...overrides });
}

function said(typed, tone, text) {
  return {
    typed,
    tone,
    text,
    trouble: tone !== "",
    sendAgain: typed === "failed" || typed === "unconfirmed",
  };
}

const TYPED_STATES = [
  ["sending", "", "Sending."],
  ["delivered", "", "Delivered."],
  ["failed", "bad", "Could not deliver."],
  ["unconfirmed", "warn", "Sent, not confirmed."],
];

test("with a typed delivery its state alone decides what is said", () => {
  const rest = [
    {},
    { pending: false },
    { unconfirmed: true, woken: true, deliveries: 3 },
  ];
  for (const [typed, tone, text] of TYPED_STATES) {
    for (const item of [answered, ticked]) {
      for (const session of [TYPING, ENDED, WATCHED, UNWATCHED]) {
        for (const overrides of rest) {
          assert.deepStrictEqual(
            answerDelivery(item({ typed, ...overrides }), session),
            said(typed, tone, text),
          );
        }
      }
    }
  }
});

test("with typed delivery an answer no watcher was given reads as sending", () => {
  for (const item of [answered, ticked]) {
    for (const session of [TYPING, { ...TYPING, live: false }]) {
      for (const deliveries of [0, undefined]) {
        assert.deepStrictEqual(
          answerDelivery(item({ deliveries }), session),
          said(null, "", "Sending."),
        );
      }
    }
  }
  assert.strictEqual(
    answerDelivery(answered({ deliveries: 1 }), TYPING).text,
    "Claude's watcher took this and stopped before telling Claude. Tell it in its terminal.",
  );
  assert.strictEqual(
    answerDelivery(answered({ pending: false }), TYPING).text,
    "Claude has seen it.",
  );
});

test("without typed delivery the texts follow how far a watcher got", () => {
  for (const [overrides, session, tone, text] of [
    [{ pending: false }, ENDED, "", "Claude has seen it."],
    [{ pending: undefined }, WATCHED, "", "Claude has seen it."],
    [
      { unconfirmed: true, deliveries: 3, woken: true },
      ENDED,
      "bad",
      "Claude was told 3 times and has not responded. Tell it in its terminal.",
    ],
    [
      { woken: true, deliveries: 1 },
      ENDED,
      "warn",
      "The session has ended. Claude sees this only when it is resumed.",
    ],
    [
      { woken: true, deliveries: 1 },
      UNWATCHED,
      "",
      "Delivered. Waiting for Claude to confirm.",
    ],
    [{}, WATCHED, "", "Claude gets it in a moment."],
    [{ deliveries: 1 }, WATCHED, "", "Claude gets it in a moment."],
    [
      { deliveries: 1 },
      UNWATCHED,
      "warn",
      "Claude's watcher took this and stopped before telling Claude. Tell it in its terminal.",
    ],
    [
      {},
      UNWATCHED,
      "warn",
      "Claude is working but not watching the board. It sees this when it next checks.",
    ],
  ]) {
    for (const item of [answered, ticked]) {
      assert.deepStrictEqual(
        answerDelivery(item(overrides), session),
        said(null, tone, text),
      );
    }
  }
});

test("an unknown typed state reads as none", () => {
  for (const typed of ["queued", "", null, 1, {}, "toString", "__proto__"]) {
    for (const session of [TYPING, UNWATCHED]) {
      assert.deepStrictEqual(
        answerDelivery(answered({ typed }), session),
        answerDelivery(answered(), session),
      );
    }
    assert.strictEqual(
      answerDelivery(answered({ status: "done", typed }), TYPING),
      null,
    );
  }
});

test("of a closed item only an arrived typed delivery is said", () => {
  for (const item of [answered, ticked]) {
    for (const status of ["done", "dropped"]) {
      const closed = { status, pending: undefined };
      assert.deepStrictEqual(
        answerDelivery(item({ ...closed, typed: "delivered" }), ENDED),
        said("delivered", "", "Delivered."),
      );
      for (const typed of ["sending", "failed", "unconfirmed", undefined]) {
        assert.strictEqual(
          answerDelivery(item({ ...closed, typed }), TYPING),
          null,
        );
      }
    }
  }
});

test("there is nothing to say without an answer", () => {
  for (const item of [
    answered({ user: undefined }),
    answered({ user: { answer: "" }, typed: "failed" }),
    ticked({ user: { done: false }, typed: "unconfirmed" }),
    answered({ kind: "deploy", typed: "failed" }),
    answered({ kind: "waiting" }),
    null,
    "item",
  ]) {
    assert.strictEqual(answerDelivery(item, TYPING), null);
  }
});

test("an item opened again asks anew once the answer it was closed with is gone", () => {
  for (const item of [answered, ticked]) {
    const closed = { status: "done", pending: undefined, typed: "delivered" };
    assert.strictEqual(
      answerDelivery(item(closed), TYPING).text,
      "Delivered.",
    );
    const reopened = item({ user: undefined, pending: undefined, note: "no" });
    assert.strictEqual(handedBack(reopened), false);
    assert.strictEqual(answerDelivery(reopened, TYPING), null);
  }
});

test("a decision is closed only where the server knows how", () => {
  const open = { id: "d", kind: "decision", status: "open" };
  assert.strictEqual(offersClose(open, null, true), true);
  for (const closesDecisions of [undefined, false, "true"]) {
    assert.strictEqual(offersClose(open, null, closesDecisions), false);
  }
  for (const item of [
    { ...open, kind: "action" },
    { ...open, status: "done" },
    { ...open, status: "dropped" },
    null,
  ]) {
    assert.strictEqual(offersClose(item, null, true), false);
  }
});

test("an answered decision is closed only while its answer did not arrive", () => {
  for (const [typed, offered] of [
    ["sending", false],
    ["delivered", false],
    ["failed", true],
    ["unconfirmed", true],
    [undefined, false],
  ]) {
    const item = answered({ typed });
    const shown = answerDelivery(item, TYPING);
    assert.strictEqual(offersClose(item, shown, true), offered, typed);
    assert.strictEqual(offersClose(item, null, true), true, typed);
  }
});

function requested(overrides) {
  return {
    id: "r",
    kind: "deploy",
    status: "open",
    deployState: "requested",
    pending: true,
    deliveries: 0,
    ...overrides,
  };
}

test("a request says what an answer says of its delivery", () => {
  for (const [typed, tone, text] of TYPED_STATES) {
    assert.deepStrictEqual(
      requestDelivery(requested({ typed }), TYPING),
      said(typed, tone, text),
    );
  }
  assert.deepStrictEqual(
    requestDelivery(requested(), TYPING),
    said(null, "", "Sending."),
  );
  assert.deepStrictEqual(
    requestDelivery(requested(), WATCHED),
    said(null, "", "Claude gets it in a moment."),
  );
});

test("there is no request to speak of once the row has moved on", () => {
  for (const item of [
    requested({ deployState: "queued", typed: "delivered" }),
    requested({ status: "done", typed: "delivered" }),
    requested({ status: "dropped" }),
    requested({ kind: "action" }),
    null,
  ]) {
    assert.strictEqual(requestDelivery(item, TYPING), null);
  }
});

test("a session with typed delivery is never one that does not watch", () => {
  assert.strictEqual(isNotWatching(UNWATCHED), true);
  assert.strictEqual(isNotWatching(TYPING), false);
  assert.strictEqual(isNotWatching(WATCHED), false);
  assert.strictEqual(isNotWatching(ENDED), false);
  assert.strictEqual(isNotWatching(undefined), false);
});

test("nothing a stored board can hold makes the delivery rules throw", () => {
  const hostile = { toString: 1, valueOf: 1 };
  const item = answered({
    typed: hostile,
    deliveries: hostile,
    user: { answer: hostile, done: hostile },
    status: hostile,
  });
  for (const value of [item, answered({ deliveries: hostile }), 4, null]) {
    answerDelivery(value, UNWATCHED);
    answerDelivery(value, hostile);
    offersClose(value, null, true);
  }
});

test("the answer's copy control copies the answer as it was given", () => {
  assert.deepStrictEqual(answerControl({ id: "pick", user: { answer: " Yes, both " } }), {
    key: "cpa-pick",
    text: " Yes, both ",
    idle: { text: "Copy answer", name: null },
  });
  assert.strictEqual(answerControl({ id: "pick" }).text, "");
});

test("a decision is handed back with an answer, an action with its tick", () => {
  assert.strictEqual(handedBack({ kind: "decision", user: { answer: "Yes" } }), true);
  assert.strictEqual(handedBack({ kind: "decision", user: { done: true } }), false);
  assert.strictEqual(handedBack({ kind: "action", user: { done: true } }), true);
  assert.strictEqual(handedBack({ kind: "action" }), false);
});
