// Written by the samples test of board-server.
import type { TaskTimeline } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "agents": {
    "atLeast": [],
    "helpers": 1,
    "sum": 2,
    "taskAgents": 1
  },
  "calls": {
    "commands": 5,
    "edits": 3,
    "failedCommands": 1,
    "others": 1,
    "readsAndSearches": 2
  },
  "callsNotKept": 0,
  "earlier": null,
  "lastEventAt": "2026-03-02T09:30:00.000Z",
  "launches": 1,
  "lines": [
    {
      "agent": "a",
      "at": "2026-03-02T09:00:00.000Z",
      "durationMs": 40,
      "kind": "command",
      "marks": [],
      "text": "used Bash"
    },
    {
      "agent": "a",
      "at": "2026-03-02T09:01:00.000Z",
      "durationMs": 40,
      "kind": "edit",
      "marks": [],
      "text": "edited a file"
    },
    {
      "agent": "a",
      "at": "2026-03-02T09:02:00.000Z",
      "durationMs": 40,
      "kind": "edit",
      "marks": [],
      "text": "edited a file"
    },
    {
      "agent": "a",
      "at": "2026-03-02T09:03:00.000Z",
      "durationMs": 900,
      "kind": "command",
      "marks": [
        "failed"
      ],
      "text": "Check the types"
    },
    {
      "agent": "a",
      "at": "2026-03-02T09:04:00.000Z",
      "durationMs": 40,
      "kind": "launch",
      "marks": [],
      "text": "Find the texts of the errors"
    },
    {
      "agent": "b",
      "at": "2026-03-02T09:05:00.000Z",
      "kind": "helper",
      "marks": [],
      "text": "Find the texts of the errors"
    },
    {
      "agent": "b",
      "at": "2026-03-02T09:06:00.000Z",
      "count": 2,
      "kind": "reads",
      "marks": [],
      "text": "read 2 files"
    },
    {
      "agent": "a",
      "at": "2026-03-02T09:07:00.000Z",
      "kind": "command",
      "marks": [
        "denied"
      ],
      "text": "Publish the page"
    },
    {
      "agent": "a",
      "at": "2026-03-02T09:08:00.000Z",
      "kind": "command",
      "marks": [
        "refused"
      ],
      "text": "Remove the build"
    },
    {
      "agent": "a",
      "at": "2026-03-02T09:09:00.000Z",
      "durationMs": 40,
      "kind": "edit",
      "marks": [],
      "text": "edited a file"
    },
    {
      "agent": "a",
      "at": "2026-03-02T09:10:00.000Z",
      "kind": "command",
      "marks": [
        "running"
      ],
      "text": "Run the unit tests"
    }
  ],
  "now": {
    "mark": "running",
    "since": "2026-03-02T09:30:00.000Z",
    "text": "Run the unit tests · 6 min"
  },
  "reports": true,
  "setting": "off",
  "stamp": "stamp-1",
  "tied": true,
  "waitsOn": null
} satisfies TaskTimeline;
