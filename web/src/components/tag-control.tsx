/* The choice of the session tag: one button for none and one for each word. */

import { createRef } from "preact";

import { setTag } from "../board-changes.ts";
import { SESSION_TAGS, tagName } from "../rules/session-tag.ts";
import type { SessionTag } from "../rules/session-tag.ts";
import { hostHeld } from "./host-held.ts";
import { Icon } from "./marks.tsx";
import { useRadioFocus } from "./radio-focus.ts";

export type TagSnapshot = {
  sid: string;
  chosen: SessionTag | null;
  /** The last choice was not saved. */
  failed: boolean;
};

type Choice = SessionTag | null;

const CHOICES: readonly Choice[] = [null, ...SESSION_TAGS];
const LABEL_ID = "tag-label";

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
  const { group, radio } = useRadioFocus<Choice>(chosen);
  return (
    <div class="tag-choices" aria-labelledby={LABEL_ID} {...group}>
      {CHOICES.map((choice) => (
        <button
          key={choice ?? "none"}
          type="button"
          class="btn tag-choice"
          {...radio(choice)}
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
