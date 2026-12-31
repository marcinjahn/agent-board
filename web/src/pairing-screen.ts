/* Opens and closes the screen on which this browser is paired, and pairs it. */

import { makeRoomForSheet } from "./page.tsx";
import { tellHistory } from "./page-history.ts";
import { codeTyped, suggestedName } from "./rules/pairing.ts";
import { failureWords, redeemPairingCode } from "./server.ts";
import { standalone } from "./standalone.ts";
import * as PairingStore from "./stores/pairing.ts";

/* Counts the openings, so that an answer for an earlier one changes nothing. */
let openings = 0;

/* `code` is that of a pairing link. A screen that is open already takes it in its place. */
export function openPairing(code = ""): void {
  if (!PairingStore.pairingScreen.value) makeRoomForSheet();
  openings++;
  PairingStore.pairingScreen.value = {
    code,
    name: suggestedName({
      userAgent: navigator.userAgent,
      standalone: standalone(),
      maxTouchPoints: navigator.maxTouchPoints,
    }),
    underWay: false,
    refusal: null,
    done: false,
  };
}

export function closePairing(): void {
  if (!PairingStore.pairingScreen.value) return;
  PairingStore.pairingScreen.value = null;
  tellHistory({ what: "closed", over: "sheet" });
}

export function typePairing(
  typed: Partial<Pick<PairingStore.PairingScreen, "code" | "name">>,
): void {
  changeScreen(typed);
}

export async function pairBrowser(): Promise<void> {
  const screen = PairingStore.pairingScreen.value;
  if (!screen || screen.underWay) return;
  const code = codeTyped(screen.code);
  if (!code)
    return changeScreen({ refusal: "Type the code, or paste the link." });
  const opening = openings;
  changeScreen({ underWay: true, refusal: null });
  try {
    await redeemPairingCode(code, screen.name.trim());
    if (opening === openings) changeScreen({ underWay: false, done: true });
  } catch (error) {
    if (opening === openings)
      changeScreen({ underWay: false, refusal: failureWords(error) });
  }
}

function changeScreen(change: Partial<PairingStore.PairingScreen>): void {
  const screen = PairingStore.pairingScreen.value;
  if (screen) PairingStore.pairingScreen.value = { ...screen, ...change };
}
