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
      "completedAt": "2026-02-24T16:40:00Z",
      "description": "Sessions are kept by tokens that expire.",
      "ended": "2026-02-24T16:40:00Z",
      "id": "1",
      "leftOut": null,
      "prUrl": "https://git.example/app/pull/1",
      "problem": null,
      "says": {
        "mark": "done",
        "short": "done, state of the pull request not known",
        "text": "done, state of the pull request not known"
      },
      "startedAt": "2026-02-23T08:15:00Z",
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
      "completedAt": null,
      "description": "You can sign in on a page of your own. It says what went wrong.",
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
        "short": "TASKS.json is not valid JSON",
        "text": "TASKS.json is not valid JSON"
      },
      "startedAt": "2026-03-02T08:00:00Z",
      "status": "in_progress",
      "tasks": [
        {
          "blockedBy": [],
          "completedAt": "2026-03-02T08:45:00Z",
          "decision": "approved",
          "description": "The fields to sign in with.",
          "id": "1",
          "model": "opus",
          "outcome": "issues_found",
          "result": "The form is in place, with a field for the name and one for the password. 18 unit tests pass.",
          "says": {
            "mark": "done",
            "text": "done"
          },
          "startedAt": "2026-03-02T08:00:00Z",
          "status": "completed",
          "title": "Form",
          "type": "implementation"
        },
        {
          "blockedBy": [
            "1"
          ],
          "completedAt": null,
          "decision": null,
          "description": null,
          "id": "2",
          "model": "sonnet",
          "outcome": null,
          "says": {
            "mark": "other",
            "text": "its session has ended"
          },
          "startedAt": "2026-03-02T08:45:00Z",
          "status": "in_progress",
          "title": "Errors",
          "type": "implementation"
        },
        {
          "blockedBy": [
            "2"
          ],
          "completedAt": null,
          "decision": null,
          "description": null,
          "id": "3",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "waiting",
            "text": "waiting for Task 2"
          },
          "startedAt": null,
          "status": "pending",
          "title": "Texts",
          "type": "decision"
        },
        {
          "blockedBy": [],
          "completedAt": null,
          "decision": null,
          "description": null,
          "id": "4",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "open",
            "text": "ready since 2026-03-02 08:00 · its session has ended"
          },
          "startedAt": null,
          "status": "pending",
          "title": "Colours",
          "type": null
        },
        {
          "blockedBy": [],
          "completedAt": null,
          "decision": null,
          "description": null,
          "id": "5",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "other",
            "text": "on hold"
          },
          "startedAt": null,
          "status": "on_hold",
          "title": "Animation",
          "type": null
        },
        {
          "blockedBy": [],
          "completedAt": null,
          "decision": null,
          "description": null,
          "id": "6",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "other",
            "text": "no status"
          },
          "startedAt": null,
          "status": null,
          "title": null,
          "type": null
        }
      ],
      "title": "Login page",
      "upstreamGate": "the tokens are live",
      "waitsFor": []
    },
    {
      "blockedBy": [
        "2"
      ],
      "branch": null,
      "changed": "2026-03-02T09:30:00Z",
      "commitUrl": null,
      "completedAt": null,
      "description": null,
      "id": "3",
      "leftOut": null,
      "prUrl": null,
      "problem": null,
      "says": {
        "mark": "waiting",
        "short": "after 2 · its split into tasks is not finished",
        "text": "waiting for Phase 2, its split into tasks is not finished"
      },
      "splitStartedAt": "2026-03-02T09:00:00Z",
      "startedAt": null,
      "status": "pending",
      "tasks": [],
      "title": "Log-out",
      "upstreamGate": null,
      "waitsFor": [
        "2"
      ]
    },
    {
      "blockedBy": [],
      "branch": null,
      "commitUrl": null,
      "completedAt": null,
      "description": null,
      "id": "4",
      "leftOut": null,
      "prUrl": null,
      "problem": null,
      "says": {
        "mark": "open",
        "short": "not started",
        "text": "not started, not split into tasks yet"
      },
      "startedAt": null,
      "status": "pending",
      "tasks": null,
      "title": "Audit",
      "upstreamGate": null,
      "waitsFor": []
    },
    {
      "blockedBy": [],
      "branch": null,
      "changed": "2026-03-02T09:30:00Z",
      "commitUrl": null,
      "completedAt": null,
      "description": null,
      "ended": "2026-03-02T09:30:00Z",
      "id": "5",
      "leftOut": null,
      "prUrl": null,
      "problem": null,
      "says": {
        "mark": "warn",
        "short": "marked done, but Task 1 is not",
        "text": "marked done, but Task 1 is not"
      },
      "startedAt": null,
      "status": "completed",
      "tasks": [
        {
          "blockedBy": [],
          "completedAt": null,
          "decision": null,
          "description": null,
          "id": "1",
          "model": null,
          "outcome": null,
          "says": {
            "mark": "open",
            "text": "not started"
          },
          "startedAt": null,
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
      "completedAt": null,
      "description": null,
      "id": "6",
      "leftOut": null,
      "prUrl": null,
      "problem": null,
      "says": {
        "mark": "other",
        "short": "on hold",
        "text": "on hold"
      },
      "startedAt": null,
      "status": "on_hold",
      "tasks": null,
      "title": "Passkeys",
      "upstreamGate": null,
      "waitsFor": []
    },
    {
      "blockedBy": [],
      "branch": null,
      "commitUrl": null,
      "completedAt": null,
      "description": null,
      "id": "7",
      "leftOut": null,
      "prUrl": null,
      "problem": "the phase does not name one directory in the initiative directory",
      "problemSince": "2026-03-02T10:00:00.000Z",
      "says": {
        "mark": "warn",
        "short": "the phase does not name one directory in the initiative directory",
        "text": "the phase does not name one directory in the initiative directory"
      },
      "startedAt": null,
      "status": null,
      "tasks": null,
      "title": null,
      "upstreamGate": null,
      "waitsFor": []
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
