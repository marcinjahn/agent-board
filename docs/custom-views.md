# Custom views

A custom view is a named block of a session's reading view that only some sessions have. It has its
own rows. The board has two: `initiative`, the plan a session works through, and `deployments`, by
which a session says that it is a deploy hub and which has [no rows on a session's
page](#the-deployments-view). The reading view is the session's two places Inbox and Initiative.
The view `initiative` alone is the place Initiative. Every other view is a group in the Inbox, below
"Needs you", "To read" and the pull requests, and above "Waiting on others" and the finished items. A
search works on the Inbox alone.

A custom view has up to four parts:

- a registration in the server,
- a group of `agent-board` subcommands,
- a view module on the page,
- a chapter in this document.

This document is the only definition of the view contract.

## The two kinds

| Kind      | The session               | The rows                             | Example      |
| --------- | ------------------------- | ------------------------------------ | ------------ |
| `read`    | names a source once       | come from the server, which reads it | `initiative` |
| `written` | and its agents write them | are items on the session's board     | `reviews`    |

Choose `read` when the truth already stands somewhere the server can read, such as files. The session
then has nothing to keep current.

Choose `written` when only the session knows what happens. It is much less work: its rows are items,
so storing, commands on a row, the id button and the keyboard cursor are there already.

## The files to add

### A written view

The first four steps give a view that works. Its rows are written with `agent-board item`.

1. `crates/board-core/src/views.rs`: add a `CustomView` and put it in `VIEWS`. The order of `VIEWS`
   is the order on the page. Set `name`, `kind: ViewKind::Written`, `label` (what the header of a
   session that declared the view says of it, or `None`) and `item_kind` (the `kind` of the items
   that are its rows). Change the length in the type of `VIEWS`.
2. `web/src/views/<name>.ts`: the view module, typed with the types of `web/src/views.ts`. The
   file name is the view's name. Its `itemKind` is the same word as `item_kind`: the page leaves
   items of that kind out of its own lists, such as "Finished items". The file is registered by being there:
   it needs no line elsewhere and no route. Rules of the view that are a module of their own go in
   `web/src/rules/`, and the view module imports them.
3. `web/tests/fixtures/views/<name>.json`: the sample of the module, see [Tests](#tests).
4. `docs/custom-views.md`: a chapter headed ``## The `<name>` view``.

Then, as far as the view needs them:

5. A declaration, so that the view shows before it has a row. `Board::declare_view` and
   `Board::take_back_view` (`crates/board-core/src/board.rs`) store it in the session's `views`. It
   needs a route in `crates/board-server/src/routes.rs` and a handler in
   `crates/board-server/src/handlers/`.
6. Subcommands of its own, when `agent-board item` is too loose: the rules in `board-core` (write
   each item through `board_core::item_write::write`), the routes and handler as in step 5, a module
   in `crates/board-cli/src/commands/`, the command and its dispatch in `commands/mod.rs` (also
   `COMMANDS_WITH_HELP`), the help texts in `crates/board-cli/src/commands/help.rs` and the help
   snapshots in `crates/board-cli/tests/it/help.rs`.
7. `web/src/styles/components.css`: CSS under `.custom-view` in its layer, with the values of
   `web/src/styles/tokens.css`, only if the classes listed in
   [The view contract](#the-view-contract) are not enough.

`link()` in `crates/board-server/src/handlers/registration.rs` carries every declared written view to
a session's new id. Nothing has to be added there.

### A read view

1. `crates/board-core/src/views.rs`: add the registration with `kind: ViewKind::Read` and
   `item_kind: None`. Two functions there know only one read view, `initiative`. `is_declared()`
   asks `session.names_initiative()` for every read view: make it ask for the source of the view it
   is given, by its name. `to_draw()` takes one `has_summary`: give it the names of the read views
   that have a summary instead, and change its caller, `Locked::view` in
   `crates/board-server/src/state.rs`.
2. `crates/board-core/src/`: a module that reads the source. It holds the bounds, reduces the content
   to named fields and counts. `initiative.rs` is the example.
3. `crates/board-server/src/`: readings kept in memory and read on blocking threads, never under the
   board-write lock (`initiative_readings.rs`). A handler and routes to name the source and to serve
   the detail (`handlers/initiative.rs`, `routes.rs`). `Locked::view` in `state.rs` adds the summary
   to the session.
4. `crates/board-core/src/board.rs`: the stored source goes into `SESSION_PRIVATE` when no reply may
   carry it.
5. `crates/board-server/src/handlers/registration.rs`: `Carried` takes the source to a new session id.
6. The subcommand that names the source (`crates/board-cli/src/commands/initiative.rs`), registered
   as in step 6 above.
7. The module, the sample and the chapter, as in steps 2 to 4 above, without `itemKind`.

## The data contract

### Declaring a view

A session declares a view with a field of its own. Naming an initiative directory declares
`initiative`. A written view is declared by its name in the session's stored `views`.

The API derives two fields of a session. Each is left out when it would be empty.

- `views`: the names of the views to draw, in the order of `VIEWS`. A read view is drawn when the
  server has a summary of its source. A written view is drawn when it is declared, or when the board
  has an item of its `item_kind` that is not `dropped`.
- `declaredViews`: the names of the views the session declared. Their `label`s are added to the
  header of the session.

The page ignores a name it has no module for.

### Summary and detail

The page reads the session from the poll of `GET /api/board`, which must stay small. A read view puts
only a summary there. `initiative` puts it in the session's `initiative` field.

What is larger is the detail. The module says where it is (`detail.url`) and which one the summary
speaks of (`detail.stamp`). The reply must be a JSON object with a text `stamp`. The page asks for it
only while the view is unfolded, the page is visible and nothing is searched, one request at a time.
Where one pane is in sight, it asks for the initiative's only while the place Initiative is that pane.
It asks again when the summary's stamp changes, and after a failed request with the next poll. So a
stamp has to change exactly when the content of the detail does.

A written view usually has no detail: its items come with the board.

### Rows

A row of a view is an item or it is not.

- An item row stands for one item. It has a number or a mark in front, the item's id button, its
  commands and `data-item`, and the keyboard cursor stops on it. The rows of a written view are items.
  `agent-board item --help` lists the fields of an item. The server refuses a `url` without
  `linkLabel`, for every kind but `pr`.
- Any other row, such as a group's header, has none of these, and the cursor passes it. The rows of
  phases and tasks of the [`initiative` view](#the-initiative-view) are the exception: the cursor
  stops on them too.

Every row has a `key` that is unique in the view and stays the same from poll to poll. The page
updates its lists by these keys. The keys `section` and `empty` are the frame's.

An item's id is its row's identity. A command that makes ids makes them from what the row is about,
so that adding the same thing twice finds the same row.

### States

A state is a closed set of words. The server refuses a word that is not in the set. The page may read
a board written by a newer server, so a module shows an unknown word as it is written and does not
fail on it.

A module says which rows are finished, and typically folds them into a group or marks them `gone`.
A row with the status `dropped` is not shown.

### "Needs you"

Only open `action` and `decision` items, and dialogs open in a terminal, count in "needs you". No row
of a custom view counts, whatever its chip says. To ask the user for something, add an `action` or
`decision` item beside the view.

A `report`, an item with something for the user to read, is in the number the page shows for its
session while it is unread, but changes no session's state and is nothing a phase waits for. The page
draws it in its own lists, so it is no view's `item_kind`.

## The view contract

A view module is a `.ts` file of `web/src/views/` whose default export is one object, the view's
declaration. The page registers every file of that directory. A module uses no browser global:
no `window`, `document`, `localStorage`, `fetch` or timer. All it draws with is `tools`.
A view never builds an address of the board: it names its detail by a path below `api/`, and the page
makes the request.

A complete module of a written view, `web/src/views/reviews.ts`:

```ts
import type { VNode } from "preact";

import type { Item } from "../payloads.ts";
import * as Views from "../views.ts";
import type { Unmarked, ViewModel, ViewModule, ViewRow, ViewSession, ViewTools } from "../views.ts";

type Row = ViewRow & { itemId: string; number: number; gone: boolean; title: string };

function summary(session: ViewSession): Item[] | null {
  if (!Array.isArray(session.items)) return null;
  return session.items.filter(function (item) {
    return item.kind === "review" && item.status !== "dropped";
  });
}

function reviewRow(item: Item, index: number): Row {
  const row: Unmarked<Row> = {
    key: "item/" + item.id,
    itemId: item.id,
    number: index + 1,
    gone: item.status === "done",
    title: String(item.title || ""),
  };
  row.rowMark = Views.rowMark(row);
  return row as Row;
}

function model(items: Item[]): ViewModel<Row> {
  return {
    title: "Reviews",
    count: items.length,
    empty: "No reviews yet",
    rows: items.map(reviewRow),
  };
}

function draw(row: Row, tools: ViewTools): VNode {
  return tools.itemRow(
    row.itemId,
    { number: row.number, gone: row.gone },
    tools.element(
      "div",
      { class: "row" },
      tools.element("span", { class: "title", text: row.title }),
      tools.chip(row.gone ? "ok" : "accent", row.gone ? "Done" : "Open"),
    ),
  );
}

export default {
  name: "reviews",
  itemKind: "review",
  summary: summary,
  model: model,
  draw: draw,
} satisfies ViewModule<Item[], unknown, Row>;
```

`ViewModule` takes the types of the module's summary, detail and row. A stored item's fields are
`unknown` unless the server makes them, so a module checks what it reads.

A module that needs the page's rules on items, for `search` say, imports them:
`import * as ItemRules from "../rules/item-rules.ts";`.

Its sample, `web/tests/fixtures/views/reviews.json`:

```json
{
  "session": {
    "id": "sample-session",
    "items": [
      { "id": "review-12", "kind": "review", "status": "open", "title": "Check the parser" }
    ]
  },
  "smallest": { "id": "sample-session" }
}
```

To see it, build the page (`npm ci --ignore-scripts` and `npm run build` in `web/`) and the binary
(`cargo build --locked -p board-cli`), and run `agent-board serve` of that build on a temporary
board: set `AGENT_BOARD_STATE`, `AGENT_BOARD_PORT`, `AGENT_BOARD_RUNTIME_DIR` (a short path),
`AGENT_BOARD_PROJECTS_DIR` and `HOME` to temporary values, for the server and for every command.
Never try a view on the live board. A debug build reads the built page from `web/dist` on disk, so
after a change of the module only the page needs building. A session gets its tab when it is started
with `agent-board launch`, so for a trial write an empty board into the temporary state directory,
then give it a row:

```sh
mkdir -p "$AGENT_BOARD_STATE/boards"
echo '{"version": 1, "session": {"archived": false}, "items": {}, "deliveries": {}}' \
  > "$AGENT_BOARD_STATE/boards/trial.json"
agent-board item review-12 --session trial '{"kind": "review", "title": "Check the parser"}'
```

`item` acts on the session it runs in; `--session` is needed here because this is run outside one, or
to keep a trial off the board of the session you are in.

### Members

`session` below is the polled session with its items in `session.items`.

| Member                          | Needed | What it is                                                                                                                                                                                                     |
| ------------------------------- | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `name`                          | yes    | Text. The registered name and the file's name. Two modules may not share one.                                                                                                                                  |
| `summary(session)`              | yes    | What the view knows of the session, or `null` where it cannot be drawn. It is what `model`, `foldScope` and `detail.stamp` are given.                                                                          |
| `model(summary, detail, folds)` | yes    | What is drawn, see below. `detail` is `null` until it has arrived, and always without `detail`. It is called for a folded view too.                                                                            |
| `draw(row, tools)`              | yes    | One row of the model. Returns what `tools.row`, `tools.group` or `tools.itemRow` gave, a node of Preact.                                                                                                       |
| `label`                         | no     | Text added to the header of a session that declared the view. Give it the same words as `label` in `views.rs`.                                                                                                 |
| `search(row, terms)`            | no     | Whether a row of the model matches all the search words. `ItemRules.found(text, terms)` does this. Without `search` the view is hidden while the user searches. A view in which nothing matches is hidden too. |
| `folds`                         | no     | The `localStorage` key under which the page remembers what was folded, such as `agent-board.reviews-folds`. Without it the choice lasts until the page is loaded again.                                        |
| `foldScope(summary)`            | no     | What the folds are remembered for. Without it, the session's id. The last 50 scopes are kept.                                                                                                                  |
| `itemKind`                      | no     | The `kind` of the items that are the view's rows, the same word as `item_kind` in `views.rs`. The page's own lists leave these items out. Needed when a row has an `itemId`.                                   |
| `startsFolded`                  | no     | `true` for a view that is one line until the user unfolds it.                                                                                                                                                  |
| `detail.url(session)`           | no     | With `detail`: the path of the detail below `api/`.                                                                                                                                                            |
| `detail.stamp(summary)`         | no     | With `detail`: the stamp of the detail that the summary speaks of.                                                                                                                                             |

### The model

| Field      | What it is                                                                                                                                                                                                                                                |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `title`    | The view's heading. With a `kind` it is the name of what the view shows, in the line under the heading.                                                                                                                                                   |
| `kind`     | Optional. One or two words for what the view shows, such as "Initiative". It is then the heading of the view, and `title` stands under it. Without it `title` is the heading: the page makes none up from the module's name.                              |
| `count`    | A number, a text or `null`. A number stands beside the heading, a text in the line under the heading.                                                                                                                                                     |
| `progress` | Optional: `{done, total}`, two numbers. The head draws them as a meter in the line under the heading, for the eye alone, so `count` still has to say them. There is no meter without it or with a `total` of 0, and no number is ever read out of a text. |
| `figures`  | Optional: a list of `{label, value, forUser}`, which Initiative draws in equal columns under the meter, one with `forUser` above 0 marked as waiting for the user. A group in the Inbox draws none.                                                       |
| `empty`    | The sentence shown when there is no row. It must not be empty.                                                                                                                                                                                            |
| `notes`    | Optional. Each is a text, or `{text, tone, since}`. The notes stand under the head, one with a tone (`warn`, `bad`) in its colour and behind the sign of that tone; each shows the time since `since` after its text.                                     |
| `rows`     | The rows, from top to bottom.                                                                                                                                                                                                                             |

A row holds `key`, `rowMark` and whatever `draw` needs. The frame and the page read these:

- `itemId`: the row is an item row. Its `number` is also read, by the keyboard cursor.
- `foldable`, `open`, `defaultOpen`: a row that folds. `open` is `folds.open(row.key, byDefault)`,
  and `defaultOpen` is that `byDefault`. The model leaves out the rows of a folded group itself.
- `rowMark`: a text that changes exactly when what is drawn of the row changes. The page calls `draw`
  only then, when what it adds to the row itself changes, and every 30 seconds for the times. A row
  that draws an item other than its own `itemId` with `tools.itemRow` is also drawn when an item of
  the session changes. Build the row from what is drawn and use `Views.rowMark(row)`, which takes
  every field but `rowMark` and `defaultOpen`. Set a field that is not drawn, such as a text for the
  search, after the mark.

A link, a button or a field that a module builds with `tools.element` alone gets no id, so it may
lose the focus when the row is drawn anew. Use `tools.link` for links.

### The tools

What a tool returns is a node of Preact, a description of what to draw. A module hands it on, as a
child or as the result of `draw`, and never touches it: there is no DOM element behind it yet. What
an element needs is said when it is made, so `const el = tools.element("span", {}); el.className =
"x";` becomes `tools.element("span", { class: "x" })`. Beside `class` and `text`, `props` takes
attributes and `on…` handlers, and leaves out those that are `null` or `false`. An `on…` handler must
be a function: an object with `handleEvent` is not taken. `true` as a text or a child draws nothing.

| Tool                                                | What it makes                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tools.element(tag, props, ...children)`            | A node for one element. `props` are attributes, with `class` and `text`. A child is such a node, a text, an array or `null`.                                                                                                                                                                                                                                                                                                            |
| `tools.link(url, text)`                             | A link that opens in a new tab, or the text alone when `url` is no `http` or `https` address.                                                                                                                                                                                                                                                                                                                                           |
| `tools.chip(tone, text, sign)`                      | A chip. Tones: `""`, `accent`, `ok`, `warn`, `bad`, `merged`. `sign` is a mark for the eye only.                                                                                                                                                                                                                                                                                                                                        |
| `tools.pullRequestChips(prState, checks, finished)` | The chips of a pull request.                                                                                                                                                                                                                                                                                                                                                                                                            |
| `tools.time(iso)`                                   | How long ago `iso` was, kept up to date, or `null` when it is no time.                                                                                                                                                                                                                                                                                                                                                                  |
| `tools.row(options, name, facts)`                   | A row that is no item. `options` is `{foldable, open, nested}`. `name`, a node or a text, names the row; the page puts it in the button that folds the row when it is `foldable`, else in a plain box. `facts` stand below the name.                                                                                                                                                                                                    |
| `tools.group(options, label, count)`                | A group header: a row that is no item and heads the rows after it, which stay rows of the view. `label` is a text and `count` a number, shown beside it. It is for a row that the model gave as `foldable`, and folds it as `tools.row` does. `options` is `{open, past}`: `open` is whether the group is unfolded, and with `past` the rows after the header in the view are history, drawn quieter.                                   |
| `tools.itemRow(itemId, options, body)`              | The row of an item. `options` is `{number, gone, delivery}`. `number` is the number or mark in front of the row, the module's choice, such as a row's place among the unfinished ones, or `✓` for a finished one. `gone` draws it as finished. The page adds the item's commands, the id button and, when `delivery` is given, its words and "Send again". `delivery` has the shape `ItemRules.answerDelivery()` returns, or is `null`. |

A group inside a view, such as the finished rows, is headed by `tools.group`. `tools.row` is for
every other row that is no item. The page draws the rows of a view whole, and a press on one opens no
sheet.

Classes that already have a style inside a view: `title`, `ref`, `hint`, `hint warn`, `hint bad`,
`chip`, `why`, `runs`, `stage`, `empty` and `row`.

The parts of an item row stand below each other, each as wide as the row. An element of class `row`
puts its children side by side. A chip belongs in one, with the text it stands next to; else it is
as wide as the row.

### The frame's part

The frame is `framed()` in `web/src/views.ts` with `web/src/view-frames.ts`, drawn by
`web/src/components/view-frame.tsx` and `custom-view.tsx`. `initiative` is a place of its own, which
`components/initiative-part.tsx` draws; what follows about the group, its place and the label holds
for every other view. Every view gets from the frame, without a line in the module:

- a group of its own among the items, below the pull requests and above "Waiting on others", with its
  rows drawn whole on one surface. A press on a row opens no sheet. The heading is the `kind`, else
  the `title`, with a number `count` beside it. The line under it holds the `title` where there is a
  `kind`, a text `count`, the meter of the progress and the notes,
- a fold of the whole group where the view has `startsFolded`, closed until the user opens it. Any
  other group does not fold,
- the sentence `model.empty` (`empty`) when there is no row and no note with a tone,
- the folds and their memory, which a search opens without changing. A fold set back to its default is
  forgotten,
- the hiding of rows that do not match a search,
- the loading of the detail,
- the label in the header,
- its items left out of the page's own lists,
- updates of single rows by key, which keep the reader's place and focus,
- its place on the page, which is the same at every window size and whatever waits for the user.

A new view therefore needs no layout code. `web/tests/browser/third-view.spec.ts` checks that in a
browser: it builds the page with two more, made-up views, `reading-list.js` and `loans.js` of
`web/tests/fixtures/third-view/`. `BOARD_EXTRA_VIEWS` names that directory, whose `.ts` and `.js`
files the build takes as further view modules.

## Tests

| Part                       | Test                                                                                                                                                          |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Registration               | A unit test in `crates/board-core/src/views.rs`: when the view is declared and drawn.                                                                         |
| Rules of rows and commands | Unit tests in `board-core`, route tests in `crates/board-server/tests/it/`, command tests in `crates/board-cli/tests/it/`.                                    |
| View module                | `web/tests/unit/view-contract.test.ts`, which runs by itself for every file of `web/src/views/`, and a test of its own, `web/tests/unit/<name>-view.test.ts`. |
| Chapter                    | A test in `views.rs` wants a chapter for every registered view. `web/tests/unit/view-document.test.js` wants every member of the contract in this document.   |

The contract test demands of a module:

- `name` is the file's name.
- There is a sample, `web/tests/fixtures/views/<name>.json`, with `session` (a polled session with
  its `items`) and `smallest` (a session with as little as the board sends). It has `detail` exactly
  when the module has `detail`.
- `summary`, `model` and `draw` work with no browser global, for `smallest`, for `session` without its
  detail, and for the whole sample, with the folds as by default and with all of them open.
- The sample draws at least one row.
- A row with an `itemId` stands for an item of `session.items` whose `kind` is the module's
  `itemKind`.
- Every row has a key that is unique, is not `section` or `empty`, and a text `rowMark`.
- `empty` is a text that is not empty.
- Each value of `session` and `detail` is changed in turn. For a row with the same key, the `rowMark`
  changes exactly when the drawing does.

`tools` in this test only records the calls, so `draw` must not read what a tool returns.

While working, run the Rust tests of the crate you changed and of all that depends on it
(`rdeps`), or of that crate alone (`package`):

```sh
cargo nextest run --locked --workspace -E 'rdeps(<crate>)'
cargo nextest run --locked --workspace -E 'package(<crate>)'
```

Once before a push, everything:

```sh
(cd web && npm ci --ignore-scripts && npm run check && npm run build && npm test)
(cd web && npm run licences && npm audit --omit=dev)
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo nextest run --locked --workspace
cargo test --doc --locked
cargo deny check advisories bans licenses sources
cargo build --locked -p board-cli
(cd web && npm run test:browser)
```

`npm run licences` reads the installed packages and also checks that `THIRD-PARTY.md` is current. A
view that adds a runtime npm package needs `npm run licences -- --write` in `web/`.

A new or changed help text fails its snapshot in `crates/board-cli/tests/it/help.rs`. Read the
`.snap.new` file beside the snapshot and rename it over the old one if it is right.

## Requests from outside

Only `deployments` takes requests. What follows is server code of that view alone. Another view that
takes requests needs its own.

The page's place Deploys and a userscript on GitHub's pull request pages send
`POST /api/deploy-requests` with `{"url": ...}`, and read with `GET /api/deploy-requests?url=...`.
The server takes only pull request addresses of the owners in `AGENT_BOARD_DEPLOY_OWNERS` (403
otherwise). It answers 503 when no deploy hub runs and the board cannot start one; the entry stays in
the queue.

The request puts an entry in the deploy queue with the state `requested`, and starts a hub where one
is needed and can be started. The server types a message into the accepted hub:
`Board: deploy requested: <PR URL> (deployment <row id>)`, followed by the delivery mark, with
`, with a note` before the address where the user gave one. The message is made only from the address
as the server parsed it and the entry's id, never from the note.

The send is recorded before the first byte is written, so nothing is typed twice. The prompt with the
mark confirms it, and so does a write of the hub to the entry. A line that failed or stayed
unconfirmed for 30 seconds has "Send again", and only the user sends again. A second request for a
pull request that is under way or deployed changes nothing; one for a failed or cancelled deployment
starts it anew.

## What the owning skill must carry

The skill that drives a view holds no copy of this document. It needs to say only what to run and
when. For a deploy hub:

```markdown
- `agent-board deployment --help` lists the verbs.
- Declare yourself the hub once: `agent-board deployment hub --notes --lines`. Say `--notes` only if
  you read the user's deploy notes, and `--lines` only if you act on the board's lines about your
  deployments, both as the next lines say. A declaration without one of them takes it back.
- `Board: ready to merge: <PR URL> (deployment <row id>)`: the pull request can be merged.
  `gate waiting: <run URL>` and `run failed: <run URL>` name a run that waits for an approval or
  failed, and `finished: <PR URL>` a deployment that is done. You need not watch GitHub for these.
- A message `Board: deploy requested: <PR URL> (deployment <row id>)` asks for the deployment of that
  one pull request. Read `agent-board deployment show <row id>` before you start on it, and after
  `note changed` and `go on`: it has the user's deploy note and the signals they gave.
- Where the note has you wait before a step, run
  `agent-board deployment hold <row id> --before '<the step, in short words>'` and do not take the
  step until the message `go on`.
- On `called off`, stop and set the state `cancelled`.
- `left unfinished` says that a hub before you left deployments: `agent-board deployment list` has
  them.
- Write the row's state, runs and note as they change.
- An agent you hand a row writes only that row: its state, runs and note. Give it the row's id. A
  subagent of yours runs the same commands with no session id; an agent that is a session of its own
  adds `--session <SID>` with the hub's id.
```

## The `initiative` view

A `read` view. A session that carries out an initiative (work planned as phases with tasks in files)
runs `agent-board initiative <absolute directory>` once, and `--none` takes it back.

- Source: the planning files, `PHASES.json` and each phase's `TASKS.json`. Only
  `board_core::initiative` reads them. The stored path, `initiativeDir`, is in `SESSION_PRIVATE`.
- Summary: the session's `initiative`, with the fields below.
- Detail: `GET /api/sessions/<sid>/initiative`, with the fields below.
- Module: `web/src/views/initiative.ts`. Its rules are in `web/src/rules/`: the head, grouping,
  order, counting, marks and rows in `initiative-section.ts`, what the page reads from a sentence's
  opening words in `step-sentences.ts`, and what one phase or task says by itself in
  `initiative-step.ts`. What the further blocks of a sheet say is in `task-activity.ts`,
  `task-timeline.ts`, `edited-files.ts`, `task-changes.ts`, `unified-diff.ts` and `phase-work.ts`.
  `components/opened-step.tsx` draws the sheet, with the blocks of `step-activity.tsx`,
  `step-timeline.tsx`, `phase-agents.tsx` and `step-changes.tsx` (and, below the last,
  `phase-files.tsx`, `changed-files.tsx`, `changed-file.tsx` and `file-diff.tsx`).
  `web/src/step-work.ts` asks for the timeline and the agents, `web/src/step-changes.ts` for the
  changes and their files, and they alone write `stores/step-work.ts`. The blocks read that store
  themselves, so that an answer draws nothing else of the page.

What a phase or a task is doing is decided in the server, by `Plan::told` in the `sentences` module
of `board_core::initiative`, from the files, the answers of GitHub and the facts of the session. It
is sent as `says`: `text`, the sentence, and `mark`, one of `done`, `running`, `waiting`, `open`,
`warn` and `other`; that of a phase also has `short`, its short form. That of a task has, where the
sentence ends in how long it has been true (a running call whose start is known, or a report not
recorded yet), `short`, the sentence without the time, and `since`.
[initiative-plan.md](initiative-plan.md) has the order of the sentences. The page derives none of
them.

The summary:

| Field          | What it holds                                                                                    |
| -------------- | ------------------------------------------------------------------------------------------------ |
| `slug`         | the initiative's name                                                                            |
| `stamp`        | changes with what is shown of the plan: the files and every sentence                             |
| `total`        | the number of phases listed                                                                      |
| `counts`       | the number of phases by status                                                                   |
| `groups`       | the number of phases in each group: `waiting`, `work`, `next` and `completed`                    |
| `current`      | the first phase in progress, or null: `id`, `title`, `done`, `total`, `split`, `changed`, `says` |
| `currentCount` | the number of phases in progress                                                                 |
| `problem`      | null, or `reason`, `since` and, when an earlier reading is shown, `readAt`                       |

The page reads neither `current` nor `currentCount`; the server sends them all the same.

A dropped or reverted phase is neither in the summary (`total`, `counts`) nor among the detail's
`phases`.

`done` and `total` of `current` count the tasks that the detail lists. `split` tells whether it has a
task list and is also true for an empty one; the phase's sentence says whether it is not split, is
being split or its tasks were all dropped. `changed` is when its `TASKS.json` last changed.

The detail has `slug`, `stamp`, `problem` as above, `changed` (when `PHASES.json` last changed),
`leftOut` (null, or `entries` and `fields`, the numbers that could not be used) and `phases`. Each
phase has:

- from `PHASES.json`: `id`, `title`, `status`, `blockedBy`, `upstreamGate`, `branch`, `prUrl`,
  `commitUrl`, `startedAt`, `completedAt` and `description`;
- of its `TASKS.json`: `tasks` (the list without the dropped and reverted ones, or null), `changed`, `leftOut`, `problem` (a text, or null),
  `problemSince` and `readAt`;
- `ended`, only on a completed phase: when it ended, the key of the order. It is the recorded
  `completedAt`, else the time its `TASKS.json` last changed, so it may be an estimate and is never
  shown;
- `waitsFor`, only on a phase that is not completed, and always there: the ids of the phases it still
  waits for, empty where it waits for none;
- `splitStartedAt`, only while the phase is being split into tasks, also when `says` tells that the
  split is not finished: when the split started, as `YYYY-MM-DDTHH:MM:SSZ`;
- `says`.

Each task has `id`, `title`, `type`, `model`, `status`, `blockedBy`, `outcome`, `decision`,
`startedAt`, `completedAt`, `description` and `says`. `startedAt`, `completedAt` and `description` are
null where the file has none. A task also has `result`, what came of it, left out where the file has
none. `changed`, `readAt`, `problemSince` and `ended` are left out where
there is no time to give.

The stamp is made over the sentences as well as the files, so that the page asks for the detail
again when only an answer of GitHub or the state of the session has changed what a row says.

What the place Initiative shows:

- The head has the slug as its heading, "2 of 11 completed" with a bar of the same two numbers, three
  figures and at most one warning. The figures are the numbers of phases "Waiting for you", "In work"
  and "To come". They are those of the detail's phases, and before the detail is there those of the
  summary's `groups`; without either, as with an earlier server, there are none. The warning is a
  problem with the files, with "since" its time of day, then "shows the reading of" that of `readAt`,
  and what was left out of `PHASES.json`. Without any of these it says that a phase, or how many
  phases, have a warning. The whole view does not fold.
- The phases stand in groups: "Waiting for you" (the sentence asks the user), "In work" (in progress,
  completed with the mark `warn`, or work on it under way), "To come" (the rest) and, folded at the
  end, "Completed" with its number of phases. A group without a phase is left out. Completed phases
  that warn are first in "In work".
- The completed phases are ordered by `ended`, the latest first. The others are ordered, within their
  group, by being in progress and then by the longest chain of phases they wait for. Where a phase
  that is not completed has no `waitsFor`, as from an earlier server, they stay in the file's order.
  The keys always come from the file's order.
- A phase with tasks has a button that shows them under it. The tasks of the first phase in progress
  are shown at first.
- A press on the row of a phase or a task opens it by itself in a sheet, which closes as an item's
  does: its whole sentence (for a phase that waits for the user its `short`, in which no title is
  cut), its facts (what it waits for, its times and how long it ran, for a phase
  its `pr` item's pull request or its branch and commit, for a task its type, model, outcome and
  decision) and its description: a task's directly under its sentence, above everything else, a
  phase's at the end. A row shows no description. A step without `says`, from an earlier server,
  shows its status as written.
- A row's title and the line under it are read whole, in a list of any width, on as many lines as they
  need. The line is made of parts: an array of `LinePart` (`web/src/rules/line-parts.ts`), drawn by
  `web/src/components/line-parts.tsx`. A line breaks between parts first, and none begins or ends with
  a separator.
- A phase's line begins with its task count, which never breaks. Then comes "working for 2 h", where
  the phase is in progress with the mark `running`, and then `short`. A completed phase with an empty
  `short` says "finished 2 d ago", or "done" without a recorded end. The time of the work is counted
  from `startedAt`, and while the phase is being split from `splitStartedAt`. Without `short`, as from
  an earlier server, the whole `text` stands there and no time of the work.
- Two texts are limited, and a press on the row shows each whole: the `short` of a phase in progress
  with the mark `waiting`, which holds what the user is asked, to three lines, and the sentence of a
  task in progress with the mark `running`, which holds what an agent calls its work, to two lines.
- A phase's row has nothing at its right but the arrow or the button of its tasks, and a task's row
  has nothing there. A task's line is its sentence, then "started" or "finished" with that time, then
  its type (unless it is `implementation`), model and outcome. A task that is done and has its finish
  time says no sentence. A completed task with both `startedAt` and `completedAt` also says how long
  it ran, "ran 14 min", right after "finished", in a part that never breaks; where either time is
  absent or unreadable, or the end is before the start, it says nothing of that. Where the task's
  `says` has `short` and `since`, the sentence is `short` and the time since `since` is a part of its
  own, "for 6 min", which the limit leaves in sight.
- The sheet of a task also has "Result" (its `result`, above the facts) and, under the facts,
  "Activity", "Timeline" and "Changes". The sheet of a phase has the fact "Agents" and "Changes".
  "Changes" is there for a task that is in progress, completed or blocked, and for a phase that is in
  progress or completed.
- "Activity" says of a task in progress what its agents do now, when they were last heard and what
  they wait on, and of any task with tied agents its calls, edited files, agents and launches.
  "Timeline" has their calls line by line in a box that scrolls by itself, with "Earlier" for the
  lines before them. A line says how its call came out only where something is known to be wrong or it
  still runs: a call that is over without such a mark has no words for it, whether or not its end was
  told. The end of a call comes from a hook event of its own; a session started with an older,
  narrower set of hooks reports it only through the event of the whole batch. The lines of a helper
  stand in by one step and those of a helper's helper by two.
- A task's timeline, and a phase's agents, are asked when the sheet opens and when the step goes
  into or out of progress, and every 10 seconds while it is in progress or the last request failed.
  A hidden page asks nothing.
- "Changes" is folded at first, and nothing of the changes is asked until it is opened; a diff that
  does not come with the list is asked when its file is opened. Nothing is asked again by itself:
  "Read again" does it, offered where a reading failed in a way that may pass, where a task's agents
  have edited or run something since, where a task or a phase was in progress when its changes were
  read and no longer is, and for a phase in progress.
- The list shows git's count. A task's head says until then how many files its agents edited. That
  number counts their edits, not what a command changed, and stands only where it is exact: the
  setting is `full`, the agents are tied and all their lines are held, and each edit has a known
  outcome. Otherwise no number is given.
- A phase's files are listed for the whole phase or, with "By task", under each task's commit. The
  files of a commit of no known task have no diffs there.
- What cannot be told is said in its place: "The host could not say what was done.", "No activity is
  known for this task yet." or that the session reports none, "The host did not send the changes." or
  the reason the server gives for having none. A file without a diff says why; one whose content the
  board does not show says only `not shown`. With `AGENT_BOARD_TASK_ACTIVITY=off` no command and no
  number of edited files is shown and "Changes" says that it is switched off; a task's sheet then
  asks for no changes, and a phase's is told by the server that they are switched off.

How it uses the contract:

- `kind` is "Initiative" and `title` the slug. `count` says "2 of 11 completed", and `progress`
  holds the same two numbers. Both are left out where the files could not be read and nothing is
  known of the phases, and so are the `figures`. The place draws the `title` as its heading, and all
  `notes` as one warning.
- `foldScope` is the slug, so the folds survive a new session id. "Completed" is one of them, with
  the key `completed`, and is closed until the user opens it.
- `summary` returns `null` until there is a valid summary.
- A detail with another slug is of a directory named before, and is ignored. Until the detail is
  there, a row says that the plan is loading, and the place says why where it could not be loaded.
- There is no `startsFolded`, no `search` and no `label`: a search works on the Inbox alone, and no row
  is an item.
- `draw` builds the rows of phases and tasks from `StepRow` of
  `web/src/components/step-row.tsx`, not from `tools.row`, and opens one with `openStep`. That is a
  tool the page hands this module alone, and no part of the contract.

## The `deployments` view

A `written` view by which a session declares that it is a deploy hub. It has no view module: its rows
are the entries of the deploy queue, one for each pull request or workflow run that is to go to
production, and the page draws them in its place Deploys, not on a session's page. No board stores
them. The API shows them as items of kind `deploy` on the board of the last hub.

- Declaration: `agent-board deployment hub`, with `--notes` by a hub that reads deploy notes and
  `--lines` by one that is to be typed what happens to its deployments, once it is the accepted hub
  (the rules are in [internals.md](internals.md#deploy-lines-and-waits)); `--none` takes it back.
  Its `label` is "Deploy hub". A hub that was taken back stays taken back
  after `/clear`. A session that declares it works on the queue once it is the accepted hub: the
  user presses "Accept" for it, or the board started it.
- Commands: `agent-board deployment` with `hub`, `add`, `show`, `state`, `hold`, `run`, `note`,
  `list`, `find` and `wait`. `agent-board deployment --help` prints them with their arguments. `hub`,
  `find` and `wait` are for any session, the rest for the accepted hub. `agent-board item` refuses a
  row.
- Rules: `crates/board-core/src/deploy_queue/` and, for what a deployment is,
  `crates/board-core/src/deployments.rs`. Routes: `handlers/deployments.rs`, below
  `/api/sessions/<sid>/deployments`.
- Ids: `deploy-<owner>-<repo>-<number>` for a pull request and `deploy-<owner>-<repo>-run-<run id>`
  for a workflow run. An entry carried over from a board keeps the id it had there.
- States of a row: `queued`, `merging`, `deploying`, `needs_you`, `succeeded`, `failed`, `cancelled`,
  and `requested`, which only the server sets. States of a run: `queued`, `running`,
  `waiting_approval`, `succeeded`, `failed`, `cancelled`.
- `succeeded` makes the item `done`, `cancelled` makes it `dropped`, every other state leaves it
  `open`. A `failed` row is not finished.

What a write leaves alone or removes:

- `add` of a finished row starts it anew. Of a `requested` row it takes it over. Of any other row,
  `failed` included, it changes nothing.
- `state` without `--note` keeps the note. `--note ''` removes it. Any state but `needs_you` lifts a
  hold.
- `run` without `--stage` removes the run's stage. Without `--label` the label stays.
- `note` with `""` removes the note.

The note that `note` and `state` write is the hub's. The deploy note is the user's: the hub reads it
with `show` and cannot change it.
