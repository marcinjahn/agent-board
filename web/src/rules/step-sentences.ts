/* The page's rules for the sentence that the server says of a phase or a task: whether it asks
   something of the user, and whether work is under way. */

const FOR_USER = /^waits for you\b/;

const UNDER_WAY =
  /^(?:waits for CI: |no checks reported yet|you (?:did|answered) )/;

/* The mark alone does not tell: a step that waits for another step or for a check has the same one,
   and so has one where the user's part is done. */
export function waitsForUser(says: { text: string; mark: string }): boolean {
  return says.mark === "waiting" && FOR_USER.test(says.text);
}

/* Whether the step's session or a check has work on it now, whatever its recorded status is. */
export function isUnderWay(says: { text: string; mark: string }): boolean {
  return says.mark === "running" || UNDER_WAY.test(says.text);
}
