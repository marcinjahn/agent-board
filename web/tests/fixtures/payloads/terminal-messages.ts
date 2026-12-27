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
    "answered": 0,
    "cols": 80,
    "generation": 2,
    "outcome": "refused",
    "owner": "you",
    "rows": 24,
    "type": "sizeFact"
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
