/* The sheet on which this browser is paired with the board. It follows the stores by itself. */

import type { TargetedSubmitEvent } from "preact";
import { useLayoutEffect, useRef } from "preact/hooks";

import { closePairing, pairBrowser, typePairing } from "../pairing-screen.ts";
import * as PairingStore from "../stores/pairing.ts";
import { hostHeld } from "./host-held.ts";
import { Sheet } from "./sheet.tsx";

const FORM_ID = "pair-form";
const SHEET_WIDTH = 480;

export function PairSheet() {
  const screen = PairingStore.pairingScreen.value;
  const open = screen !== null;
  const asks = !!screen && !screen.done;
  /* A link brings the code, and one press is left. */
  const linked = !!screen?.code;
  const code = useRef<HTMLInputElement>(null);
  const pair = useRef<HTMLButtonElement>(null);

  useLayoutEffect(() => {
    if (open) (linked ? pair : code).current?.focus();
  }, [open]);

  function submit(event: TargetedSubmitEvent<HTMLFormElement>): void {
    event.preventDefault();
    void pairBrowser();
  }

  return (
    <Sheet
      id="pair-sheet"
      label="Pair this browser"
      open={open}
      width={SHEET_WIDTH}
      onClose={closePairing}
      foot={
        asks && (
          <>
            <div class="start-status">
              {screen.refusal && (
                <p class="hint bad" role="alert">
                  {screen.refusal}
                </p>
              )}
            </div>
            <button
              ref={pair}
              type="submit"
              form={FORM_ID}
              class="btn primary"
              disabled={screen.underWay}
              {...hostHeld()}
            >
              Pair
            </button>
          </>
        )
      }
    >
      {screen && (
        <form id={FORM_ID} class="pair-form" onSubmit={submit}>
          <Standing done={screen.done} />
          {asks && (
            <>
              <label class="start-field">
                <span class="start-label">Code or pairing link</span>
                <input
                  ref={code}
                  class="field"
                  type="text"
                  autocomplete="off"
                  autocapitalize="off"
                  spellcheck={false}
                  value={screen.code}
                  onInput={(event) =>
                    typePairing({ code: event.currentTarget.value })
                  }
                />
              </label>
              <label class="start-field">
                <span class="start-label">Name of this device</span>
                <input
                  class="field"
                  type="text"
                  autocomplete="off"
                  maxLength={40}
                  value={screen.name}
                  onInput={(event) =>
                    typePairing({ name: event.currentTarget.value })
                  }
                />
              </label>
            </>
          )}
        </form>
      )}
    </Sheet>
  );
}

function Standing({ done }: { done: boolean }) {
  const pairing = PairingStore.pairing.value;
  return (
    <p role="status">
      {pairing.state === "paired" &&
        "This browser is paired as " +
          pairing.name +
          (done ? "." : " already.")}
      {pairing.state === "noLongerPaired" &&
        "This browser is no longer paired."}
    </p>
  );
}
