// Written by the samples test of board-server.
import type { InitiativeDetail } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "changed": "2026-03-02T09:30:00Z",
  "leftOut": {
    "entries": 1,
    "fields": 1
  },
  "phases": [
    {
      "blockedBy": [],
      "branch": "tokens",
      "commitUrl": "https://github.com/made-up/app/commit/0123456789abcdef0123456789abcdef01234567",
      "id": "1",
      "leftOut": null,
      "prUrl": "https://git.example/app/pull/1",
      "problem": null,
      "says": {
        "mark": "done",
        "text": "done, state of the pull request not known"
      },
      "status": "completed",
      "tasks": null,
      "title": "Tokens",
      "upstreamGate": null
    },
    {
      "blockedBy": [
        "1"
      ],
      "branch": "login-page",
      "changed": "2026-03-02T09:30:00Z",
      "commitUrl": null,
      "id": "2",
      "leftOut": {
        "entries": 1,
        "fields": 1
      },
      "prUrl": null,
      "problem": "TASKS.json is not valid JSON",
      "problemSince": "2026-03-02T10:00:10.000Z",
      "readAt": "2026-03-02T10:00:00.000Z",
      "says": {
        "mark": "warn",
        "text": "TASKS.json is not valid JSON"
      },
      "status": "in_progress",
      "tasks": [
        {
          "blockedBy": [],
          "decision": "approved",
          "id": "1",
          "model": "opus",
          "outcome": "issues_found",
          "says": {
            "mark": "done",
            "text": "done"
          },
          "status": "completed",
          "title": "Form",
          "type": "implementation"
        },
        {
          "blockedBy": [
            "1"
          ],
          "decision": null,
          "id": "2",
          "model": "sonnet",
          "outcome": null,
          "says": {
            "mark": "running",
            "text": "in progress, its session has ended"
          },
          "status": "in_progress",
          "title": "Errors",
          "type": "implementation"
        },
        {
          "blockedBy": [
            "2"
          ],
          "decision": null,
          "id": "3",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "waiting",
            "text": "waiting for Task 2"
          },
          "status": "pending",
          "title": "Texts",
          "type": "decision"
        },
        {
          "blockedBy": [],
          "decision": null,
          "id": "4",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "open",
            "text": "not started"
          },
          "status": "pending",
          "title": "Colours",
          "type": null
        },
        {
          "blockedBy": [],
          "decision": null,
          "id": "5",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "other",
            "text": "on hold"
          },
          "status": "on_hold",
          "title": "Animation",
          "type": null
        },
        {
          "blockedBy": [],
          "decision": null,
          "id": "6",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "other",
            "text": "no status"
          },
          "status": null,
          "title": null,
          "type": null
        }
      ],
      "title": "Login page",
      "upstreamGate": "the tokens are live"
    },
    {
      "blockedBy": [
        "2"
      ],
      "branch": null,
      "commitUrl": null,
      "id": "3",
      "leftOut": null,
      "prUrl": null,
      "problem": null,
      "says": {
        "mark": "waiting",
        "text": "waiting for Phase 2, not split into tasks yet"
      },
      "status": "pending",
      "tasks": null,
      "title": "Log-out",
      "upstreamGate": null
    },
    {
      "blockedBy": [],
      "branch": null,
      "commitUrl": null,
      "id": "4",
      "leftOut": null,
      "prUrl": null,
      "problem": null,
      "says": {
        "mark": "open",
        "text": "not started, not split into tasks yet"
      },
      "status": "pending",
      "tasks": null,
      "title": "Audit",
      "upstreamGate": null
    },
    {
      "blockedBy": [],
      "branch": null,
      "changed": "2026-03-02T09:30:00Z",
      "commitUrl": null,
      "id": "5",
      "leftOut": null,
      "prUrl": null,
      "problem": null,
      "says": {
        "mark": "warn",
        "text": "marked done, but Task 1 is not"
      },
      "status": "completed",
      "tasks": [
        {
          "blockedBy": [],
          "decision": null,
          "id": "1",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "open",
            "text": "not started"
          },
          "status": "pending",
          "title": "Sweep",
          "type": null
        }
      ],
      "title": "Old sessions",
      "upstreamGate": null
    },
    {
      "blockedBy": [],
      "branch": null,
      "commitUrl": null,
      "id": "6",
      "leftOut": null,
      "prUrl": null,
      "problem": null,
      "says": {
        "mark": "other",
        "text": "on hold"
      },
      "status": "on_hold",
      "tasks": null,
      "title": "Passkeys",
      "upstreamGate": null
    },
    {
      "blockedBy": [],
      "branch": null,
      "commitUrl": null,
      "id": "7",
      "leftOut": null,
      "prUrl": null,
      "problem": "the phase does not name one directory in the initiative directory",
      "problemSince": "2026-03-02T10:00:00.000Z",
      "says": {
        "mark": "warn",
        "text": "the phase does not name one directory in the initiative directory"
      },
      "status": null,
      "tasks": null,
      "title": null,
      "upstreamGate": null
    }
  ],
  "problem": {
    "readAt": "2026-03-02T10:00:10.000Z",
    "reason": "PHASES.json is not valid JSON",
    "since": "2026-03-02T10:00:20.000Z"
  },
  "slug": "sign-in",
  "stamp": "stamp-1"
} satisfies InitiativeDetail;
