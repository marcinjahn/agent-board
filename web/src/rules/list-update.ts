/* How the page brings a list it shows up to date without building it again: the steps that turn one
   keyed list into another, the mark that says whether a row would still be drawn the same, and the
   correction, the one scroll after an update that keeps what is on screen where it was. A row is
   `{ key, mark }`, its key unique in its list. An item is whatever a stored board holds, so no
   field is taken to be well formed. */

type Row = { key: string; mark: string };

/* What a row is drawn from, as rowMark() takes it. */
type RowSource = {
  item: unknown;
  delivery?: unknown;
  editing?: boolean;
  ended?: boolean;
};

type Step =
  | { type: "remove"; key: string }
  | { type: "insert"; key: string; before: string | null }
  | { type: "replace"; key: string }
  | { type: "move"; key: string; before: string | null };

type Area = { top: number; bottom: number };

type PlacedRow = { key: string; top: number; bottom: number };

type Change = { before: number; after: number; scroll: number; rest: number };

type Correction = { distance: number; rest: number };

/* Fields of an item that draw nothing, or that reach a row only through its delivery hint. They
   are named to be left out, so that a field unknown here replaces a row once too often rather
   than leaving it stale. */
var UNDRAWN = [
  "seq",
  "requestSeq",
  "requestedAt",
  "createdAt",
  "updatedAt",
  "order",
  "pending",
  "typed",
  "automatic",
  "prStateRead",
];
var UNDRAWN_OF_USER = ["seq"];

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

/* Without a prototype, a stored `__proto__` field stays a field. */
function without(record: Record<string, unknown>, names: string[]) {
  var rest: Record<string, unknown> = Object.create(null);
  Object.keys(record).forEach(function (name) {
    if (names.indexOf(name) < 0) rest[name] = record[name];
  });
  return rest;
}

function drawn(item: unknown): unknown {
  if (!isRecord(item)) return item;
  var rest = without(item, UNDRAWN);
  if (isRecord(rest.user)) rest.user = without(rest.user, UNDRAWN_OF_USER);
  return rest;
}

function sortedFields(name: string, value: unknown): unknown {
  if (!isRecord(value)) return value;
  var sorted: Record<string, unknown> = Object.create(null);
  Object.keys(value)
    .sort()
    .forEach(function (field) {
      sorted[field] = value[field];
    });
  return sorted;
}

/* `delivery` is what the row shows of the user's answer, its buttons included. */
function rowMark(row: RowSource): string {
  return JSON.stringify(
    [drawn(row.item), row.delivery, !!row.editing, !!row.ended],
    sortedFields,
  );
}

/* The positions in `values`, which are distinct numbers, of one longest increasing
   subsequence. */
function longestIncreasing(values: number[]): number[] {
  /* ends[n] is where the lowest-ending increasing run of length n + 1 ends. */
  var ends: number[] = [];
  var previous: number[] = [];
  values.forEach(function (value, index) {
    var low = 0;
    var high = ends.length;
    while (low < high) {
      var middle = (low + high) >> 1;
      if (values[ends[middle]] < value) low = middle + 1;
      else high = middle;
    }
    previous[index] = low > 0 ? ends[low - 1] : -1;
    ends[low] = index;
  });
  var run: number[] = [];
  var at = ends.length ? ends[ends.length - 1] : -1;
  for (; at >= 0; at = previous[at]) run.push(at);
  return run.reverse();
}

function byKey(rows: Row[]) {
  var index: Record<string, { place: number; mark: string }> =
    Object.create(null);
  rows.forEach(function (row, place) {
    index[row.key] = { place: place, mark: row.mark };
  });
  return index;
}

/* The steps, to be applied from first to last, that turn the list `before` into the list
   `wanted`, with as few moves as can be. A row that stays as it is has none. The row named by a
   step's `before` (null: the end of the list) is by then where it will stay. */
function steps(before: Row[], wanted: Row[]): Step[] {
  var old = byKey(before);
  var next = byKey(wanted);
  var result: Step[] = before
    .filter(function (row) {
      return !next[row.key];
    })
    .map(function (row): Step {
      return { type: "remove", key: row.key };
    });

  var kept = wanted.filter(function (row) {
    return old[row.key];
  });
  var unmoved: Record<string, true> = Object.create(null);
  longestIncreasing(
    kept.map(function (row) {
      return old[row.key].place;
    }),
  ).forEach(function (index) {
    unmoved[kept[index].key] = true;
  });

  /* From the end, so that what a row goes in front of is already placed. */
  var following: string | null = null;
  for (var i = wanted.length - 1; i >= 0; i--) {
    var key = wanted[i].key;
    if (!old[key]) {
      result.push({ type: "insert", key: key, before: following });
    } else {
      if (old[key].mark !== wanted[i].mark)
        result.push({ type: "replace", key: key });
      if (!unmoved[key])
        result.push({ type: "move", key: key, before: following });
    }
    following = key;
  }
  return result;
}

/* The rows of `rows`, which stand from top to bottom, that are in the visible `area`, no more than
   the first `most` of them. `placed` measures a row, which is done to as few as can be. */
function rowsInArea<Shown>(
  rows: Shown[],
  placed: (row: Shown) => PlacedRow,
  area: Area,
  most: number,
): PlacedRow[] {
  var low = 0;
  var high = rows.length;
  while (low < high) {
    var middle = (low + high) >> 1;
    if (placed(rows[middle]).bottom > area.top) high = middle;
    else low = middle + 1;
  }
  var inArea: PlacedRow[] = [];
  for (; low < rows.length && inArea.length < most; low++) {
    var row = placed(rows[low]);
    if (row.top >= area.bottom) break;
    inArea.push(row);
  }
  return inArea;
}

/* The key of the row whose place on screen says how far an update shifted the page, or null.
   `rows` are the rows before the update, from top to bottom, as `{ key, top, bottom }`; `area` is
   the visible `{ top, bottom }`; `applied` are all the steps the update made. */
function lookedAt(
  rows: PlacedRow[],
  area: Area,
  applied: Step[],
): string | null {
  var lost: Record<string, true> = Object.create(null);
  var replaced: Record<string, true> = Object.create(null);
  applied.forEach(function (step) {
    if (step.type === "replace") replaced[step.key] = true;
    else lost[step.key] = true;
  });
  var candidates = rows.filter(function (row) {
    return row.top < area.bottom && row.bottom > area.top && !lost[row.key];
  });
  var steady = candidates.filter(function (row) {
    return !replaced[row.key] || row.top >= area.top;
  });
  /* A replaced row may have another height. With its top out of sight, holding the top would
     shift the part that is being read, so such a row serves only when there is no other. */
  var chosen = steady[0] || candidates[0];
  return chosen ? chosen.key : null;
}

/* `before` and `after` are the row's top edge around the update, `scroll` the scroll position
   before it, and `rest` what the last correction left over. Gives the `distance` to scroll by, 0
   for none, and the `rest` to carry when nothing is scrolled. */
function correction(change: Change): Correction {
  if (change.scroll <= 0) return { distance: 0, rest: 0 };
  var distance = change.after - change.before + change.rest;
  if (Math.abs(distance) < 0.5) return { distance: 0, rest: distance };
  return { distance: distance, rest: 0 };
}

/* What is left of `distance` once the page has moved by `moved`. Browsers may round a scroll
   position to whole pixels, which leaves less than 1 px. More is left only where the page reached
   its top or its end, and paying that back later would be a jump of its own. */
function restAfter(distance: number, moved: number): number {
  var rest = distance - moved;
  return Math.abs(rest) < 1 ? rest : 0;
}

export type { Row, RowSource, Step, Area, PlacedRow, Change, Correction };

export { steps, rowMark, rowsInArea, lookedAt, correction, restAfter };
