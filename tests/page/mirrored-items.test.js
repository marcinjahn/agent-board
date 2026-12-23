"use strict";

const test = require("node:test");
const assert = require("node:assert");
const path = require("node:path");

const MirroredItems = require(
  path.join(__dirname, "..", "..", "mirrored-items.js"),
);
const { open, listed, lines, summary, searchText } = MirroredItems;
const { answerDelivery, offersClose } = require(
  path.join(__dirname, "..", "..", "item-rules.js"),
);

function item(kind, overrides) {
  return {
    id: "dialog:1000-1",
    kind,
    openedAt: "2026-03-01T10:00:00.000Z",
    ...overrides,
  };
}

function ended(kind, how, overrides) {
  const { answers, ...own } = overrides || {};
  return item(kind, {
    ended: { how, at: "2026-03-01T10:00:06.000Z", answers },
    ...own,
  });
}

const COLOUR = {
  question: "Which colour?",
  options: [{ label: "Red", description: "Warm" }, { label: "Blue" }],
};
const SIZE = { question: "Which size?", options: [{ label: "Small" }] };

test("open items are those without an ending, in the payload's order", () => {
  const first = item("question", { id: "dialog:1000-1" });
  const gone = ended("plan", "approved", { id: "dialog:2000-2" });
  const last = item("permission", { id: "dialog:3000-3" });
  const session = { mirroredItems: [first, gone, last] };
  assert.deepStrictEqual(open(session, false), [first, last]);
  assert.deepStrictEqual(listed(session, false), [first, gone, last]);
});

test("an ended session shows none as open and lists only what ended", () => {
  const gone = ended("plan", "rejected", { id: "dialog:2000-2" });
  const session = { mirroredItems: [item("question"), gone] };
  assert.deepStrictEqual(open(session, true), []);
  assert.deepStrictEqual(listed(session, true), [gone]);
});

test("an older server's session and a malformed list give no items", () => {
  for (const session of [
    undefined,
    null,
    {},
    { mirroredItems: null },
    { mirroredItems: "soon" },
    { mirroredItems: { length: 1 } },
  ]) {
    assert.deepStrictEqual(listed(session, false), []);
    assert.deepStrictEqual(open(session, false), []);
  }
});

test("an item without a text id or of an unknown kind is left out", () => {
  const good = item("plan");
  const session = {
    mirroredItems: [
      null,
      5,
      "question",
      [],
      { kind: "plan" },
      item("plan", { id: 7 }),
      item("plan", { id: "" }),
      item("survey"),
      item(undefined),
      good,
    ],
  };
  assert.deepStrictEqual(listed(session, false), [good]);
  assert.deepStrictEqual(open(session, false), [good]);
});

test("a question shows its text with the options", () => {
  assert.deepStrictEqual(lines(item("question", { questions: [COLOUR] })), {
    title: "",
    questions: [
      {
        question: "Which colour?",
        options: [
          { label: "Red", description: "Warm" },
          { label: "Blue", description: "" },
        ],
      },
    ],
    subagent: "",
    ending: [],
  });
});

test("several questions stand in their order", () => {
  const shown = lines(item("question", { questions: [COLOUR, SIZE] }));
  assert.deepStrictEqual(
    shown.questions.map((entry) => entry.question),
    ["Which colour?", "Which size?"],
  );
});

test("a question of unknown text says that one waits", () => {
  for (const questions of [undefined, [], "Which?", [{ options: [] }]]) {
    const shown = lines(item("question", { questions }));
    assert.strictEqual(shown.title, "A question waits in the terminal");
    assert.deepStrictEqual(shown.questions, []);
  }
});

test("malformed questions and options are left out", () => {
  const shown = lines(
    item("question", {
      questions: [
        null,
        "Which?",
        { question: 5 },
        {
          question: "Which colour?",
          options: [
            null,
            "Red",
            { description: "Warm" },
            { label: {} },
            { label: "Blue", description: ["cold"] },
          ],
        },
        { question: "Which size?", options: "Small" },
      ],
    }),
  );
  assert.deepStrictEqual(shown.questions, [
    {
      question: "Which colour?",
      options: [{ label: "Blue", description: "" }],
    },
    { question: "Which size?", options: [] },
  ]);
});

test("a plan says that it waits for approval", () => {
  const plan = item("plan", { questions: [COLOUR] });
  assert.deepStrictEqual(lines(plan), {
    title: "A plan waits for approval",
    questions: [],
    subagent: "",
    ending: [],
  });
});

test("a prompt says which tool wants to run, and what for when known", () => {
  const described = item("permission", {
    tool: "Bash",
    description: "Run the tests",
  });
  assert.strictEqual(
    lines(described).title,
    "Bash wants to run: Run the tests",
  );
  const plain = item("permission", { tool: "Write" });
  assert.strictEqual(lines(plain).title, "Write wants to run");
  const unnamed = item("permission", { tool: 4, description: {} });
  assert.strictEqual(lines(unnamed).title, "A tool wants to run");
});

test("an item a subagent raised says so", () => {
  const raised = item("permission", { tool: "Bash", subagent: true });
  assert.strictEqual(lines(raised).subagent, "Asked by a subagent.");
  for (const subagent of [undefined, false, "false", 1]) {
    assert.strictEqual(lines(item("plan", { subagent })).subagent, "");
  }
});

test("one answered question says the answer", () => {
  const answered = ended("question", "answered", {
    questions: [COLOUR],
    answers: [{ question: "Which colour?", answer: "Blue" }],
  });
  assert.deepStrictEqual(lines(answered).ending, ["Answered: Blue"]);
});

test("several answered questions say each answer", () => {
  const answered = ended("question", "answered", {
    questions: [COLOUR, SIZE],
    answers: [
      { question: "Which colour?", answer: "Blue" },
      { question: "Which size?", answer: "Small" },
    ],
  });
  assert.deepStrictEqual(lines(answered).ending, [
    "Answered",
    "Which colour?: Blue",
    "Which size?: Small",
  ]);
});

test("one answer to several questions says which question it answers", () => {
  const answered = ended("question", "answered", {
    questions: [COLOUR, SIZE],
    answers: [{ question: "Which size?", answer: "Small" }],
  });
  assert.deepStrictEqual(lines(answered).ending, [
    "Answered",
    "Which size?: Small",
  ]);
});

test("several answers to questions of unknown text are all said", () => {
  const answered = ended("question", "answered", {
    answers: [{ question: "Which colour?", answer: "Blue" }, { answer: "Big" }],
  });
  assert.deepStrictEqual(lines(answered).ending, [
    "Answered",
    "Which colour?: Blue",
    "Big",
  ]);
});

test("an answered question without answers was answered in the terminal", () => {
  for (const answers of [undefined, [], "Blue", [null, { answer: 5 }]]) {
    const answered = ended("question", "answered", { answers });
    assert.deepStrictEqual(lines(answered).ending, [
      "Answered in the terminal",
    ]);
  }
});

test("every other ending says how the item ended", () => {
  const cases = [
    ["plan", "approved", "Approved"],
    ["question", "dismissed", "Dismissed"],
    ["plan", "rejected", "Rejected"],
    ["permission", "denied_or_dismissed", "Denied or dismissed"],
    ["permission", "closed", "Closed in the terminal"],
    ["permission", "expired", "Closed in the terminal"],
    ["permission", "toString", "Closed in the terminal"],
    ["permission", undefined, "Closed in the terminal"],
  ];
  for (const [kind, how, said] of cases) {
    assert.deepStrictEqual(lines(ended(kind, how)).ending, [said], String(how));
  }
});

test("a malformed ending still ends the item", () => {
  const value = item("plan", { ended: "yes" });
  assert.deepStrictEqual(open({ mirroredItems: [value] }, false), []);
  assert.deepStrictEqual(lines(value).ending, ["Closed in the terminal"]);
});

test("no item has a delivery status or is closed or sent again from the page", () => {
  const endings = [
    undefined,
    "answered",
    "approved",
    "dismissed",
    "rejected",
    "denied_or_dismissed",
    "closed",
  ];
  const typedStates = [
    undefined,
    "sending",
    "delivered",
    "failed",
    "unconfirmed",
  ];
  const typing = { live: true, unwatched: true, typedDelivery: true };
  for (const kind of ["question", "plan", "permission"]) {
    for (const how of endings) {
      for (const typed of typedStates) {
        const handedBack = {
          typed,
          status: how ? "done" : "open",
          pending: true,
          user: { answer: "Blue", done: true },
        };
        const value = how
          ? ended(kind, how, handedBack)
          : item(kind, handedBack);
        const session = { ...typing, mirroredItems: [value] };
        assert.deepStrictEqual(listed(session, false), [value]);
        const said = `${kind} ${how} ${typed}`;
        assert.strictEqual(answerDelivery(value, session), null, said);
        assert.strictEqual(offersClose(value, null, true), false, said);
      }
    }
  }
});

test("a summary is one line, of a question its first question", () => {
  const asked = item("question", {
    questions: [{ question: "Which colour?\n\nPick one.", options: [] }, SIZE],
  });
  assert.strictEqual(summary(asked), "Which colour? Pick one.");
  assert.strictEqual(
    summary(item("question")),
    "A question waits in the terminal",
  );
  assert.strictEqual(summary(item("plan")), "A plan waits for approval");
  assert.strictEqual(
    summary(item("permission", { tool: "Agent", description: "Look around" })),
    "Agent wants to run: Look around",
  );
});

test("the search looks through everything the row shows", () => {
  const answered = ended("question", "answered", {
    subagent: true,
    questions: [COLOUR],
    answers: [{ question: "Which colour?", answer: "Green" }],
  });
  const found = searchText(answered);
  for (const part of [
    "which colour?",
    "red",
    "warm",
    "blue",
    "asked by a subagent.",
    "answered: green",
  ]) {
    assert.ok(found.includes(part), part);
  }
  assert.ok(!found.includes("dialog:"));
  assert.ok(
    searchText(item("permission", { tool: "Bash" })).includes(
      "bash wants to run",
    ),
  );
});

test("the texts of a malformed item never throw", () => {
  for (const value of [undefined, null, 5, {}, item("question", null)]) {
    assert.doesNotThrow(() => {
      lines(value);
      summary(value);
      searchText(value);
    });
  }
});
