import { createRef } from "preact";

import { focusIfSeen } from "../focus.ts";
import { Icon } from "./marks.tsx";

const button = createRef<HTMLButtonElement>();

const NAME = "New session";

/* The button that opens and closes the start form. It stands in one place at a time, which the
   parts around it choose. The head of a narrow sessions list hides the label by its style, so the
   name and the tooltip never depend on it. */
export function StartButton({
  hidden = false,
  iconOnly = false,
  expanded,
  onPress,
}: {
  hidden?: boolean;
  /** The button never has room for its label here. */
  iconOnly?: boolean;
  expanded: boolean;
  onPress: () => void;
}) {
  return (
    <button
      ref={button}
      type="button"
      class={iconOnly ? "btn quiet icon-only" : "btn small"}
      id="start-open"
      hidden={hidden}
      aria-label={NAME}
      title={NAME}
      aria-expanded={expanded ? "true" : "false"}
      aria-controls="start-panel"
      onClick={onPress}
    >
      <Icon name="plus" />
      {!iconOnly && <span class="start-open-label">{NAME}</span>}
    </button>
  );
}

/* Says whether the button could be focused, which a hidden one cannot. */
export function focusStartButton(): boolean {
  return focusIfSeen(button.current);
}

export function startButtonHasFocus(): boolean {
  return button.current !== null && button.current === document.activeElement;
}
