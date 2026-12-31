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
      "url": "https://github.com/example-org/shop/pull/43"
    },
    {
      "can": [
        "note",
        "call_off"
      ],
      "disagrees": true,
      "id": "deploy-example-org-shop-44",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 18,
          "state": "confirmed"
        }
      ],
      "number": 44,
      "order": 3,
      "owner": "example-org",
      "pull": {
        "mergeCommit": "000000000000000000000000000000000000002c",
        "mergedAt": "2026-03-02T10:00:00.000Z",
        "state": "merged"
      },
      "readAt": "2026-03-02T10:00:00.000Z",
      "repo": "shop",
      "requestedAt": "2026-03-02T10:00:00.000Z",
      "requestedBy": "owner",
      "runs": [],
      "section": "under_way",
      "signals": [],
      "standing": {
        "at": "2026-03-02T10:00:00.000Z",
        "kind": "merged"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/44"
    },
    {
      "can": [
        "note",
        "call_off"
      ],
      "disagrees": true,
      "id": "deploy-example-org-shop-45",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 20,
          "state": "confirmed"
        }
      ],
      "number": 45,
      "order": 4,
      "owner": "example-org",
      "pull": {
        "mergeCommit": "000000000000000000000000000000000000002d",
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
              "finishedAt": "2026-03-02T10:00:00.000Z",
              "name": "Build",
              "startedAt": "2026-03-02T10:00:00.000Z",
              "state": "succeeded",
              "url": "https://github.com/example-org/shop/actions/runs/45/job/1"
            },
            {
              "environment": "production",
              "name": "Ship",
              "state": "waiting_approval",
              "url": "https://github.com/example-org/shop/actions/runs/45/job/2"
            }
          ],
          "name": "Release",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "waiting_approval",
          "url": "https://github.com/example-org/shop/actions/runs/45"
        }
      ],
      "section": "under_way",
      "signals": [],
      "standing": {
        "environment": "production",
        "job": "Ship",
        "kind": "gate"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/45"
    },
    {
      "can": [
        "note"
      ],
      "disagrees": true,
      "id": "deploy-example-org-shop-46",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 22,
          "state": "confirmed"
        }
      ],
      "number": 46,
      "order": 5,
      "owner": "example-org",
      "pull": {
        "mergeCommit": "000000000000000000000000000000000000002e",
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
              "state": "failed",
              "url": "https://github.com/example-org/shop/actions/runs/46/job/1"
            }
          ],
          "label": "Deploy",
          "name": "Release",
          "stage": "production",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "running",
          "url": "https://github.com/example-org/shop/actions/runs/46"
        }
      ],
      "section": "under_way",
      "signals": [],
      "standing": {
        "at": "2026-03-02T10:00:00.000Z",
        "job": "Build",
        "kind": "failed"
      },
      "state": "deploying",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/46"
    },
    {
      "can": [
        "note",
        "call_off"
      ],
      "id": "deploy-example-org-shop-47",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 24,
          "state": "confirmed"
        }
      ],
      "notRead": {
        "why": "failed"
      },
      "number": 47,
      "order": 6,
      "owner": "example-org",
      "repo": "shop",
      "requestedAt": "2026-03-02T10:00:00.000Z",
      "requestedBy": "owner",
      "runs": [],
      "section": "under_way",
      "signals": [],
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/47"
    },
    {
      "ambiguous": true,
      "can": [
        "note",
        "call_off"
      ],
      "disagrees": true,
      "eta": "2026-03-02T10:00:00.000Z",
      "id": "deploy-example-org-shop-48",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 26,
          "state": "confirmed"
        }
      ],
      "number": 48,
      "order": 7,
      "owner": "example-org",
      "pull": {
        "mergeCommit": "0000000000000000000000000000000000000030",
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
              "name": "Test",
              "startedAt": "2026-03-02T10:00:00.000Z",
              "state": "succeeded",
              "url": "https://github.com/example-org/shop/actions/runs/48/job/1"
            }
          ],
          "name": "Release",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "succeeded",
          "url": "https://github.com/example-org/shop/actions/runs/48"
        },
        {
          "attachedBy": "guess",
          "jobs": [
            {
              "name": "Build",
              "startedAt": "2026-03-02T10:00:00.000Z",
              "state": "running",
              "url": "https://github.com/example-org/shop/actions/runs/50/job/1"
            },
            {
              "name": "Ship",
              "state": "expected"
            }
          ],
          "name": "Release",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "running",
          "url": "https://github.com/example-org/shop/actions/runs/50"
        }
      ],
      "section": "under_way",
      "signals": [],
      "standing": {
        "at": "2026-03-02T10:00:00.000Z",
        "job": "Build",
        "kind": "deploying"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/48"
    },
    {
      "ambiguous": true,
      "can": [
        "note",
        "call_off"
      ],
      "disagrees": true,
      "eta": "2026-03-02T10:00:00.000Z",
      "id": "deploy-example-org-shop-49",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 28,
          "state": "confirmed"
        }
      ],
      "number": 49,
      "order": 8,
      "owner": "example-org",
      "pull": {
        "mergeCommit": "0000000000000000000000000000000000000031",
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
              "name": "Test",
              "startedAt": "2026-03-02T10:00:00.000Z",
              "state": "succeeded",
              "url": "https://github.com/example-org/shop/actions/runs/49/job/1"
            }
          ],
          "name": "Release",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "succeeded",
          "url": "https://github.com/example-org/shop/actions/runs/49"
        },
        {
          "attachedBy": "guess",
          "jobs": [
            {
              "name": "Build",
              "startedAt": "2026-03-02T10:00:00.000Z",
              "state": "running",
              "url": "https://github.com/example-org/shop/actions/runs/50/job/1"
            },
            {
              "name": "Ship",
              "state": "expected"
            }
          ],
          "name": "Release",
          "startedAt": "2026-03-02T10:00:00.000Z",
          "state": "running",
          "url": "https://github.com/example-org/shop/actions/runs/50"
        }
      ],
      "section": "under_way",
      "signals": [],
      "standing": {
        "at": "2026-03-02T10:00:00.000Z",
        "job": "Build",
        "kind": "deploying"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/49"
    },
    {
      "can": [
        "note",
        "call_off"
      ],
      "eta": "2026-03-02T10:00:00.000Z",
      "id": "deploy-example-org-shop-42",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 30,
          "state": "confirmed"
        }
      ],
      "number": 42,
      "order": 9,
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
      "section": "under_way",
      "signals": [],
      "standing": {
        "at": "2026-03-02T10:00:00.000Z",
        "job": "Build",
        "kind": "deploying"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/42"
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
