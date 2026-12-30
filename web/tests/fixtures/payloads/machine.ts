// Written by the samples test of board-server.
import type { MachineReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "cpu": {
    "history": [
      {
        "at": "2030-01-01T04:00:05.000Z",
        "percent": 34.0
      },
      {
        "at": "2030-01-01T04:00:10.000Z",
        "percent": 61.0
      },
      {
        "at": "2030-01-01T04:00:15.000Z",
        "percent": 47.0
      },
      {
        "at": "2030-01-01T04:00:20.000Z",
        "percent": 42.0
      }
    ],
    "percent": 42.0,
    "state": "ok"
  },
  "memory": {
    "history": [
      {
        "at": "2030-01-01T04:00:00.000Z",
        "usedBytes": 6979321856
      },
      {
        "at": "2030-01-01T04:00:05.000Z",
        "usedBytes": 7516192768
      },
      {
        "at": "2030-01-01T04:00:10.000Z",
        "usedBytes": 8589934592
      },
      {
        "at": "2030-01-01T04:00:15.000Z",
        "usedBytes": 9126805504
      },
      {
        "at": "2030-01-01T04:00:20.000Z",
        "usedBytes": 9771051008
      }
    ],
    "state": "ok",
    "totalBytes": 17179869184,
    "usedBytes": 9771051008
  },
  "sessions": {
    "list": [
      {
        "sessionId": "sample-new",
        "state": "measuring"
      },
      {
        "sessionId": "sample-unreadable",
        "state": "cannot_be_read"
      },
      {
        "cpuPercent": 6.0,
        "memoryBytes": 1503238144,
        "sessionId": "sample-working",
        "state": "ok"
      }
    ],
    "other": {
      "cpuPercent": 36.0,
      "memoryBytes": 8267812864
    },
    "state": "ok"
  }
} satisfies MachineReply;
