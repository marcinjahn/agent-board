/* The part of the "Open on phone" panel with which a paired browser makes a code for another device
   and shows its link as a QR code. */

import { useEffect, useState } from "preact/hooks";

import type { PairingCodeReply } from "../payloads.ts";
import { codeLife } from "../rules/pairing.ts";
import { askPairingCode, failureWords } from "../server.ts";
import { BlobImage } from "./blob-image.tsx";
import { hostHeld } from "./host-held.ts";

export function PhonePairing() {
  const [made, setMade] = useState<PairingCodeReply | null>(null);
  const [refusal, setRefusal] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);

  /* A code that has expired pairs nothing. */
  useEffect(() => {
    if (!made) return;
    const end = setTimeout(() => setMade(null), made.expiresInSeconds * 1000);
    return () => clearTimeout(end);
  }, [made]);

  /* Only on a press: the board holds a few live codes at most. */
  function make(): void {
    setAsking(true);
    setRefusal(null);
    askPairingCode()
      .then(setMade, (error) => setRefusal(failureWords(error)))
      .then(() => setAsking(false));
  }

  return (
    <div class="phone-pairing">
      {made && <MadeCode made={made} />}
      {refusal && (
        <p class="hint bad" role="alert">
          {refusal}
        </p>
      )}
      <button
        type="button"
        class="btn quiet"
        disabled={asking}
        onClick={make}
        {...hostHeld()}
      >
        Make a pairing code
      </button>
    </div>
  );
}

function MadeCode({
  made: { code, expiresInSeconds, qrCode },
}: {
  made: PairingCodeReply;
}) {
  /* Without an https address the link leads to this computer alone, and a phone gets nothing to
     scan. */
  if (!qrCode)
    return (
      <p class="hint">
        A pairing QR code needs the board's https address: set
        AGENT_BOARD_HTTPS_ADDRESS.
      </p>
    );
  return (
    <>
      <BlobImage
        of={qrCode}
        read={async () => new Blob([qrCode], { type: "image/svg+xml" })}
        class="phone-qr"
        alt="Pairing QR code"
        width="200"
        height="200"
      />
      <p class="hint">
        {"Scan it to pair a device, or type the code " +
          code +
          " there. It pairs one device, within " +
          codeLife(expiresInSeconds) +
          "."}
      </p>
    </>
  );
}
