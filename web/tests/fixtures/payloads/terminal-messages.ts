// Written by the samples test of board-server.
import type { TerminalMessage } from "../../../src/payloads.ts";

// prettier-ignore
export default [
  {
    "type": "reset"
  },
  {
    "cols": 80,
    "rows": 24,
    "type": "size"
  },
  {
    "responder": true,
    "type": "responder"
  },
  {
    "type": "alive"
  },
  {
    "exitCode": 0,
    "type": "ended"
  },
  {
    "type": "ended"
  }
] satisfies TerminalMessage[];
