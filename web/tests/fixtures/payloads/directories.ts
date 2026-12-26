// Written by the samples test of board-server.
import type { DirectoriesReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "directories": [
    "api",
    "web"
  ],
  "parent": "/home/user",
  "path": "/home/user/app"
} satisfies DirectoriesReply;
