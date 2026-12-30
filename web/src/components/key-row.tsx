/* The keys a touch screen's keyboard lacks. */

import * as TerminalStore from "../stores/terminal.ts";
import { KEYS, pressKey } from "../terminal-input.ts";
import type { KeySpec } from "../terminal-input.ts";
import { keepFocus } from "./keep-focus.ts";

function press(spec: KeySpec): void {
  const open = TerminalStore.terminal.value;
  if (open?.connected) pressKey(open, spec);
}

export function KeyRow({ shown, sends }: { shown: boolean; sends: boolean }) {
  return (
    <div class="key-row" id="key-row" hidden={!shown}>
      {KEYS.map((spec) => (
        <button
          key={spec.name}
          type="button"
          class="key"
          data-kind={spec.key.startsWith("Arrow") ? "letter" : "function"}
          aria-label={spec.name}
          disabled={!sends}
          onPointerDown={keepFocus}
          onClick={() => press(spec)}
        >
          <span class="key-face">{spec.label}</span>
        </button>
      ))}
    </div>
  );
}
