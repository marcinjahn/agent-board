/* The page's rules on mirrored items (`mirroredItems` of a session in `GET /api/board`), the items
   the server shows for the dialogs open in a session's terminal: which of them are open or just
   ended, what a row and a notification say of one, and what the search looks through. No field is
   taken to be well formed. Every text comes from the session, so it is inserted as text, never as
   HTML. */

import type { MirroredItem } from "../payloads.ts";

/* A mirrored item before any of its fields is checked. */
type StoredItem = { [Field in keyof MirroredItem]?: unknown };

/* One that has an id and a kind the page knows. */
export type ListedItem = StoredItem & Pick<MirroredItem, "id" | "kind">;

type Fields = Record<string, unknown>;

export type Question = {
  question: string;
  options: { label: string; description: string }[];
};

export type Lines = {
  title: string;
  questions: Question[];
  subagent: string;
  ending: string[];
};

var KINDS: unknown[] = ["question", "plan", "permission"];

/* What an ending says, beside an answered one. A `how` that is not listed reads as closed. */
var ENDINGS: Record<string, string> = {
  approved: "Approved",
  dismissed: "Dismissed",
  rejected: "Rejected",
  denied_or_dismissed: "Denied or dismissed",
};
var CLOSED = "Closed in the terminal";

function record(value: unknown): Fields {
  return value && typeof value === "object" ? (value as Fields) : {};
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : [];
}

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function oneLine(value: string): string {
  return value.replace(/\s+/g, " ").trim();
}

function isItem(item: unknown): item is ListedItem {
  return (
    text(record(item).id) !== "" && KINDS.indexOf(record(item).kind) !== -1
  );
}

function isOpen(item: StoredItem): boolean {
  return item.ended == null;
}

/* The items the list shows, open and just ended, in the payload's order. `ended`: the page takes
   the session for ended, so none of its dialogs can still be open. */
function listed(session: unknown, ended: boolean): ListedItem[] {
  return list(record(session).mirroredItems).filter(
    function (item): item is ListedItem {
      return isItem(item) && !(ended && isOpen(item));
    },
  );
}

/* The items that need the user. */
function open(session: unknown, ended: boolean): ListedItem[] {
  return listed(session, ended).filter(isOpen);
}

function option(value: unknown): Question["options"][number] {
  return {
    label: text(record(value).label),
    description: text(record(value).description),
  };
}

function questions(item: StoredItem): Question[] {
  if (item.kind !== "question") return [];
  return list(item.questions)
    .map(function (value) {
      return {
        question: text(record(value).question),
        options: list(record(value).options)
          .map(option)
          .filter(function (entry) {
            return entry.label !== "";
          }),
      };
    })
    .filter(function (entry) {
      return entry.question !== "";
    });
}

function title(item: StoredItem, asked: Question[]): string {
  if (item.kind === "question")
    return asked.length ? "" : "A question waits in the terminal";
  if (item.kind === "plan") return "A plan waits for approval";
  var wants = (text(item.tool) || "A tool") + " wants to run";
  var description = text(item.description);
  return description ? wants + ": " + description : wants;
}

function answered(ending: Fields, asked: Question[]): string[] {
  var answers = list(ending.answers)
    .map(function (value) {
      return {
        question: text(record(value).question),
        answer: text(record(value).answer),
      };
    })
    .filter(function (entry) {
      return entry.answer !== "";
    });
  if (!answers.length) return ["Answered in the terminal"];
  if (asked.length <= 1 && answers.length === 1)
    return ["Answered: " + answers[0].answer];
  return ["Answered"].concat(
    answers.map(function (entry) {
      return entry.question
        ? entry.question + ": " + entry.answer
        : entry.answer;
    }),
  );
}

function endingLines(item: StoredItem, asked: Question[]): string[] {
  if (isOpen(item)) return [];
  var ending = record(item.ended);
  var how = text(ending.how);
  if (how === "answered") return answered(ending, asked);
  return [
    Object.prototype.hasOwnProperty.call(ENDINGS, how) ? ENDINGS[how] : CLOSED,
  ];
}

/* What the row of `item` shows: `{title, questions, subagent, ending}`. `title` is empty when the
   questions say what waits; `questions` are `{question, options: [{label, description}]}`;
   `subagent` is the line that says who asked, empty for the session itself; `ending` are the
   lines that say how it ended, none while it is open. */
function lines(item: unknown): Lines {
  var it: StoredItem = record(item);
  var asked = questions(it);
  return {
    title: title(it, asked),
    questions: asked,
    subagent: it.subagent === true ? "Asked by a subagent." : "",
    ending: endingLines(it, asked),
  };
}

/* One line that says what waits: of a question dialog, its first question. */
function summary(item: unknown): string {
  var shown = lines(item);
  return oneLine(shown.title || shown.questions[0].question);
}

/* What a notification says of an open item: what it is, and of a question dialog its first
   question, of a permission dialog what would run. Unlike summary() it has no words for what is
   not known. */
function asked(item: ListedItem): { of: ListedItem["kind"]; detail?: string } {
  var shown = lines(item);
  var said = "";
  if (item.kind === "permission") said = shown.title;
  else if (shown.questions.length) said = shown.questions[0].question;
  var detail = oneLine(said);
  return detail ? { of: item.kind, detail: detail } : { of: item.kind };
}

function searchText(item: unknown): string {
  var shown = lines(item);
  var parts = [shown.title, shown.subagent];
  shown.questions.forEach(function (entry) {
    parts.push(entry.question);
    entry.options.forEach(function (choice) {
      parts.push(choice.label, choice.description);
    });
  });
  return parts.concat(shown.ending).join(" ").toLowerCase();
}

export { open, listed, lines, summary, asked, searchText };
