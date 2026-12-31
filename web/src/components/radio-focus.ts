/* The keyboard of a radiogroup of buttons. The arrow keys only move the focus, unlike in native
   radio buttons, since choosing one acts at once. */

import { useState } from "preact/hooks";

const STEPS: Readonly<Record<string, number>> = {
  ArrowRight: 1,
  ArrowDown: 1,
  ArrowLeft: -1,
  ArrowUp: -1,
};

function moveFocus(event: KeyboardEvent): void {
  const step = STEPS[event.key];
  if (!step || event.ctrlKey || event.metaKey || event.altKey) return;
  const group = event.currentTarget as HTMLElement;
  const buttons = [...group.querySelectorAll<HTMLElement>('[role="radio"]')];
  const at = buttons.findIndex((button) => button === document.activeElement);
  if (at < 0) return;
  event.preventDefault();
  buttons[(at + step + buttons.length) % buttons.length]?.focus();
}

/* What the group and each of its radios carry. The group has one tab stop: the radio with the focus,
   and the chosen one while the focus is elsewhere. */
export function useRadioFocus<Choice>(chosen: Choice) {
  /* Undefined while the focus is elsewhere. */
  const [focused, setFocused] = useState<Choice | undefined>(undefined);
  const stop = focused === undefined ? chosen : focused;
  return {
    group: {
      role: "radiogroup" as const,
      onKeyDown: moveFocus,
      onFocusOut: ({ currentTarget, relatedTarget }: FocusEvent) => {
        const group = currentTarget as HTMLElement;
        if (!(relatedTarget instanceof Node && group.contains(relatedTarget)))
          setFocused(undefined);
      },
    },
    radio: (choice: Choice) => ({
      role: "radio" as const,
      "aria-checked":
        choice === chosen ? ("true" as const) : ("false" as const),
      tabIndex: choice === stop ? 0 : -1,
      onFocus: () => setFocused(() => choice),
    }),
  };
}
