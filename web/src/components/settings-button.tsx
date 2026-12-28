import { createRef } from "preact";

import { focusIfSeen } from "../focus.ts";
import { Icon } from "./marks.tsx";

const button = createRef<HTMLButtonElement>();

/* The button that opens the board's settings. It stands in one place at a time, which the parts
   around it choose. */
export function SettingsButton({
  iconOnly = false,
  onPress,
}: {
  /** The button stands among others that show a drawing alone, and has their size. */
  iconOnly?: boolean;
  onPress: (button: HTMLElement) => void;
}) {
  return (
    <button
      ref={button}
      type="button"
      class={iconOnly ? "btn quiet icon-only" : "btn quiet small"}
      id="settings-open"
      aria-label="Board settings"
      aria-haspopup="dialog"
      onClick={(event) => onPress(event.currentTarget)}
    >
      <Icon name="settings" />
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
