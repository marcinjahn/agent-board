// Written by the samples test of board-server.
import type { PairingCodeReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "code": "the-pairing-code",
  "expiresInSeconds": 600,
  "link": "https://desk.example.test/#pair=the-pairing-code",
  "qrCode": "<svg></svg>"
} satisfies PairingCodeReply;
