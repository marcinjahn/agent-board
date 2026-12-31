// Written by the samples test of board-server.
import type { StartReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "available": true,
  "cageModes": [
    "auto",
    "default",
    "accept-edits",
    "plan",
    "dont-ask",
    "bypass"
  ],
  "defaultCageMode": "auto",
  "home": "/home/user",
  "locations": [
    "cage",
    "host"
  ],
  "openWindow": true,
  "reason": null,
  "recentDirectories": [
    "/home/user/app"
  ],
  "sessionOutput": "DP-1",
  "startNotice": "the monitors are powered off, so the session's window will get no workspace of its own; it will appear on the workspace a monitor shows when the monitors come on",
  "windowManager": "umbriel",
  "withoutWindow": {
    "available": true,
    "reason": null
  }
} satisfies StartReply;
