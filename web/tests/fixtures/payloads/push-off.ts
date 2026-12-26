// Written by the samples test of board-server.
import type { PushReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "maySubscribe": false,
  "on": false,
  "reason": "the setting is not on",
  "reasonNot": "push notifications are off: the setting is not on"
} satisfies PushReply;
