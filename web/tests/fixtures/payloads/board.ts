// Written by the samples test of board-server.
import type { BoardReply } from "../../../src/payloads.ts";

// prettier-ignore
export default {
  "command": "/checkout/bin/agent-board",
  "deploys": {
    "calls": [],
    "offered": 1,
    "stamp": "stamp-1",
    "underWay": 1,
    "waiting": 0
  },
  "images": {
    "maxBytes": 5242880,
    "types": [
      "image/png",
      "image/jpeg",
      "image/gif",
      "image/webp"
    ]
  },
  "moved": {
    "before": "login"
  },
  "sessions": [
    {
      "controllable": true,
      "cwd": "/work/audit",
      "derivedState": {
        "reason": "interrupted",
        "since": "2026-03-02T10:00:00.000Z",
        "state": "your_turn"
      },
      "ending": {
        "state": "ending"
      },
      "id": "audit",
      "images": true,
      "items": [],
      "live": true,
      "location": "host",
      "name": "audit",
      "needsYou": 0,
      "takesMessages": false,
      "updatedAt": "2026-03-02T10:00:00.000Z"
    },
    {
      "controllable": true,
      "cwd": "/work/checkout",
      "declaredViews": [
        "initiative"
      ],
      "derivedNow": {
        "at": "2026-03-02T10:00:00.000Z",
        "text": "Runs the tests"
      },
      "derivedState": {
        "reason": "prompt",
        "since": "2026-03-02T10:00:00.000Z",
        "state": "working",
        "turnStartedAt": "2026-03-02T10:00:00.000Z"
      },
      "displayedTitle": "Checkout page",
      "id": "checkout",
      "images": true,
      "initiative": {
        "counts": {
          "completed": 2,
          "in_progress": 1,
          "on_hold": 1,
          "pending": 2
        },
        "current": {
          "changed": "2026-03-02T09:30:00Z",
          "done": 1,
          "id": "2",
          "says": {
            "mark": "running",
            "short": "",
            "text": "working: Errors"
          },
          "split": true,
          "title": "Login page",
          "total": 6
        },
        "currentCount": 1,
        "groups": {
          "completed": 1,
          "next": 4,
          "waiting": 0,
          "work": 2
        },
        "problem": null,
        "slug": "sign-in",
        "stamp": "stamp-1",
        "total": 7
      },
      "items": [
        {
          "createdAt": "2026-03-02T10:00:00.000Z",
          "id": "colour",
          "kind": "decision",
          "options": [
            {
              "detail": "As the logo",
              "label": "Blue"
            },
            {
              "label": "Green"
            }
          ],
          "order": 1,
          "recommended": "Blue",
          "seq": 2,
          "status": "open",
          "title": "Which colour has the button?",
          "unblocks": "The checkout page",
          "updatedAt": "2026-03-02T10:00:00.000Z",
          "why": "The design has two."
        },
        {
          "commands": [
            {
              "label": "Restart",
              "text": "systemctl restart shop"
            }
          ],
          "id": "restart",
          "kind": "action",
          "linkLabel": "How to",
          "note": "Takes a minute.",
          "pending": true,
          "seq": 3,
          "status": "open",
          "title": "Restart the service",
          "typed": "sending",
          "updatedAt": "2026-03-02T10:00:00.000Z",
          "url": "https://docs.example/restart",
          "user": {
            "done": true,
            "note": "It took two.",
            "seq": 4
          }
        },
        {
          "id": "size",
          "kind": "decision",
          "pending": true,
          "seq": 3,
          "status": "open",
          "title": "Which size?",
          "typed": "unconfirmed",
          "user": {
            "answer": "Large",
            "by": "agent",
            "seq": 5
          }
        },
        {
          "id": "font",
          "kind": "decision",
          "pending": true,
          "seq": 3,
          "status": "open",
          "title": "Which font?",
          "typed": "failed",
          "user": {
            "answer": "Serif",
            "seq": 6
          }
        },
        {
          "id": "logo",
          "kind": "decision",
          "seq": 3,
          "status": "open",
          "title": "Which logo?",
          "typed": "delivered",
          "user": {
            "answer": "The new one",
            "seq": 7
          }
        },
        {
          "automatic": true,
          "checks": "passing",
          "deploy": {
            "can": true
          },
          "deployReady": true,
          "id": "pull-request",
          "kind": "pr",
          "prState": "open",
          "prStateRead": "2026-03-02T10:00:00.000Z",
          "seq": 8,
          "status": "open",
          "title": "Checkout page",
          "updatedAt": "2026-03-02T10:00:00.000Z",
          "url": "https://github.com/example-org/shop/pull/42"
        },
        {
          "deploy": {
            "id": "deploy-shop-41",
            "state": "deploying"
          },
          "id": "basket",
          "kind": "pr",
          "seq": 1,
          "status": "open",
          "title": "Basket",
          "updatedAt": "2026-03-02T10:00:00.000Z",
          "url": "https://github.com/example-org/shop/pull/41"
        },
        {
          "id": "review",
          "kind": "waiting",
          "resolvedAt": "2026-03-02T10:00:00.000Z",
          "seq": 1,
          "status": "done",
          "title": "Review of the texts",
          "updatedAt": "2026-03-02T10:00:00.000Z"
        },
        {
          "body": "The new page adds **40** tests.\n\n- 4 minutes before\n- 8 minutes now\n",
          "createdAt": "2026-03-02T10:00:00.000Z",
          "id": "slow-tests",
          "kind": "report",
          "seq": 9,
          "status": "open",
          "title": "The tests take twice as long",
          "tone": "warning",
          "updatedAt": "2026-03-02T10:00:00.000Z"
        },
        {
          "body": "Tried in `Firefox`, `Chrome` and `Safari`.",
          "createdAt": "2026-03-02T10:00:00.000Z",
          "id": "browsers",
          "kind": "report",
          "pending": true,
          "seq": 8,
          "status": "open",
          "title": "The page works in every browser",
          "updatedAt": "2026-03-02T10:00:00.000Z",
          "user": {
            "answer": "Try it on a phone too",
            "seq": 9
          }
        },
        {
          "createdAt": "2026-03-02T10:00:00.000Z",
          "id": "prices",
          "kind": "report",
          "resolvedAt": "2026-03-02T10:00:00.000Z",
          "seq": 1,
          "status": "done",
          "title": "Prices are shown with tax",
          "updatedAt": "2026-03-02T10:00:00.000Z"
        }
      ],
      "live": true,
      "location": "host",
      "mirroredItems": [
        {
          "callId": "call-2",
          "id": "dialog:0",
          "kind": "question",
          "openedAt": "2026-03-02T10:00:00.000Z",
          "questions": [
            {
              "options": [
                {
                  "description": "As the logo",
                  "label": "Blue"
                },
                {
                  "label": "Green"
                }
              ],
              "question": "Which colour?"
            }
          ]
        },
        {
          "description": "Lists the files",
          "id": "dialog:1",
          "kind": "permission",
          "openedAt": "2026-03-02T10:00:00.000Z",
          "subagent": true,
          "tool": "Bash"
        }
      ],
      "name": "checkout",
      "needsYou": 1,
      "takesMessages": false,
      "updatedAt": "2026-03-02T10:00:00.000Z",
      "views": [
        "initiative"
      ]
    },
    {
      "archived": true,
      "controllable": false,
      "declaredViews": [
        "deployments"
      ],
      "finishedAt": "2026-03-02T10:00:00.000Z",
      "finishedNote": "Both are live.",
      "id": "deployments",
      "items": [
        {
          "createdAt": "2026-03-02T10:00:00Z",
          "deployState": "deploying",
          "id": "deploy-shop-41",
          "kind": "deploy",
          "number": 41,
          "order": 1,
          "repo": "shop",
          "requestedAt": "2026-03-02T10:00:00Z",
          "runs": [
            {
              "label": "Deploy",
              "stage": "production",
              "state": "running",
              "url": "https://github.com/example-org/shop/actions/runs/7"
            }
          ],
          "seq": 5,
          "status": "open",
          "title": "Basket",
          "updatedAt": "2026-03-02T10:00:00Z",
          "url": "https://github.com/example-org/shop/pull/41"
        }
      ],
      "live": false,
      "needsYou": 0,
      "updatedAt": "2026-03-02T10:00:00.000Z",
      "views": [
        "deployments"
      ]
    },
    {
      "controllable": true,
      "cwd": "/work/login",
      "derivedState": {
        "reason": "finished",
        "since": "2026-03-02T10:00:00.000Z",
        "state": "your_turn"
      },
      "excerpt": "The login page is ready.",
      "id": "login",
      "items": [],
      "live": true,
      "location": "cage",
      "mirroredItems": [
        {
          "callId": "call-1",
          "ended": {
            "answers": [
              {
                "answer": "Blue",
                "question": "Which colour?"
              }
            ],
            "at": "2026-03-02T10:00:00.000Z",
            "how": "answered"
          },
          "id": "dialog:0",
          "kind": "question",
          "openedAt": "2026-03-02T10:00:00.000Z",
          "questions": [
            {
              "options": [
                {
                  "description": "As the logo",
                  "label": "Blue"
                },
                {
                  "label": "Green"
                }
              ],
              "question": "Which colour?"
            }
          ]
        },
        {
          "callId": "call-2",
          "ended": {
            "at": "2026-03-02T10:00:00.000Z",
            "how": "approved"
          },
          "id": "dialog:1",
          "kind": "plan",
          "openedAt": "2026-03-02T10:00:00.000Z"
        },
        {
          "callId": "call-3",
          "ended": {
            "at": "2026-03-02T10:00:00.000Z",
            "how": "dismissed"
          },
          "id": "dialog:2",
          "kind": "question",
          "openedAt": "2026-03-02T10:00:00.000Z",
          "questions": [
            {
              "options": [
                {
                  "description": "As the logo",
                  "label": "Blue"
                },
                {
                  "label": "Green"
                }
              ],
              "question": "Which colour?"
            }
          ]
        },
        {
          "callId": "call-4",
          "ended": {
            "at": "2026-03-02T10:00:00.000Z",
            "how": "rejected"
          },
          "id": "dialog:3",
          "kind": "plan",
          "openedAt": "2026-03-02T10:00:00.000Z"
        },
        {
          "description": "Removes the build",
          "ended": {
            "at": "2026-03-02T10:00:00.000Z",
            "how": "denied_or_dismissed"
          },
          "id": "dialog:4",
          "kind": "permission",
          "openedAt": "2026-03-02T10:00:00.000Z",
          "tool": "Bash"
        }
      ],
      "name": "login",
      "needsYou": 0,
      "takesMessages": false,
      "updatedAt": "2026-03-02T10:00:00.000Z"
    },
    {
      "controllable": true,
      "cwd": "/work/payments",
      "id": "payments",
      "images": true,
      "items": [],
      "live": true,
      "location": "host",
      "messages": [
        {
          "id": "m0",
          "state": "delivered"
        },
        {
          "error": "typing it into the session failed",
          "id": "m1",
          "state": "failed"
        }
      ],
      "name": "payments",
      "needsYou": 0,
      "tag": "teal",
      "takesMessages": true,
      "windowNotice": "This session's window has no workspace of its own, because the monitors are powered off; it will appear on the workspace a monitor shows when the monitors come on"
    },
    {
      "controllable": true,
      "cwd": "/work/reports",
      "derivedState": {
        "reason": "interrupted",
        "since": "2026-03-02T10:00:00.000Z",
        "state": "your_turn"
      },
      "ending": {
        "state": "ended"
      },
      "id": "reports",
      "images": true,
      "items": [],
      "live": true,
      "location": "host",
      "name": "reports",
      "needsYou": 0,
      "takesMessages": false,
      "updatedAt": "2026-03-02T10:00:00.000Z"
    },
    {
      "controllable": true,
      "cwd": "/work/search",
      "declaredViews": [
        "initiative"
      ],
      "derivedState": {
        "reason": "permission",
        "since": "2026-03-02T10:00:00.000Z",
        "state": "blocked"
      },
      "ending": {
        "reason": "cannot reach session search: it did not report its own process id",
        "state": "failed"
      },
      "id": "search",
      "images": true,
      "initiative": {
        "counts": {},
        "current": null,
        "currentCount": 0,
        "groups": {
          "completed": 0,
          "next": 0,
          "waiting": 0,
          "work": 0
        },
        "problem": {
          "readAt": "2026-03-02T10:00:00.000Z",
          "reason": "PHASES.json is not valid JSON",
          "since": "2026-03-02T10:00:00.000Z"
        },
        "slug": "empty",
        "stamp": "stamp-1",
        "total": 0
      },
      "items": [],
      "live": true,
      "location": "host",
      "mirroredItems": [
        {
          "ended": {
            "at": "2026-03-02T10:00:00.000Z",
            "how": "closed"
          },
          "id": "dialog:0",
          "kind": "permission",
          "openedAt": "2026-03-02T10:00:00.000Z",
          "tool": "WebFetch"
        }
      ],
      "name": "search",
      "needsYou": 0,
      "takesMessages": false,
      "updatedAt": "2026-03-02T10:00:00.000Z",
      "views": [
        "initiative"
      ]
    }
  ],
  "starting": [
    {
      "directory": "/home/user/harbor-cage",
      "location": "cage",
      "name": "harbor-cage",
      "windowNotice": "This session's window has no workspace of its own, because the monitors are powered off; it will appear on the workspace a monitor shows when the monitors come on"
    },
    {
      "directory": "/home/user/harbor-host",
      "location": "host",
      "name": "harbor-host",
      "windowNotice": "This session's window has no workspace of its own, because the monitors are powered off; it will appear on the workspace a monitor shows when the monitors come on"
    },
    {
      "directory": "/home/user/harbor-quiet",
      "location": "host",
      "name": "harbor-quiet",
      "withoutWindow": true
    }
  ],
  "unreadable": [
    {
      "error": "EOF while parsing an object at line 1 column 1",
      "id": "unreadable",
      "live": false
    }
  ]
} satisfies BoardReply;
