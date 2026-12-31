/* The steps of a deployment in one line, for its row. */

import { useLayoutEffect, useRef } from "preact/hooks";

import { leftOutWords } from "../rules/deploys.ts";
import type { Step, StepsLine } from "../rules/deploys.ts";
import { Mark } from "./marks.tsx";

/* A phone has the names of the others hidden by its styles. The line is drawn for the eye alone: a
   screen reader gets the sentence.
   The line is filled from its right end, so the steps before the current one come after it here, the
   nearest first: what wraps for want of room is then the earliest.
   How many wrapped is known only once they are laid out, so their numbers are written after that. */
export function DeploySteps({
  line: { before, current, after, more, sentence },
}: {
  line: StepsLine;
}) {
  const drawn = useRef<HTMLSpanElement>(null);
  useLayoutEffect(() => {
    if (drawn.current) sayLeftOut(drawn.current);
  });
  /* Its width, unlike that of the line, does not change with the numbers beside the line. */
  useLayoutEffect(() => {
    const element = drawn.current;
    if (!element) return;
    const observer = new ResizeObserver(() => sayLeftOut(element));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return (
    <span class="deploy-steps">
      <span class="visually-hidden">{sentence}</span>
      <span ref={drawn} class="deploy-steps-drawn" aria-hidden="true">
        <span class="deploy-steps-left-out earlier" />
        <span class="deploy-steps-line">
          <span class="deploy-steps-tail">
            <OneStep step={current} isCurrent />
            {after.length > 0 && (
              <span class="deploy-steps-after">
                {after.map((step, index) => (
                  <OneStep key={index} step={step} arrow="before" />
                ))}
              </span>
            )}
            <span class="deploy-steps-left-out later" />
            {more && <span class="deploy-steps-more">{more}</span>}
          </span>
          {before
            .map((step, index) => (
              <OneStep key={index} step={step} arrow="after" />
            ))
            .reverse()}
        </span>
      </span>
    </span>
  );
}

/* Writes beside the line how many steps have no room in it. A number takes room itself, so they are
   counted again with it in place; that can only leave out more, so the numbers settle. Where they
   would cut the current step, the earlier one gives way first, then both. */
function sayLeftOut(drawn: HTMLElement): void {
  const find = (selector: string) =>
    drawn.querySelector<HTMLElement>(selector)!;
  const line = find(".deploy-steps-line");
  const current = find(".deploy-step.current");
  const earlier = find(".deploy-steps-left-out.earlier");
  const later = find(".deploy-steps-left-out.later");
  const say = (before: number, after: number) => {
    earlier.textContent = leftOutWords(before, "earlier");
    later.textContent = leftOutWords(after, "later");
  };
  say(0, 0);
  /* Nothing is laid out, as in a folded section. */
  if (!line.clientWidth) return;
  const room = current.getBoundingClientRect().width;
  for (const saysEarlier of [true, false]) {
    let said = [0, 0];
    for (;;) {
      const before = saysEarlier ? outOfSight(line) : 0;
      const after = outOfSight(line.querySelector(".deploy-steps-after"));
      if (before <= said[0] && after <= said[1]) break;
      said = [Math.max(before, said[0]), Math.max(after, said[1])];
      say(said[0], said[1]);
    }
    if (current.getBoundingClientRect().width > room - 0.5) return;
    say(0, 0);
  }
}

/* The steps that wrapped below the one line of their box. */
function outOfSight(box: Element | null): number {
  if (!box) return 0;
  const { bottom } = box.getBoundingClientRect();
  return [...box.querySelectorAll(":scope > .deploy-step")].filter(
    (step) => step.getBoundingClientRect().top >= bottom - 1,
  ).length;
}

function OneStep({
  step: { name, mark, time, note, isExpected },
  arrow,
  isCurrent,
}: {
  step: Step;
  arrow?: "before" | "after";
  isCurrent?: boolean;
}) {
  return (
    <span
      class={
        "deploy-step" +
        (isCurrent ? " current" : "") +
        (isExpected ? " expected" : "")
      }
    >
      {arrow === "before" && <span>›</span>}
      <Mark mark={mark} />
      <span class="deploy-step-words">
        <span class="deploy-step-name">{name}</span>
        {time && <span class="deploy-step-time">{time}</span>}
        {note && <span class="deploy-step-note">{note}</span>}
      </span>
      {arrow === "after" && <span>›</span>}
    </span>
  );
}
