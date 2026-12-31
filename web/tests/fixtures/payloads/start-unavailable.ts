// Written by the samples test of board-server.
import type { StartReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "available": false,
  "cageModes": [
    "auto",
    "default",
    "accept-edits",
    "plan",
    "dont-ask",
    "bypass"
  ],
  "defaultCageMode": "auto",
  "home": null,
  "locations": [
    "host"
  ],
  "openWindow": true,
  "reason": "the board server does not know where its launcher is",
  "recentDirectories": [],
  "sessionOutput": null,
  "startNotice": null,
  "windowManager": null,
  "withoutWindow": {
    "available": false,
    "reason": "the board server does not know where its launcher is"
  }
} satisfies StartReply;
