/* Every element of the page has one owner: a component, or the frame for what it writes on
   `.wrap`. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { describe, test } from "vitest";

import { FRAME_ATTRIBUTES } from "../../src/frame.ts";
import {
  COMPONENTS,
  FRAME_SCRIPT,
  MOUNT_SCRIPT,
  PAGE,
  SCRIPTS,
  SOURCES,
} from "./page-files.js";
import { secondOwners } from "./page-owners.js";

const nameOf = (file) => path.relative(SOURCES, file);
const source = (file) => ({
  file: nameOf(file),
  text: fs.readFileSync(file, "utf8"),
});

/* What index.html writes that a module changes: the colours of the browser's bars. */
const WRITTEN = [
  ...fs
    .readFileSync(PAGE, "utf8")
    .matchAll(/<meta\s+name="theme-color"[^>]*>/g),
].map(([tag]) => ({
  tag: "meta",
  attributes: [...tag.matchAll(/\s([\w-]+)=/g)].map(([, name]) => name),
}));

/* What the other modules ask the page for: where something is, the rows the cursor walks and the
   focus is in, what a redraw moves, and the bars' colours, which one module writes. */
const ASKS = {
  "appearance.ts": ['meta[name="theme-color"]'],
  "cursor.ts": ["#app", "#app :is([data-item], [data-step])"],
  "layout.ts": ["#app", "#control"],
  "movement.ts": [
    "#app, #main-scroll, #main-items, #main-initiative, #deploys-place, #sessions, #tabs, #sessions-rail, #places-row, #phone-bar, .custom-view, section.plan",
    ".grouped, .folded-end, .grouped-rows > li, .rail-session, .warnings-line, .note, .window-notice, .plan-head, .view-line, .pause-all, #pause-all-question, #pause-all-report, #deploys-hub, .empty",
    ".grouped-mark, .count, .grouped-number, .plan-count",
    "#sessions",
    "[aria-labelledby], .grouped, .folded-end",
  ],
  "page-keys.ts": ["#control"],
};

test("no element of the page has a second owner", () => {
  const rendering = (file) =>
    file === MOUNT_SCRIPT || path.dirname(file) === COMPONENTS;
  assert.deepStrictEqual(
    secondOwners({
      modules: SCRIPTS.filter((file) => !rendering(file)).map(source),
      components: SCRIPTS.filter(rendering).map(source),
      mount: nameOf(MOUNT_SCRIPT),
      frame: nameOf(FRAME_SCRIPT),
      frameAttributes: FRAME_ATTRIBUTES,
      written: WRITTEN,
      asks: ASKS,
    }),
    [],
  );
});

test("index.html leaves the mount point empty", () => {
  assert.match(
    fs.readFileSync(PAGE, "utf8"),
    /<div class="wrap" data-arrangement="phone" data-view="overview"><\/div>/,
  );
});

describe("a second owner is found", () => {
  const SCRIPT = `
    function $(id) { return document.getElementById(id); }
    document.body.append(make("p", { id: "made" }));
    $("made").hidden = true;
    document.querySelector('link[rel="icon"]').remove();
  `;
  const PAGE_COMPONENT = `
    export function Page({ count }) {
      return (
        <>
          <h1 class="title" id="owned" data-count={count}>{count}</h1>
          <div class="box" id="box">
            <span id="within">Text</span>{" "}
          </div>
          <Handle id="handle" class="handle" />
          <div class="foot"><b class="total">{count}</b></div>
        </>
      );
    }
  `;
  const WRAP = 'document.querySelector(".wrap")';
  const MOUNT = `
    const wrap = document.querySelector(".wrap");
    if (wrap) render(<Page count={1} />, wrap);
  `;

  test("when a module reaches what index.html writes without being let ask for it", () => {
    assert.deepStrictEqual(
      faultsOf({
        script: `document.querySelector('meta[name="shade"]');`,
        written: [{ tag: "meta", attributes: ["name"] }],
      }),
      ['script.js reaches meta[name="shade"], which index.html writes'],
    );
  });

  function faultsOf({
    script = "",
    component = "",
    mount = "",
    asks = {},
    written = [],
  }) {
    return secondOwners({
      modules: [
        { file: "script.js", text: SCRIPT + script },
        { file: "frame.js", text: `${WRAP}.dataset.view = "both";` },
      ],
      components: [
        { file: "page.tsx", text: PAGE_COMPONENT },
        { file: "other.tsx", text: component },
        { file: "mount.tsx", text: MOUNT + mount },
      ],
      mount: "mount.tsx",
      frame: "frame.js",
      frameAttributes: ["data-view", "dragging", "--width"],
      written,
      asks,
    });
  }

  test("but none where each keeps to its own", () => {
    assert.deepStrictEqual(faultsOf({}), []);
  });

  test.each([
    ["by its id", `$("owned").hidden = true;`, "#owned"],
    ["by the document", `document.getElementById("owned");`, "#owned"],
    [
      "by an id in a list",
      `["made", "owned"].map(function (id) { return $(id); });`,
      "#owned",
    ],
    [
      "by an id in a record",
      `var HANDLE = { id: "owned" }; $(HANDLE.id).focus();`,
      "#owned",
    ],
    [
      "by an id as a selector",
      `$("made").parentNode.querySelector("#owned");`,
      "#owned",
    ],
    ["by an id given to a component", `$("handle").focus();`, "#handle"],
    ["by its class", `document.querySelector(".title").remove();`, ".title"],
    [
      "by its tag",
      `document.querySelectorAll("p, h1").forEach(write);`,
      "p, h1",
    ],
    [
      "by an attribute",
      `document.querySelectorAll("[data-count]").forEach(write);`,
      "[data-count]",
    ],
    [
      "by a selector in a list",
      `[".nowhere", ".title"].forEach(function (at) { document.querySelector(at); });`,
      ".title",
    ],
    [
      "from what a function finds",
      `function nowhere() { return document.querySelector(".nowhere"); }
       nowhere().querySelector(".title");`,
      ".title",
    ],
    [
      "from the body",
      `document.body.querySelector(".total").textContent = "";`,
      ".total",
    ],
    ["upwards from within", `$("made").closest(".title");`, ".title"],
    ["by the mount point", `${WRAP}.inert = true;`, ".wrap"],
    [
      "by the mount point kept in a variable",
      `var el = ${WRAP}; write(el);`,
      ".wrap",
    ],
  ])(
    "when a module reaches an element of a component %s",
    (_, script, named) => {
      const faults = faultsOf({ script });
      assert.strictEqual(faults.length, 1);
      assert.match(
        faults[0],
        /^script\.js (reaches|names) .* which a component owns$/,
      );
      assert.ok(faults[0].includes(named));
    },
  );

  test.each([
    [
      "an id nobody makes",
      `$("nowhere").focus();`,
      /#nowhere, which it does not make/,
    ],
    [
      "a selector the source does not tell",
      `document.querySelector(at);`,
      /does not tell/,
    ],
    [
      "a collection",
      `document.getElementsByClassName("title");`,
      /does not tell/,
    ],
  ])("when a module reaches %s", (_, script, expected) => {
    const faults = faultsOf({ script });
    assert.strictEqual(faults.length, 1);
    assert.match(faults[0], expected);
  });

  test.each([
    [
      "sets an attribute",
      `${WRAP}.setAttribute("data-view", "both");`,
      "data-view",
    ],
    [
      "reads an attribute",
      `if (${WRAP}.getAttribute("data-view")) go();`,
      "data-view",
    ],
    [
      "writes by a function",
      `write(${WRAP}, "data-view", "both");`,
      "data-view",
    ],
    ["writes the data set", `${WRAP}.dataset.view = "both";`, "data-view"],
    [
      "toggles a class",
      `${WRAP}.classList.toggle("dragging", on);`,
      "dragging",
    ],
    [
      "removes a property",
      `${WRAP}.style.removeProperty("--width");`,
      "--width",
    ],
    [
      "sets a property",
      `${WRAP}.style.setProperty("--width", "1px");`,
      "--width",
    ],
  ])(
    "when a module %s of the mount point that the frame owns",
    (_, script, name) => {
      assert.deepStrictEqual(faultsOf({ script }), [
        `script.js reaches ${name} of .wrap, which the frame owns`,
      ]);
    },
  );

  test("but none for an attribute of the same name on another element", () => {
    assert.deepStrictEqual(
      faultsOf({
        script: `h("p", { "data-view": "own" }); $("made").setAttribute("data-view", "own");`,
      }),
      [],
    );
  });

  test.each([
    [
      "looks up the mount point",
      { component: `document.querySelector(".wrap").inert = true;` },
      /other\.tsx reaches \.wrap, which the frame owns/,
    ],
    [
      "mounts the page and writes there",
      { mount: `wrap.setAttribute("data-view", "both");` },
      /mount\.tsx reaches \.wrap, which the frame owns/,
    ],
  ])("when a component %s", (_, sources, expected) => {
    const faults = faultsOf(sources);
    assert.strictEqual(faults.length, 1);
    assert.match(faults[0], expected);
  });

  test("but none where a module is let ask for an element", () => {
    assert.deepStrictEqual(
      faultsOf({
        script: `$("owned").focus(); $("made").closest(".title");`,
        asks: { "script.js": ["#owned", ".title"] },
      }),
      [],
    );
  });

  test("when a module is let ask for what it does not", () => {
    assert.deepStrictEqual(faultsOf({ asks: { "script.js": ["#owned"] } }), [
      "script.js is let ask for #owned, which it does not",
    ]);
  });

  test("when a module that is let ask for the mount point writes what the frame owns", () => {
    assert.deepStrictEqual(
      faultsOf({
        script: `${WRAP}.dataset.view = "both";`,
        asks: { "script.js": [".wrap"] },
      }),
      [
        "script.js reaches data-view of .wrap, which the frame owns",
        "script.js is let ask for .wrap, which it does not",
      ],
    );
  });
});
