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
      "id": "deploy-example-org-shop-42",
      "lines": [
        {
          "at": "2026-03-02T10:00:00.000Z",
          "kind": "requested",
          "ref": 12,
          "state": "confirmed"
        }
      ],
      "notRead": {
        "until": "2026-03-02T10:00:00.000Z",
        "why": "limit"
      },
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
      "runs": [],
      "section": "waiting",
      "signals": [],
      "standing": {
        "at": "2026-03-02T10:00:00.000Z",
        "kind": "merged"
      },
      "state": "requested",
      "title": null,
      "url": "https://github.com/example-org/shop/pull/42",
      "waits": "needs_hub"
    }
  ],
  "hub": {
    "canStart": false,
    "needing": 1,
    "problem": "AGENT_BOARD_DEPLOY_HUB_DIRECTORY is not set",
    "state": "none"
  },
  "offers": [],
  "stamp": "stamp-1"
} satisfies DeploysReply;
