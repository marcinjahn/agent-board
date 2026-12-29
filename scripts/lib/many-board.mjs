// The made-up board with many sessions, which the pictures and the speed of scrolling are taken on.

export const decision = {
  kind: "decision",
  title: "How long may a member keep a borrowed book?",
  why: "The reminder schedule and the overdue report both depend on the loan period.",
  unblocks: "Reminder e-mails",
  options: [
    {
      label: "Three weeks",
      detail: "What the printed rules of the library say today.",
    },
    {
      label: "Four weeks",
      detail: "Fewer renewals at the desk, longer waits for popular titles.",
    },
  ],
  recommended: "Three weeks",
  order: 1,
};

/* More than a phone or a desk shows at once, so that the session has something to scroll. */
const SHELF_CHECKS = Object.fromEntries(
  Array.from({ length: 24 }, (_, index) => [
    `aisle-${index + 1}`,
    {
      kind: index % 3 === 2 ? "waiting" : "action",
      title: `Check the shelf codes of aisle ${index + 1}`,
      why: "The catalogue names the new shelves, and some books are still on the old ones.",
    },
  ]),
);

/* The session that is opened, the first in the list. */
export const MANY_SHOWN = "desk-01";

export const MANY_BOARD = Object.fromEntries(
  [
    "Acquisitions",
    "Reading room bookings",
    "Story hour sign-up",
    "Donation intake",
    "Inter-library loans",
    "Volunteer rota",
    "Printer quotas",
    "Local history archive",
    "Audio book licences",
    "Summer reading challenge",
    "Accessibility review of the public catalogue terminals",
    "Opening hours page",
    "Damaged book repairs",
    "Member card design",
    "Annual report",
  ].map((title, index) => {
    const sid = `desk-${String(index + 1).padStart(2, "0")}`;
    const items = index % 4 === 1 ? { "loan-period": decision } : {};
    return [
      sid,
      {
        title,
        turn: { state: index % 3 ? "stopped" : "working", minutes: index + 1 },
        items: sid === MANY_SHOWN ? SHELF_CHECKS : items,
        ended: index % 7 === 6,
      },
    ];
  }),
);
