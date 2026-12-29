// Written by the samples test of board-server.
import type { TaskTimeline } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "agents": {
    "atLeast": [],
    "helpers": 0,
    "sum": 0,
    "taskAgents": 0
  },
  "calls": {
    "commands": 0,
    "edits": 0,
    "failedCommands": 0,
    "others": 0,
    "readsAndSearches": 0
  },
  "callsNotKept": 0,
  "earlier": null,
  "launches": 0,
  "lines": [],
  "now": null,
  "reports": true,
  "setting": "full",
  "stamp": "stamp-1",
  "tied": false,
  "waitsOn": null
} satisfies TaskTimeline;
