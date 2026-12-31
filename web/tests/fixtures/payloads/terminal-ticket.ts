// Written by the samples test of board-server.
import type { TerminalTicketReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "expiresInSeconds": 30,
  "ticket": "the-terminal-ticket"
} satisfies TerminalTicketReply;
