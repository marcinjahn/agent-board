// Written by the samples test of board-server.
import type { PushCheckReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "held": true,
  "id": "subscription-1",
  "needsYou": true,
  "reports": true,
  "turnEnded": false
} satisfies PushCheckReply;
