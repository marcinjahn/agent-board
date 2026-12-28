import { createRef } from "preact";

import { focusIfSeen } from "../focus.ts";
import { Icon } from "./marks.tsx";

const button = createRef<HTMLButtonElement>();

/* The button that opens the board's settings. It stands in one place at a time, which the parts
   around it choose. */
export function SettingsButton({
  labelled,
  onPress,
}: {
  /** The word stands beside the drawing. */
  labelled: boolean;
  onPress: (button: HTMLElement) => void;
}) {
  return (
    <button
      ref={button}
      type="button"
      class="btn quiet small"
      id="settings-open"
      aria-label="Board settings"
      aria-haspopup="dialog"
      onClick={(event) => onPress(event.currentTarget)}
    >
      <Icon name="settings" />
      {labelled && "Settings"}
    </button>
  );
}

/* Says whether the button could be focused, which a hidden one cannot. */
export function focusSettingsButton(options?: FocusOptions): boolean {
  return focusIfSeen(button.current, options);
}

export function settingsButtonHasFocus(): boolean {
  return button.current !== null && button.current === document.activeElement;
}
