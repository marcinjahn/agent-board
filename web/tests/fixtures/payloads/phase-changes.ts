// Written by the samples test of board-server.
import type { PhaseChangesAnswer } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "changes": {
    "compareUrl": "https://github.com/example/project/compare/0123456789abcdef...89abcdef01234567",
    "endsAt": "Add settings",
    "files": [
      {
        "added": 1,
        "change": "added",
        "diff": {
          "reason": "denied",
          "state": "notShown"
        },
        "path": ".env",
        "removed": 0
      },
      {
        "added": 1,
        "change": "added",
        "diff": {
          "state": "folded"
        },
        "path": "Cargo.lock",
        "removed": 0
      },
      {
        "added": 1,
        "change": "added",
        "diff": {
          "state": "shown",
          "text": "diff --git a/keys.vault b/keys.vault\nnew file mode 100644\nindex 0000000000000000000000000000000000000000..8dfd32c9aac435f09e0b82064f93a0f757677486\n--- /dev/null\n+++ b/keys.vault\n@@ -0,0 +1 @@\n+numbat\n"
        },
        "path": "keys.vault",
        "removed": 0
      },
      {
        "added": 1,
        "change": "modified",
        "diff": {
          "state": "shown",
          "text": "diff --git a/src/a.rs b/src/a.rs\nindex 3367afdbbf91e638efe983616377c60477cc6612..8dfd32c9aac435f09e0b82064f93a0f757677486 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1 +1 @@\n-old\n+numbat\n"
        },
        "path": "src/a.rs",
        "removed": 1
      }
    ],
    "moreFiles": 0,
    "sum": {
      "added": 4,
      "files": 4,
      "removed": 1,
      "uncounted": 0
    },
    "tasks": [
      {
        "files": [
          {
            "added": 1,
            "change": "added",
            "diff": {
              "reason": "denied",
              "state": "notShown"
            },
            "path": ".env",
            "removed": 0
          },
          {
            "added": 1,
            "change": "added",
            "diff": {
              "state": "folded"
            },
            "path": "Cargo.lock",
            "removed": 0
          },
          {
            "added": 1,
            "change": "added",
            "diff": {
              "state": "onRequest"
            },
            "path": "keys.vault",
            "removed": 0
          },
          {
            "added": 1,
            "change": "modified",
            "diff": {
              "state": "onRequest"
            },
            "path": "src/a.rs",
            "removed": 1
          }
        ],
        "moreFiles": 0,
        "subject": "Add settings",
        "sum": {
          "added": 4,
          "files": 4,
          "removed": 1,
          "uncounted": 0
        },
        "task": "1",
        "url": "https://github.com/example/project/commit/0123456789abcdef0123456789abcdef01234567"
      }
    ]
  }
} satisfies PhaseChangesAnswer;
