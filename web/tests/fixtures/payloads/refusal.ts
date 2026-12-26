// Written by the samples test of board-server.
import type { Refusal } from "../../../src/payloads.ts";

// prettier-ignore
export default [
  {
    "error": "give the directory as an absolute path"
  },
  {
    "error": "the session ended at once with exit status 0",
    "output": "usage: claude-cage\n"
  },
  {
    "error": "this session has registered",
    "sid": "s"
  }
] satisfies Refusal[];
