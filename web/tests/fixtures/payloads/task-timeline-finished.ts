// Written by the samples test of board-server.
import type { TaskTimeline } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "agents": {
    "atLeast": [],
    "helpers": 0,
    "sum": 1,
    "taskAgents": 1
  },
  "calls": {
    "commands": 2,
    "edits": 1,
    "failedCommands": 0,
    "others": 0,
    "readsAndSearches": 0
  },
  "callsNotKept": 0,
  "earlier": null,
  "lastEventAt": "2026-03-02T09:30:00.000Z",
  "launches": 1,
  "lines": [
    {
      "agent": "c",
      "at": "2026-03-02T09:00:00.000Z",
      "durationMs": 40,
      "kind": "command",
      "marks": [],
      "text": "used Bash"
    },
    {
      "agent": "c",
      "at": "2026-03-02T09:01:00.000Z",
      "durationMs": 40,
      "file": "src/form.ts",
      "kind": "edit",
      "marks": [],
      "text": "edited a file"
    },
    {
      "agent": "c",
      "at": "2026-03-02T09:02:00.000Z",
      "command": {
        "text": "npm test"
      },
      "durationMs": 40,
      "kind": "command",
      "marks": [],
      "text": "Run the unit tests"
    }
  ],
  "now": null,
  "reports": true,
  "setting": "full",
  "stamp": "stamp-1",
  "tied": true,
  "waitsOn": null
} satisfies TaskTimeline;
