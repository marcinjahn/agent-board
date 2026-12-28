/* The keyboard shortcuts of the page. */

import { KeyHint } from "./marks.tsx";

export function KeyHints({
  search,
  terminal,
}: {
  /** The search field is there or can come. */
  search: boolean;
  terminal: boolean;
}) {
  return (
    <p class="keys" id="key-list">
      {search && <KeyHint keys={["/"]} label="search" />}
      <KeyHint keys={["j", "k"]} label="move" />
      <KeyHint keys={["h", "l"]} label="switch session" />
      <KeyHint keys={["space"]} label="check or answer" />
      <KeyHint keys={["enter"]} label="open link" />
      {terminal && <KeyHint keys={["i"]} label="type in the terminal" />}
    </p>
  );
}
