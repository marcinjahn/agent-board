// Written by the samples test of board-server.
import type { UsageReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "accounts": [
    {
      "active": true,
      "ageSeconds": 40,
      "fiveHour": {
        "percent": 62.0,
        "resetsAt": "2030-01-01T06:19:00Z"
      },
      "label": "north",
      "roseSecondsAgo": 40,
      "sevenDay": {
        "percent": 38.0,
        "resetsAt": "2030-01-04T09:05:00Z"
      },
      "status": "ok"
    },
    {
      "active": false,
      "ageSeconds": 40,
      "fiveHour": {
        "percent": 12.5,
        "resetsAt": "2030-01-01T06:19:00Z"
      },
      "label": "south",
      "sevenDay": {
        "percent": 71.0,
        "resetsAt": "2030-01-04T09:05:00Z"
      },
      "status": "ok"
    },
    {
      "ageSeconds": 1560,
      "fiveHour": {
        "percent": 83.0,
        "resetsAt": "2030-01-01T06:19:00Z"
      },
      "label": "harbour",
      "status": "stale"
    },
    {
      "active": false,
      "ageSeconds": 40,
      "fiveHour": {
        "ended": true
      },
      "label": "pier-two",
      "sevenDay": {
        "percent": 27.0,
        "resetsAt": "2030-01-04T09:05:00Z"
      },
      "status": "ok"
    },
    {
      "label": "lighthouse",
      "reason": "sign in again in cswap",
      "status": "sign_in_needed"
    },
    {
      "label": "breakwater",
      "reason": "an API key has no subscription limits",
      "status": "api_key"
    },
    {
      "label": "slipway",
      "reason": "no credentials in cswap",
      "status": "no_credentials"
    },
    {
      "label": "boathouse",
      "status": "error"
    }
  ],
  "accountsLeftOut": 2,
  "activeWithinMinutes": 20,
  "enabled": true,
  "intervalMinutes": 5,
  "readSecondsAgo": 0,
  "state": "ok",
  "warnAtPercent": 80
} satisfies UsageReply;
