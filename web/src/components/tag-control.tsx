/* The choice of the session tag: one button for none and one for each word. The arrow keys only move
   the focus, unlike in native radio buttons, since each choice is written to the board. */

import { createRef } from "preact";
import { useState } from "preact/hooks";

import { setTag } from "../board-changes.ts";
import { SESSION_TAGS, tagName } from "../rules/session-tag.ts";
import type { SessionTag } from "../rules/session-tag.ts";
import { hostHeld } from "./host-held.ts";
import { Icon } from "./marks.tsx";

export type TagSnapshot = {
  sid: string;
  chosen: SessionTag | null;
  /** The last choice was not saved. */
  failed: boolean;
};

type Choice = SessionTag | null;

const CHOICES: readonly Choice[] = [null, ...SESSION_TAGS];
const LABEL_ID = "tag-label";
const STEPS: Readonly<Record<string, number>> = {
  ArrowRight: 1,
  ArrowDown: 1,
  ArrowLeft: -1,
  ArrowUp: -1,
};

const control = createRef<HTMLDivElement>();

export function tagControlHasFocus(): boolean {
  return !!control.current?.contains(document.activeElement);
}

/* Says whether there is a button to give the focus to. A button of the group that has it keeps it. */
export function focusTagControl(): boolean {
  if (tagControlHasFocus()) return true;
  const stop = control.current?.querySelector<HTMLElement>('[tabindex="0"]');
  stop?.focus({ preventScroll: true });
  return !!stop;
}

export function TagControl({ tag }: { tag: TagSnapshot | null }) {
  return (
    <div class="control-actions" id="tag-actions" ref={control}>
      {tag && (
        <>
          <span class="tag-label" id={LABEL_ID}>
            Tag
          </span>
          <Choices key={tag.sid} sid={tag.sid} chosen={tag.chosen} />
          {tag.failed && (
            <span class="tag-reason" role="alert">
              Could not set the tag. Try again.
            </span>
          )}
        </>
      )}
    </div>
  );
}

function Choices({ sid, chosen }: Omit<TagSnapshot, "failed">) {
  /* Undefined while the focus is elsewhere: the one tab stop is then the chosen button. */
  const [focused, setFocused] = useState<Choice | undefined>(undefined);
  const stop = focused === undefined ? chosen : focused;
  return (
    <div
      class="tag-choices"
      role="radiogroup"
      aria-labelledby={LABEL_ID}
      onKeyDown={moveFocus}
      onFocusOut={({ currentTarget, relatedTarget }) => {
        if (!(
          relatedTarget instanceof Node && currentTarget.contains(relatedTarget)
        ))
          setFocused(undefined);
      }}
    >
      {CHOICES.map((choice) => (
        <button
          key={choice ?? "none"}
          type="button"
          class="btn tag-choice"
          role="radio"
          aria-checked={choice === chosen ? "true" : "false"}
          tabIndex={choice === stop ? 0 : -1}
          onFocus={() => setFocused(choice)}
          onClick={({ currentTarget }) => {
            /* A tap on iOS gives a button no focus. */
            currentTarget.focus({ preventScroll: true });
            setTag(sid, choice);
          }}
          {...hostHeld()}
        >
          <span class={"tag-square tag-" + (choice ?? "none")} />
          {tagName(choice)}
          <span class="tag-check">
            {choice === chosen && <Icon name="check" />}
          </span>
        </button>
      ))}
    </div>
  );
}

function moveFocus(event: KeyboardEvent): void {
  const step = STEPS[event.key];
  if (!step || event.ctrlKey || event.metaKey || event.altKey) return;
  const buttons = [
    ...(control.current?.querySelectorAll<HTMLElement>('[role="radio"]') ?? []),
  ];
  const at = buttons.findIndex((button) => button === document.activeElement);
  if (at < 0) return;
  event.preventDefault();
  buttons[(at + step + buttons.length) % buttons.length]?.focus();
}
