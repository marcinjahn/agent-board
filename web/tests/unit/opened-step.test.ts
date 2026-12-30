import assert from "node:assert";
import { createRef, Fragment, toChildArray } from "preact";
import type { ComponentChildren } from "preact";
import { test, vi } from "vitest";

/* The page's modules ask for the pointer as they load. */
vi.hoisted(() => vi.stubGlobal("matchMedia", () => ({ matches: true })));

import { StepContent } from "../../src/components/opened-step.tsx";
import { FreeParagraph } from "../../src/components/row-parts.tsx";
import { StepActivity } from "../../src/components/step-activity.tsx";
import { StepChanges } from "../../src/components/step-changes.tsx";
import { StepTimeline } from "../../src/components/step-timeline.tsx";
import type { StepSheet } from "../../src/rules/initiative-step.ts";

const TASK: StepSheet = {
  word: "Task",
  id: "2",
  address: { phase: "1", task: "2" },
  title: "Move the records",
  reference: {
    short: "P1 T2",
    line: "Phase 1, Task 2: Move the records (initiative card-index)",
    name: "Copy a reference to this task, to name it to its session",
  },
  mark: { kind: "done", text: "done", forUser: false },
  inProgress: false,
  showsChanges: true,
  result: "Every record is moved.",
  facts: [
    { kind: "text", name: "Type", text: "implementation", tone: null },
    { kind: "text", name: "Model", text: "opus", tone: null },
  ],
  description: "The records go to their drawers.",
};

type AnyNode = {
  type: unknown;
  props: { children?: ComponentChildren; text?: unknown };
};

/* The children of a node, those of a fragment among them in its place. */
function childrenOf(node: AnyNode): AnyNode[] {
  return toChildArray(node.props.children).flatMap((child) => {
    const inner = child as AnyNode;
    return inner.type === Fragment ? childrenOf(inner) : [inner];
  });
}

function nameOf(block: AnyNode): string[] {
  switch (block.type) {
    case "p":
      return ["state"];
    case "dl":
      return childrenOf(block).some((line) =>
        childrenOf(line).some((part) => part.props?.children === "Result"),
      )
        ? ["result"]
        : ["facts"];
    case FreeParagraph:
      return FreeParagraph({ text: block.props.text }) ? ["description"] : [];
    case StepActivity:
      return ["activity"];
    case StepTimeline:
      return ["timeline"];
    case StepChanges:
      return ["changes"];
    default:
      throw new Error(`a block without a name: ${String(block.type)}`);
  }
}

/* The blocks of the sheet that draw something, in the order of the document. */
function blocksOf(changed: Partial<StepSheet> = {}): string[] {
  const content = StepContent({
    step: { ...TASK, ...changed },
    timeLabels: 0,
    scroller: createRef<HTMLElement>(),
  });
  return childrenOf(content as AnyNode).flatMap(nameOf);
}

test("a task's description comes directly under its state, above all else of its sheet", () => {
  assert.deepStrictEqual(blocksOf(), [
    "state",
    "description",
    "result",
    "facts",
    "activity",
    "timeline",
    "changes",
  ]);
});

test("a task without a description has no block for it", () => {
  for (const description of [null, "", "  "])
    assert.deepStrictEqual(
      blocksOf({ description }),
      ["state", "result", "facts", "activity", "timeline", "changes"],
      JSON.stringify(description),
    );
});

test("a phase's description stays the last of its sheet", () => {
  const phase = {
    word: "Phase",
    address: { phase: "1", task: null },
    result: null,
  } as const;
  assert.deepStrictEqual(blocksOf(phase), [
    "state",
    "facts",
    "changes",
    "description",
  ]);
});
