/* The page's rules for custom views, the named blocks of a session's Overview that only some
   sessions have: which view modules there are, which of them a session draws and what they add to
   its title, the rows of a view in its frame, the mark of a row, and which parts of a view are
   unfolded and what of that is remembered.

   The view contract, what a module of `views/` gives and is given, is defined in
   `docs/custom-views.md`. */

import type { VNode } from "preact";

import type { Session } from "./payloads.ts";
import type { Delivery } from "./rules/item-rules.ts";

/* The polled session with its items. A board or an earlier server may leave out any of it. */
export type ViewSession = Pick<Session, "id"> & Partial<Session>;

/* Its members are methods, not fields that hold functions: a method may be given a narrower
   parameter, so a view with a summary and rows of its own is still a `ViewModule`. */
export type ViewModule<
  Summary = unknown,
  Detail = unknown,
  Row extends ViewRow = ViewRow,
> = {
  name: string;
  summary(session: ViewSession): Summary | null;
  model(summary: Summary, detail: Detail | null, folds: Folds): ViewModel<Row>;
  draw(row: Row, tools: ViewTools): VNode;
  label?: string;
  search?(row: Row, terms: string[]): boolean;
  /** Where the browser's storage remembers the folds. */
  folds?: string;
  foldScope?(summary: Summary): string;
  itemKind?: string;
  startsFolded?: boolean;
  detail?: {
    url(session: ViewSession): string;
    stamp(summary: Summary): string;
  };
};

/* How much of what a view shows is done. */
export type Progress = { done: number; total: number };

export type ViewModel<Row extends ViewRow = ViewRow> = {
  title: string;
  kind?: string;
  count: number | string | null;
  progress?: Progress | null;
  empty: string;
  notes?: Note[];
  rows: Row[];
};

/* What the frame and the page read of a row, which holds whatever else its `draw` needs. */
export type ViewRow = {
  key: string;
  rowMark: string;
  itemId?: string;
  number?: number | string;
  foldable?: boolean;
  open?: boolean;
  defaultOpen?: boolean;
};

/* A row while it is built, before its mark can be made. */
export type Unmarked<Row extends ViewRow> = Omit<Row, "rowMark"> & {
  rowMark?: string;
};

export type NoteTone = "warn" | "bad";

export type Note =
  string | { text: string; tone?: NoteTone | null; since?: string | null };

export type ShownNote = {
  text: string;
  tone: NoteTone | null;
  since: string | null;
};

export type Folds = { open(key: string, byDefault: boolean): boolean };

export type Tone = "" | "accent" | "ok" | "warn" | "bad" | "merged";

export type Child = VNode | string | null | Child[];

export type ViewTools = {
  element(
    tag: string,
    props: { class?: string; text?: string; [attribute: string]: unknown },
    ...children: Child[]
  ): VNode;
  link(url: string | null, text: string): VNode | string;
  chip(tone: Tone | undefined, text: string, sign?: string): VNode;
  pullRequestChips(
    prState: string,
    checks: string | null,
    finished: boolean,
  ): Child;
  time(iso: string): VNode | null;
  row(
    options: { foldable?: boolean; open?: boolean; nested?: boolean },
    name: Child,
    facts?: Child,
  ): VNode;
  group(
    options: { open: boolean; past?: boolean },
    label: string,
    count: number,
  ): VNode;
  itemRow(
    itemId: string,
    options: {
      number?: number | string;
      gone?: boolean;
      delivery?: Delivery | null;
    },
    body: Child,
  ): VNode;
};

export type HeadRow = {
  key: string;
  rowMark: string;
  foldable: boolean;
  open: boolean;
  defaultOpen: boolean;
  /** A choice is remembered also where it is the default, which can change. */
  keepsChoice: boolean;
  title: string;
  kind: string | null;
  count: number | string | null;
  progress: Progress | null;
  notes: ShownNote[];
};

export type EmptyRow = { key: string; rowMark: string; text: string };

export type Frame<Row extends ViewRow = ViewRow> = {
  scope: string;
  rows: [HeadRow, ...(Row | EmptyRow)[]];
};

/* Whether each fold the user chose is open, by key. One set back to its default is left out, unless
   that default can change. */
export type ChosenFolds = Record<string, boolean>;

export type FoldMemory = [scope: string, chosen: ChosenFolds][];

export type Shown<Detail = unknown> = {
  session: ViewSession;
  detail: Detail | null;
  memory: FoldMemory;
  terms: string[];
  /** Of a view that is a place of its own: whether it starts open there now. It wins over the
      module's `startsFolded`. */
  startsOpen?: boolean;
};

/* A newer server may name views that this page does not know. */
type NamesViews = { views?: string[]; declaredViews?: string[] };

var REQUIRED = {
  name: "string",
  summary: "function",
  model: "function",
  draw: "function",
};
var REMEMBERED_SCOPES = 50;

/* The keys of the rows that the frame puts into every view, which no module may use. */
var FRAME_KEYS = { head: "section", empty: "empty" };
var ALL_OPEN: Folds = {
  open: function () {
    return true;
  },
};

var modules: ViewModule[] = [];

function register(view: ViewModule): void {
  (Object.keys(REQUIRED) as (keyof typeof REQUIRED)[]).forEach(
    function (member) {
      if (typeof view[member] !== REQUIRED[member] || !view[member])
        throw new Error(
          "a view module needs the " +
            REQUIRED[member] +
            " '" +
            member +
            "'" +
            (member === "name" ? "" : ", which '" + view.name + "' lacks"),
        );
    },
  );
  if (named(modules, view.name))
    throw new Error("two view modules are named '" + view.name + "'");
  modules.push(view);
}

function registered(): ViewModule[] {
  return modules.slice();
}

function named(views: ViewModule[], name: string): ViewModule | undefined {
  return views.find(function (view) {
    return view.name === name;
  });
}

/* The modules among `views` that the session's Overview draws, in the order the session
   names them. A name without a module is one of a newer server. */
function compose(
  session: NamesViews | null | undefined,
  views: ViewModule[],
): ViewModule[] {
  var names = session && Array.isArray(session.views) ? session.views : [];
  return names
    .map(function (name) {
      return named(views, name);
    })
    .filter(Boolean) as ViewModule[];
}

/* The modules among `views` that the session declared, in the order it names them. */
function declared(session: NamesViews, views: ViewModule[]): ViewModule[] {
  var names = Array.isArray(session.declaredViews) ? session.declaredViews : [];
  return names
    .map(function (name) {
      return named(views, name);
    })
    .filter(Boolean) as ViewModule[];
}

/* The words that the views the session declared add to its title. */
function labels(session: NamesViews, views: ViewModule[]): string[] {
  return declared(session, views)
    .map(function (view) {
      return view.label;
    })
    .filter(Boolean) as string[];
}

/* The kinds of the items that are rows of a view, which the page's own lists leave out. */
function itemKinds(views: ViewModule[]): string[] {
  return views
    .map(function (view) {
      return view.itemKind;
    })
    .filter(Boolean) as string[];
}

/* A row of a view's model holds exactly what is drawn of it, so the mark is made of all of it but
   the mark itself, `defaultOpen` and `keepsChoice`, which only say what folding the row is
   remembered as. */
function rowMark(row: object): string {
  var drawn: Partial<HeadRow> = Object.assign({}, row);
  delete drawn.rowMark;
  delete drawn.defaultOpen;
  delete drawn.keepsChoice;
  return JSON.stringify(drawn);
}

function marked<Row extends object>(
  row: Row & { rowMark?: string },
): Row & { rowMark: string } {
  row.rowMark = rowMark(row);
  return row as Row & { rowMark: string };
}

/* A view in its frame: its `rows` from top to bottom, the head first, and the `scope` its folds
   are remembered under. Null where the view is not drawn: it does not know what the session holds,
   or a search finds nothing in it. `shown` has the `session` with its items, the `detail` held (or
   null), the view's `memory` of folds, the `terms` of the search and, for a view that is a place of
   its own, whether it `startsOpen`. Among the items a view folds as a whole only where its module
   says that it `startsFolded`; of any other one a choice in the `memory` has no effect. */
function framed<Summary, Detail, Row extends ViewRow>(
  view: ViewModule<Summary, Detail, Row>,
  shown: Shown<Detail>,
): Frame<Row> | null {
  var searching = shown.terms.length > 0;
  if (searching && !view.search) return null;
  var summary = view.summary(shown.session);
  if (summary === null) return null;
  var scope = view.foldScope ? view.foldScope(summary) : shown.session.id;
  var unfolded = searching ? ALL_OPEN : folds(chosenFolds(shown.memory, scope));
  var foldable = shown.startsOpen !== undefined || !!view.startsFolded;
  var defaultOpen = shown.startsOpen ?? !view.startsFolded;
  var open = !foldable || unfolded.open(FRAME_KEYS.head, defaultOpen);
  var model = view.model(summary, shown.detail, unfolded);
  var notes = (model.notes || []).map(noteOf);
  var rows: (Row | EmptyRow)[] = open ? model.rows : [];
  if (searching) {
    rows = rows.filter(function (row) {
      return view.search!(row as Row, shown.terms);
    });
    if (!rows.length) return null;
  }
  /* A note with a tone already says why there is nothing to show. */
  if (open && !rows.length && !notes.some(hasTone))
    rows = [marked({ key: FRAME_KEYS.empty, text: model.empty })];
  var head = marked({
    key: FRAME_KEYS.head,
    foldable: foldable,
    open: open,
    defaultOpen: defaultOpen,
    keepsChoice: shown.startsOpen !== undefined,
    title: model.title,
    kind: model.kind || null,
    count: model.count,
    progress: model.progress && model.progress.total ? model.progress : null,
    notes: notes,
  });
  return { scope: scope, rows: [head, ...rows] };
}

/* Whether a search could find anything in the view, with nothing of it folded. */
function canBeSearched<Summary, Detail, Row extends ViewRow>(
  view: ViewModule<Summary, Detail, Row>,
  session: ViewSession,
  detail: Detail | null,
): boolean {
  if (!view.search) return false;
  var summary = view.summary(session);
  return (
    summary !== null && view.model(summary, detail, ALL_OPEN).rows.length > 0
  );
}

/* A note is a text, or a text with a `tone` and the time it holds `since`. */
function noteOf(note: Note): ShownNote {
  return typeof note === "string"
    ? { text: note, tone: null, since: null }
    : { text: note.text, tone: note.tone || null, since: note.since || null };
}

function hasTone(note: ShownNote): boolean {
  return note.tone !== null;
}

/* What was chosen, else the default. */
function folds(chosen: ChosenFolds): Folds {
  return {
    open: function (key, byDefault) {
      return typeof chosen[key] === "boolean" ? chosen[key] : byDefault;
    },
  };
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function isFolds(value: unknown): value is ChosenFolds {
  return (
    isRecord(value) &&
    Object.keys(value).every(function (fold) {
      return typeof value[fold] === "boolean";
    })
  );
}

/* The memory of folds is a list of `[scope, chosen]`, the scope used last at its end. */
function readFolds(stored: string | null): FoldMemory {
  var value: unknown;
  try {
    value = JSON.parse(String(stored));
  } catch (error) {
    return [];
  }
  var known =
    Array.isArray(value) &&
    value.every(function (entry: unknown) {
      return (
        Array.isArray(entry) &&
        typeof entry[0] === "string" &&
        isFolds(entry[1])
      );
    });
  return known ? (value as FoldMemory).slice(-REMEMBERED_SCOPES) : [];
}

function foldsText(memory: FoldMemory): string {
  return JSON.stringify(memory);
}

function chosenFolds(memory: FoldMemory, scope: string): ChosenFolds {
  var entry = memory.find(function (candidate) {
    return candidate[0] === scope;
  });
  return entry ? entry[1] : {};
}

/* The memory after the user folded or unfolded `fold`: only what differs from the default is
   kept, or any choice where `keepsChoice`, for the scopes used last. */
function toggled(
  memory: FoldMemory,
  scope: string,
  fold: string,
  defaultOpen: boolean,
  keepsChoice = false,
): FoldMemory {
  var chosen = Object.assign({}, chosenFolds(memory, scope));
  var open = !folds(chosen).open(fold, defaultOpen);
  if (open === defaultOpen && !keepsChoice) delete chosen[fold];
  else chosen[fold] = open;
  var others = memory.filter(function (entry) {
    return entry[0] !== scope;
  });
  if (Object.keys(chosen).length) others.push([scope, chosen]);
  return others.slice(-REMEMBERED_SCOPES);
}

/* The memory `stored`, which another tab may have written since, with `scope` as it is in
   `memory`. */
function mergedFolds(
  stored: FoldMemory,
  memory: FoldMemory,
  scope: string,
): FoldMemory {
  return stored
    .filter(function (entry) {
      return entry[0] !== scope;
    })
    .concat(
      memory.filter(function (entry) {
        return entry[0] === scope;
      }),
    )
    .slice(-REMEMBERED_SCOPES);
}

export {
  register,
  registered,
  compose,
  labels,
  itemKinds,
  FRAME_KEYS,
  framed,
  canBeSearched,
  rowMark,
  folds,
  readFolds,
  foldsText,
  chosenFolds,
  toggled,
  mergedFolds,
};
