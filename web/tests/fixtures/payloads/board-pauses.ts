// Written by the samples test of board-server.
import type { BoardReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "command": "/checkout/bin/agent-board",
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
      "archived": false,
      "controllable": true,
      "cwd": "/home/user",
      "id": "3f0c6a52-7d1e-4b88-9a41-c2d95e6b7f10",
      "items": [],
      "live": false,
      "location": "host",
      "name": "earlier",
      "needsYou": 0,
      "pause": {
        "askedAt": "2026-03-02T10:00:00.000Z",
        "forced": true,
        "notRunning": true,
        "pausedAt": "2026-03-02T10:00:00.000Z",
        "state": "paused",
        "words": "Resuming…"
      },
      "resuming": {
        "name": "shop",
        "words": "Resuming…"
      }
    },
    {
      "controllable": true,
      "cwd": "/work/paused",
      "derivedState": {
        "reason": "finished",
        "since": "2026-03-02T10:00:00.000Z",
        "state": "your_turn"
      },
      "id": "paused",
      "images": true,
      "items": [],
      "live": true,
      "location": "host",
      "name": "paused",
      "needsYou": 0,
      "pause": {
        "askedAt": "2026-03-02T10:00:00.000Z",
        "backgroundRunning": 2,
        "forced": true,
        "pausedAt": "2026-03-02T10:00:00.000Z",
        "state": "paused",
        "words": "Paused"
      },
      "takesMessages": true,
      "updatedAt": "2026-03-02T10:00:00.000Z"
    },
    {
      "controllable": true,
      "cwd": "/work/silenced",
      "derivedState": {
        "reason": "finished",
        "since": "2026-03-02T10:00:00.000Z",
        "state": "your_turn"
      },
      "id": "silenced",
      "images": true,
      "items": [],
      "live": true,
      "location": "host",
      "name": "silenced",
      "needsYou": 0,
      "silenced": {
        "since": "2026-03-02T10:00:00.000Z"
      },
      "takesMessages": true,
      "updatedAt": "2026-03-02T10:00:00.000Z"
    }
  ],
  "starting": [],
  "unreadable": []
} satisfies BoardReply;
