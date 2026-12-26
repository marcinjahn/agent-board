// Written by the samples test of board-server.
import type { AddressesReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "addresses": [
    {
      "address": "127.0.0.1",
      "class": "private",
      "kind": "loopback",
      "listening": true,
      "url": "http://127.0.0.1:47433/"
    },
    {
      "address": "203.0.113.5",
      "class": "public",
      "kind": "listen address",
      "listening": true
    },
    {
      "address": "2001:db8::5",
      "class": "public",
      "kind": "listen address",
      "listening": false,
      "problem": "the address is in use"
    },
    {
      "address": "203.0.113.6",
      "class": "public",
      "kind": "listen address",
      "listening": false
    },
    {
      "address": "board.local",
      "kind": "host name",
      "nameCheck": "passed",
      "phoneLink": true,
      "qrCode": "api/qr?address=board.local",
      "url": "http://board.local:47433/"
    },
    {
      "address": "board.example",
      "kind": "host name",
      "qrCode": "api/qr?address=board.example",
      "url": "http://board.example:47433/"
    }
  ],
  "publicAddressesAllowed": true,
  "wildcardConfigured": false
} satisfies AddressesReply;
