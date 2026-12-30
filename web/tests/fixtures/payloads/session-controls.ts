// Written by the samples test of board-server.
import type { SessionControlsReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "sessions": {
    "3f0c6a52-7d1e-4b88-9a41-c2d95e6b7f10": {
      "directory": "/home/user",
      "location": "host",
      "locations": [
        "host",
        "cage"
      ],
      "pausable": false,
      "resumable": true,
      "why": "not_live"
    },
    "not-pausable": {
      "pausable": false,
      "why": "takes_no_messages"
    },
    "pausable": {
      "pausable": true
    }
  }
} satisfies SessionControlsReply;
