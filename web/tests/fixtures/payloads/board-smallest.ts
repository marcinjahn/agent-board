// Written by the samples test of board-server.
import type { BoardReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "command": "agent-board",
  "images": {
    "maxBytes": 5242880,
    "types": [
      "image/png",
      "image/jpeg",
      "image/gif",
      "image/webp"
    ]
  },
  "moved": {},
  "sessions": [
    {
      "controllable": false,
      "id": "bare",
      "items": [
        {
          "id": "bare"
        }
      ],
      "live": false,
      "needsYou": 0
    }
  ],
  "starting": [],
  "unreadable": []
} satisfies BoardReply;
