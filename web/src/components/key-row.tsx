/* The keys a touch screen's keyboard lacks. */

import type { DrawingName } from "../drawings.ts";
import * as TerminalStore from "../stores/terminal.ts";
import { KEYS, pressKey } from "../terminal-input.ts";
import type { KeySpec } from "../terminal-input.ts";
import { hostHeld } from "./host-held.ts";
import { keepFocus } from "./keep-focus.ts";
import { Icon } from "./marks.tsx";

/* Drawn: a font sets its arrow characters off the middle of the line. */
const ARROWS: Partial<Record<string, DrawingName>> = {
  ArrowLeft: "arrow-left",
  ArrowUp: "arrow-up",
  ArrowDown: "arrow-down",
  ArrowRight: "arrow-right",
};

function press(spec: KeySpec): void {
  const open = TerminalStore.terminal.value;
  if (open?.connected) pressKey(open, spec);
}

export function KeyRow({ shown, sends }: { shown: boolean; sends: boolean }) {
  return (
    <div class="key-row" id="key-row" hidden={!shown}>
      {KEYS.map((spec) => {
        const arrow = ARROWS[spec.key];
        return (
          <button
            key={spec.name}
            type="button"
            class="key"
            data-kind={arrow ? "letter" : "function"}
            aria-label={spec.name}
            disabled={!sends}
            onPointerDown={keepFocus}
            onClick={() => press(spec)}
            {...hostHeld()}
          >
            <span class="key-face">
              {arrow ? <Icon name={arrow} /> : spec.label}
            </span>
          </button>
        );
      })}
    </div>
  );
}
