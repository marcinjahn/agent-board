/* What the page holds of a route that it asks again and again. A request that brings no answer
   leaves it as it is. */

export type Answered<Reply> =
  | { kind: "awaited" }
  /** The server does not have the route. */
  | { kind: "absent" }
  /** `at` is the device's time of the answer's arrival, in milliseconds. */
  | { kind: "answered"; reply: Reply; at: number };
