// Written by the samples test of board-server.
import type { TaskChangesAnswer } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "changes": {
    "files": [
      {
        "added": 0,
        "change": "deleted",
        "diff": {
          "state": "folded"
        },
        "path": "Cargo.lock",
        "removed": 1
      },
      {
        "change": "added",
        "diff": {
          "after": 9,
          "state": "binary"
        },
        "path": "logo.bin"
      },
      {
        "added": 1,
        "change": "added",
        "diff": {
          "state": "shown",
          "text": "diff --git a/notes.txt b/notes.txt\nnew file mode 100644\n--- /dev/null\n+++ b/notes.txt\n@@ -0,0 +1 @@\n+numbat notes\n"
        },
        "path": "notes.txt",
        "removed": 0
      },
      {
        "added": 1,
        "change": "modified",
        "diff": {
          "state": "shown",
          "text": "diff --git a/src/a.rs b/src/a.rs\nindex 8dfd32c9aac435f09e0b82064f93a0f757677486..12b0afc62912c1a363c778e64f3161c8fa1c0eea 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1,2 @@\n numbat\n+numbat more\n"
        },
        "path": "src/a.rs",
        "removed": 0
      },
      {
        "added": 0,
        "change": "added",
        "diff": {
          "state": "shown",
          "text": "diff --git a/src/b.rs b/src/b.rs\nnew file mode 100644\n"
        },
        "path": "src/b.rs",
        "removed": 0
      }
    ],
    "from": "workingFiles",
    "moreFiles": 0,
    "sum": {
      "added": 2,
      "files": 5,
      "removed": 1,
      "uncounted": 1
    }
  }
} satisfies TaskChangesAnswer;
