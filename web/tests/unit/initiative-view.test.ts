import assert from "node:assert";
import { test } from "vitest";

import * as section from "../../src/rules/initiative-section.ts";
import type { Plan } from "../../src/rules/initiative-section.ts";
import view from "../../src/views/initiative.ts";
import { folds } from "../../src/views.ts";
import type { ViewTools } from "../../src/views.ts";

type Drawn = { tag: string; class?: string; children: (Drawn | string)[] };

/* Draws elements as plain objects, and of a row its name alone. */
const tools = {
  element: (
    tag: string,
    props: { class?: string; text?: string },
    ...children: (Drawn | string)[]
  ) => ({
    tag,
    class: props.class,
    children: props.text === undefined ? children : [props.text, ...children],
  }),
  chip: () => null,
  row: (_options: object, name: unknown) => name,
  group: (options: object, label: string, count: number) => ({
    options,
    label,
    count,
  }),
} as unknown as ViewTools;

/* The names of the rows of a plan with one unfolded phase and its one task. */
function names(phaseId: string, title: string): Drawn[] {
  const plan: Plan = {
    slug: "slug",
    stamp: "1",
    phases: [
      {
        id: phaseId,
        title,
        status: "in_progress",
        tasks: [{ id: "3", title: "Scan" }],
      },
    ],
  };
  return section
    .rows(plan, folds({}), [])
    .map(
      (row) => view.draw({ ...row, rowMark: "" }, tools) as unknown as Drawn,
    );
}

const text = (node: Drawn | string): string =>
  typeof node === "string" ? node : node.children.map(text).join("");

/* What is seen of a name: all but what is for assistive technology alone. */
const seen = (node: Drawn | string): string =>
  typeof node === "string"
    ? node
    : node.class === "visually-hidden"
      ? ""
      : node.children.map(seen).join("");

const part = (name: Drawn, className: string) =>
  name.children.find(
    (child): child is Drawn =>
      typeof child !== "string" && child.class === className,
  )!;

test("the completed phases are drawn as a past group", () => {
  const plan: Plan = {
    slug: "slug",
    stamp: "1",
    phases: [{ id: "1", title: "Scan", status: "completed" }],
  };
  const [group] = section.rows(plan, folds({}), []);

  assert.deepStrictEqual(view.draw({ ...group, rowMark: "" }, tools), {
    options: { open: false, past: true },
    label: "Completed phases",
    count: 1,
  });
});

test("a phase and a task show their number in a box before the title", () => {
  const [phase, task] = names("74", "The Polished Page");
  for (const [name, number, title] of [
    [phase, "74", "The Polished Page"],
    [task, "3", "Scan"],
  ] as const) {
    assert.strictEqual(seen(part(name, "step-number")), number);
    assert.strictEqual(seen(part(name, "title")), title);
    assert.strictEqual(seen(name), `${number} ${title}`);
  }
});

test("assistive technology gets what a number counts", () => {
  const [phase, task] = names("74", "The Polished Page");
  assert.strictEqual(text(part(phase, "step-number")), "Phase 74");
  assert.strictEqual(text(phase), "Phase 74 The Polished Page");
  assert.strictEqual(text(part(task, "step-number")), "Task 3");
});

test("a row without a title shows its number alone", () => {
  const [phase] = names("74", "");
  assert.strictEqual(seen(phase).trim(), "74");
});

test("an id that is no number is shown whole", () => {
  const [phase] = names("card-index-2b", "Card index");
  assert.strictEqual(seen(part(phase, "step-number")), "card-index-2b");
  assert.strictEqual(text(part(phase, "step-number")), "Phase card-index-2b");
});
