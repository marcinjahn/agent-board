/* The keyboard shortcuts at the foot of the list of sessions. */

import { createRef } from "preact";

import { barStands } from "../frame.ts";
import * as LayoutStore from "../stores/layout.ts";
import { Icon, KeyHint } from "./marks.tsx";
import { listOverflows } from "./sessions-list.tsx";

const details = createRef<HTMLDetailsElement>();

/* `open` is not an attribute of the component: the browser changes it when the user does. */
export function KeyHints({
  hidden,
  search,
  terminal,
}: {
  hidden: boolean;
  /** The search field is there or can come. */
  search: boolean;
  terminal: boolean;
}) {
  return (
    <details ref={details} class="key-hints" id="key-hints" hidden={hidden}>
      <summary id="key-hints-summary" onClick={keepChoice}>
        Keyboard shortcuts
        <Icon name="fold" />
      </summary>
      <p class="keys" id="key-list">
        {search && <KeyHint keys={["/"]} label="search" />}
        <KeyHint keys={["j", "k"]} label="move" />
        <KeyHint keys={["h", "l"]} label="switch session" />
        <KeyHint keys={["space"]} label="check or answer" />
        <KeyHint keys={["enter"]} label="open link" />
        {terminal && <KeyHint keys={["i"]} label="type in the terminal" />}
      </p>
    </details>
  );
}

function keepChoice(): void {
  LayoutStore.keyHintsChosen.value = true;
}

/* Folded while the list does not fit with them unfolded, and under the bar, where no list
   stands beside them; as the user left them once they chose. */
export function foldKeyHints(): void {
  const hints = details.current;
  if (!hints || LayoutStore.keyHintsChosen.value) return;
  if (barStands()) {
    hints.open = false;
    return;
  }
  hints.open = true;
  hints.open = !listOverflows();
}
