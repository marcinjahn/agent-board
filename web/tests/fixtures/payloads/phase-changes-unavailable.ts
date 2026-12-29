// Written by the samples test of board-server.
import type { PhaseChangesAnswer } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "unavailable": {
    "kind": "notRecorded",
    "reason": "nothingKnown"
  }
} satisfies PhaseChangesAnswer;
