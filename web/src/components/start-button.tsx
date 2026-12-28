import { createRef } from "preact";

import { focusIfSeen } from "../focus.ts";
import { Icon } from "./marks.tsx";

const button = createRef<HTMLButtonElement>();

/* The button that opens and closes the start form. It stands in one place at a time, which the
   parts around it choose. */
export function StartButton({
  hidden = false,
  iconOnly = false,
  expanded,
  onPress,
}: {
  hidden?: boolean;
  /** The button has no room for its words, which stay its name. */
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
      aria-label={iconOnly ? "New session" : undefined}
      title={iconOnly ? "New session" : undefined}
      aria-expanded={expanded ? "true" : "false"}
      aria-controls="start-panel"
      onClick={onPress}
    >
      <Icon name="plus" />
      {!iconOnly && "New session"}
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
