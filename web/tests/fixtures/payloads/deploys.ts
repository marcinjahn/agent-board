// Written by the samples test of board-server.
import type { DeploysReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "entries": [
    {
      "can": [
        "note"
      ],
      "hubNote": "The second gate is next",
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
          "kind": "go_on",
          "ref": 14,
          "state": "confirmed"
        }
      ],
      "note": {
        "at": "2026-03-02T10:00:00.000Z",
        "text": "Wait for the migration.\nThen go on."
      },
      "number": 42,
      "offeredBy": "shop",
      "order": 1,
      "owner": "example-org",
      "repo": "shop",
      "requestedAt": "2026-03-02T10:00:00.000Z",
      "requestedBy": "owner",
      "runs": [
        {
          "label": "Deploy",
          "stage": "production",
          "state": "running",
          "url": "https://github.com/example-org/shop/actions/runs/9001"
        }
      ],
      "section": "under_way",
      "signals": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "before": "production"
        }
      ],
      "state": "deploying",
      "title": "Add a cart",
      "url": "https://github.com/example-org/shop/pull/42"
    },
    {
      "can": [
        "note",
        "go_on",
        "call_off"
      ],
      "hold": {
        "before": "staging",
        "since": "2026-03-02T10:00:00.000Z"
      },
      "id": "deploy-example-org-depot-7",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 16,
          "state": "confirmed"
        }
      ],
      "number": 7,
      "order": 2,
      "owner": "example-org",
      "repo": "depot",
      "requestedAt": "2026-03-02T10:00:00.000Z",
      "requestedBy": "owner",
      "runs": [],
      "section": "waiting",
      "signals": [],
      "state": "needs_you",
      "title": null,
      "url": "https://github.com/example-org/depot/pull/7",
      "waits": "held"
    },
    {
      "can": [
        "note"
      ],
      "id": "deploy-example-org-harbor-3",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 18,
          "state": "confirmed"
        }
      ],
      "number": 3,
      "order": 3,
      "owner": "example-org",
      "question": {
        "item": "gate",
        "sid": "hub"
      },
      "repo": "harbor",
      "requestedAt": "2026-03-02T10:00:00.000Z",
      "requestedBy": "owner",
      "runs": [],
      "section": "waiting",
      "signals": [],
      "state": "needs_you",
      "title": null,
      "url": "https://github.com/example-org/harbor/pull/3",
      "waits": "asks"
    },
    {
      "can": [],
      "finishedAt": "2026-03-02T10:00:00.000Z",
      "id": "deploy-example-org-shop-run-9001",
      "lines": [],
      "number": null,
      "order": 4,
      "owner": "example-org",
      "repo": "shop",
      "requestedAt": "2026-03-02T10:00:00.000Z",
      "requestedBy": "hub",
      "runs": [],
      "section": "deployed",
      "signals": [],
      "state": "succeeded",
      "title": "Nightly build",
      "url": "https://github.com/example-org/shop/actions/runs/9001"
    }
  ],
  "hub": {
    "canStart": false,
    "location": "host",
    "needing": 0,
    "notes": true,
    "sid": "hub",
    "since": "2026-03-02T10:00:00.000Z",
    "state": "running",
    "toAccept": {
      "sid": "by-hand",
      "title": "Deploys by hand"
    }
  },
  "offers": [
    {
      "item": "quay",
      "number": 4,
      "owner": "example-org",
      "repo": "harbor",
      "sid": "shop",
      "title": "Add a quay",
      "url": "https://github.com/example-org/harbor/pull/4"
    }
  ],
  "stamp": "stamp-1"
} satisfies DeploysReply;
