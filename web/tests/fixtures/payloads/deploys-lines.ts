// Written by the samples test of board-server.
import type { DeploysReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "entries": [
    {
      "can": [
        "note",
        "call_off"
      ],
      "disagrees": true,
      "firstDeployment": true,
      "id": "deploy-example-org-shop-42",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 12,
          "state": "confirmed"
        },
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "ready_to_merge",
          "ref": 14,
          "state": "confirmed"
        },
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "gate_waiting",
          "ref": 16,
          "state": "unconfirmed",
          "url": "https://github.com/example-org/shop/actions/runs/9"
        }
      ],
      "needs": "gate",
      "number": 42,
      "order": 1,
      "owner": "example-org",
      "pull": {
        "mergeCommit": "000000000000000000000000000000000000002a",
        "mergedAt": "2026-03-02T10:00:00.000Z",
        "state": "merged"
      },
      "readAt": "2026-03-02T10:00:00.000Z",
      "repo": "shop",
      "requestedAt": "2026-03-02T10:00:00.000Z",
      "requestedBy": "owner",
      "runs": [
        {
          "attachedBy": "commit",
          "jobs": [
            {
              "environment": "production",
              "name": "Ship",
              "state": "waiting_approval",
              "url": "https://github.com/example-org/shop/actions/runs/9/job/1"
            }
          ],
          "name": "Release",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "waiting_approval",
          "url": "https://github.com/example-org/shop/actions/runs/9"
        }
      ],
      "section": "waiting",
      "signals": [],
      "standing": {
        "environment": "production",
        "job": "Ship",
        "kind": "gate"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/42",
      "waits": "needs_hub"
    },
    {
      "can": [
        "note",
        "call_off"
      ],
      "id": "deploy-example-org-shop-43",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "state": "due"
        }
      ],
      "needs": "ready_to_merge",
      "number": 43,
      "order": 2,
      "owner": "example-org",
      "pull": {
        "state": "open"
      },
      "readAt": "2026-03-02T10:00:00.000Z",
      "repo": "shop",
      "requestedAt": "2026-03-02T10:00:00.000Z",
      "requestedBy": "owner",
      "runs": [],
      "section": "waiting",
      "signals": [],
      "standing": {
        "kind": "not_merged"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/43",
      "waits": "needs_hub"
    }
  ],
  "hub": {
    "canStart": false,
    "needing": 2,
    "problem": "AGENT_BOARD_DEPLOY_HUB_DIRECTORY is not set",
    "state": "none"
  },
  "offers": [],
  "stamp": "stamp-1"
} satisfies DeploysReply;
