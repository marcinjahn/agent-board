/* The page's rules for the sentence that the server says of a phase or a task: whether it asks
   something of the user, and which of its words stay in sight where it does not fit its line. */

/* `middle` is what is cut. The three together are the sentence as it came. */
export type SentenceParts = { start: string; middle: string; end: string };

const FOR_USER = /^waits for you\b/;

const UNDER_WAY =
  /^(?:waits for CI: |no checks reported yet|you (?:did|answered) )/;

/* The words that say what kind of state it is, before what it is about. */
const STATE =
  /^(?:(?:working|last|waits for you|waits for CI): |(?:nothing heard for \d+\u00a0min|its session (?:is idle|has ended)) · )/;

/* The server joins the number and `min` with a no-break space, which the words of a plan or of a
   call hardly end with. */
const MINUTES = /(?: ·)? \d+\u00a0min$/;

/* The mark alone does not tell: a step that waits for another step or for a check has the same one,
   and so has one where the user's part is done. */
export function waitsForUser(says: { text: string; mark: string }): boolean {
  return says.mark === "waiting" && FOR_USER.test(says.text);
}

/* Whether the step's session or a check has work on it now, whatever its recorded status is. */
export function isUnderWay(says: { text: string; mark: string }): boolean {
  return says.mark === "running" || UNDER_WAY.test(says.text);
}

export function sentenceParts(text: string): SentenceParts {
  const start = STATE.exec(text)?.[0] ?? "";
  const rest = text.slice(start.length);
  const end = MINUTES.exec(rest)?.[0] ?? "";
  return { start, middle: rest.slice(0, rest.length - end.length), end };
}
