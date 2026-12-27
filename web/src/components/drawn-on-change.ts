/* The components of the lists that a draw of the page skips while nothing of them changed. They go by
   identity, which the snapshot keeps for what says the same, see rules/unchanged.ts. */

import { Component } from "preact";

import { sameFields } from "../rules/unchanged.ts";
import type { OwnValues } from "./row-values.ts";

/* Drawn again when one of its props is another one. */
export abstract class DrawnOnChange<
  Props extends object,
> extends Component<Props> {
  override shouldComponentUpdate(next: Props): boolean {
    return !sameFields(this.props, next);
  }
}

/* A row, whose own values are put together at each draw and so are compared one by one. */
export abstract class RowDrawnOnChange<
  Props extends { values: OwnValues },
> extends Component<Props> {
  override shouldComponentUpdate(next: Props): boolean {
    const { values } = this.props;
    return (
      !sameFields(values, next.values) ||
      !sameFields({ ...this.props, values: next.values }, next)
    );
  }
}
