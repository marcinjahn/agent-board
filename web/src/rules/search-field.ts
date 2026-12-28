/* When the search field of the Overview is there. */

export type SearchFacts = {
  /** How many items are open, the mirrored ones included, whatever is searched for. */
  open: number;
  /** What the field holds. */
  text: string;
  /** The field has the focus, or is about to be given it. */
  focused: boolean;
  /** The user has a group of finished items open. */
  unfolded: boolean;
  /** A search could find something that is not open: a finished item or a row of a view. */
  findable: boolean;
};

export type SearchField = {
  shown: boolean;
  /** The key of the search brings the field, or is of use because it is there. */
  canCome: boolean;
};

export function searchField(facts: SearchFacts): SearchField {
  const { open, text, focused, unfolded, findable } = facts;
  const needed = open > 0 || text !== "" || focused;
  return {
    shown: needed || (unfolded && findable),
    canCome: needed || findable,
  };
}
