// Written by the samples test of board-server.
import type { MachineReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "cpu": {
    "history": [],
    "state": "measuring"
  },
  "memory": {
    "history": [],
    "state": "measuring"
  },
  "sessions": {
    "list": [],
    "state": "measuring"
  }
} satisfies MachineReply;
