import { createRef } from "preact";

import { pageScript } from "../page-script.ts";
import { Icon } from "./marks.tsx";

const button = createRef<HTMLButtonElement>();

/* The button that opens and closes the start form. It stands in one place at a time, which the
   parts around it choose. */
export function StartButton({ hidden, expanded }: { hidden: boolean; expanded: boolean }) {
  return (
    <button
      ref={button}
      type="button"
      class="btn small"
      id="start-open"
      hidden={hidden}
      aria-expanded={expanded ? "true" : "false"}
      aria-controls="start-panel"
      onClick={() => pageScript().pressStartButton()}
    >
      <Icon name="plus" />
      New session
    </button>
  );
}

export function focusStartButton(): void {
  button.current?.focus();
}

export function startButtonHasFocus(): boolean {
  return button.current !== null && button.current === document.activeElement;
}
