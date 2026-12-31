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
      "id": "deploy-example-org-shop-41",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 12,
          "state": "confirmed"
        }
      ],
      "number": 41,
      "order": 1,
      "owner": "example-org",
      "pull": {
        "mergeCommit": "0000000000000000000000000000000000000029",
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
          "finishedAt": "2026-03-02T10:00:00.000Z",
          "jobs": [
            {
              "finishedAt": "2026-03-02T10:00:00.000Z",
              "name": "Build",
              "startedAt": "2026-03-02T10:00:00.000Z",
              "state": "succeeded",
              "url": "https://github.com/example-org/shop/actions/runs/8/job/1"
            },
            {
              "finishedAt": "2026-03-02T10:00:00.000Z",
              "name": "Ship",
              "startedAt": "2026-03-02T10:00:00.000Z",
              "state": "succeeded",
              "url": "https://github.com/example-org/shop/actions/runs/8/job/2"
            }
          ],
          "name": "Release",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "succeeded",
          "url": "https://github.com/example-org/shop/actions/runs/8"
        }
      ],
      "section": "under_way",
      "signals": [],
      "standing": {
        "at": "2026-03-02T10:00:00.000Z",
        "kind": "done"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/41"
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
          "ref": 16,
          "state": "confirmed"
        }
      ],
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
      "section": "under_way",
      "signals": [],
      "standing": {
        "kind": "not_merged"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/43",
      "waiting": [
        {
          "for": "merged",
          "sid": "s",
          "since": "2026-03-02T10:00:00.000Z",
          "title": "Waits for the shop"
        },
        {
          "for": "deployed",
          "sid": "s",
          "since": "2026-03-02T10:00:00.000Z",
          "title": "Waits for the shop"
        }
      ]
    }
  ],
  "followed": [
    {
      "eta": "2026-03-02T10:00:00.000Z",
      "number": 42,
      "owner": "example-org",
      "pull": {
        "mergeCommit": "000000000000000000000000000000000000002a",
        "mergedAt": "2026-03-02T10:00:00.000Z",
        "state": "merged"
      },
      "readAt": "2026-03-02T10:00:00.000Z",
      "repo": "shop",
      "runs": [
        {
          "attachedBy": "commit",
          "jobs": [
            {
              "name": "Build",
              "startedAt": "2026-03-02T10:00:00.000Z",
              "state": "running",
              "step": "Compile",
              "url": "https://github.com/example-org/shop/actions/runs/9/job/1"
            },
            {
              "name": "Ship",
              "state": "expected"
            }
          ],
          "name": "Release",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "running",
          "url": "https://github.com/example-org/shop/actions/runs/9"
        }
      ],
      "standing": {
        "at": "2026-03-02T10:00:00.000Z",
        "job": "Build",
        "kind": "deploying"
      },
      "title": "Add a cart",
      "url": "https://github.com/example-org/shop/pull/42",
      "waiting": [
        {
          "for": "deployed",
          "sid": "s",
          "since": "2026-03-02T10:00:00.000Z",
          "title": "Waits for the shop"
        }
      ]
    },
    {
      "notRead": {
        "why": "failed"
      },
      "number": 47,
      "owner": "example-org",
      "repo": "shop",
      "title": "Add a quay",
      "url": "https://github.com/example-org/shop/pull/47",
      "waiting": [
        {
          "for": "deployed",
          "sid": "s",
          "since": "2026-03-02T10:00:00.000Z",
          "title": "Waits for the shop"
        }
      ]
    }
  ],
  "hub": {
    "canStart": false,
    "location": "host",
    "needing": 0,
    "notes": true,
    "sid": "hub",
    "since": "2026-03-02T10:00:00.000Z",
    "state": "running"
  },
  "offers": [],
  "stamp": "stamp-1"
} satisfies DeploysReply;
