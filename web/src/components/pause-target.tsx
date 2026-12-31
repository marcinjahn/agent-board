/* The list to choose what "Pause all" pauses: all sessions, or those of one session tag. */

import { createRef } from "preact";
import type { RefObject } from "preact";
import { useLayoutEffect } from "preact/hooks";

import { closePauseTargets } from "../pause-all.ts";
import type { PauseTargetEntry } from "../pause-all.ts";
import type { PauseTarget } from "../rules/pause-target.ts";
import {
  CHOOSE_PAUSE_TARGET,
  pauseTargetName,
} from "../rules/pausing-words.ts";
import { Icon } from "./marks.tsx";
import { useRadioFocus } from "./radio-focus.ts";

const list = createRef<HTMLDivElement>();

/* The focus goes to the checked entry, which the browser scrolls into the list's sight. */
export function focusPauseTargetList(): void {
  list.current?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus();
}

export function PauseTargetList({
  entries,
  chosen,
  opener,
  onChoose,
  onLeft,
  onSaid,
}: {
  entries: PauseTargetEntry[];
  chosen: PauseTarget;
  /** The buttons that open it, a press on which is theirs to answer. */
  opener: RefObject<HTMLElement | null>;
  onChoose: (target: PauseTarget) => void;
  /** The list goes while it has the focus. */
  onLeft: () => void;
  /** Gets the list once it is on the page. */
  onSaid?: (part: HTMLElement) => void;
}) {
  const { group, radio } = useRadioFocus(chosen);
  useLayoutEffect(() => {
    if (list.current) onSaid?.(list.current);
    const closeBeside = ({ target }: Event) => {
      const pressed = target as Node;
      if (
        !list.current?.contains(pressed) &&
        !opener.current?.contains(pressed)
      )
        closePauseTargets();
    };
    document.addEventListener("pointerdown", closeBeside, true);
    return () => {
      document.removeEventListener("pointerdown", closeBeside, true);
      if (list.current?.contains(document.activeElement)) onLeft();
    };
  }, []);
  return (
    <div
      ref={list}
      class="pause-targets"
      id="pause-targets"
      aria-label={CHOOSE_PAUSE_TARGET}
      {...group}
    >
      {entries.map(({ target, atWork }) => (
        <button
          key={target ?? "all"}
          type="button"
          class="btn quiet small pause-target-choice"
          {...radio(target)}
          onClick={() => onChoose(target)}
        >
          <span class={"tag-square" + (target ? " tag-" + target : "")} />
          {pauseTargetName(target)}
          <span class="pause-target-number">{atWork}</span>
          <span class="tag-check">
            {target === chosen && <Icon name="check" />}
          </span>
        </button>
      ))}
    </div>
  );
}
