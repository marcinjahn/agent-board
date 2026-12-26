/* Every element of the page has one owner: a component, or the page script for what is handed over
   to it. */

import assert from "node:assert";
import fs from "node:fs";
import path from "node:path";
import { describe, test } from "vitest";

import {
  ATTRIBUTES_HANDED_OVER,
  FRAME_ATTRIBUTES,
  HANDED_OVER,
  MOUNT_POINTS,
} from "../../src/components/handed-over.tsx";
import {
  COMPONENTS,
  MOUNT_SCRIPT,
  PAGE,
  PAGE_SCRIPT,
  SCRIPTS,
} from "./page-files.js";
import { secondOwners } from "./page-owners.js";

const source = (file) => ({
  file: path.basename(file),
  text: fs.readFileSync(file, "utf8"),
});

test("no element of the page has a second owner", () => {
  assert.deepStrictEqual(
    secondOwners({
      script: source(PAGE_SCRIPT),
      components: SCRIPTS.filter(
        (file) => file === MOUNT_SCRIPT || path.dirname(file) === COMPONENTS,
      ).map(source),
      mount: path.basename(MOUNT_SCRIPT),
      handedOver: HANDED_OVER,
      attributesHandedOver: ATTRIBUTES_HANDED_OVER,
      frameAttributes: FRAME_ATTRIBUTES,
      mountPoints: MOUNT_POINTS,
    }),
    [],
  );
});

test("index.html leaves the mount point empty", () => {
  assert.match(
    fs.readFileSync(PAGE, "utf8"),
    /<div class="wrap" data-arrangement="phone" data-view="decisions"><\/div>/,
  );
});

describe("a second owner is found", () => {
  const SCRIPT = `
    function $(id) { return document.getElementById(id); }
    function wrap() { return document.querySelector(".wrap"); }
    wrap().toggleAttribute("data-open", true);
    [".foot"].forEach(function (part) { document.querySelector(part).inert = true; });
    ["lent", "within"].some(function (id) { return $(id).hidden; });
    $("lent").append(h("p", { id: "made" }));
    $("made").hidden = $("within").hidden;
    document.querySelector('link[rel="icon"]').remove();
  `;
  const PAGE_COMPONENT = `
    export function Page({ count }) {
      return (
        <>
          <h1 class="title" id="owned" data-count={count}>{count}</h1>
          <HandedOver as="div" class="lent" id="lent" hidden>
            <span id="within">Text</span>{" "}
          </HandedOver>
          <Handle id="handle" class="handle" />
          <div class="foot"><b class="total">{count}</b></div>
        </>
      );
    }
  `;
  const MOUNT = `
    const wrap = document.querySelector(".wrap");
    if (wrap) render(<Page count={1} />, wrap);
  `;

  function faultsOf({
    script = "",
    page = (text) => text,
    component = "",
    mount = "",
    handedOver = ["lent"],
    attributesHandedOver = [".wrap", ".foot"],
    mountPoints = [],
  }) {
    return secondOwners({
      script: { file: "script.js", text: SCRIPT + script },
      components: [
        { file: "page.tsx", text: page(PAGE_COMPONENT) },
        { file: "other.tsx", text: component },
        { file: "mount.tsx", text: MOUNT + mount },
      ],
      mount: "mount.tsx",
      handedOver,
      attributesHandedOver,
      frameAttributes: ["data-view", "dragging", "--width"],
      mountPoints,
    });
  }

  function replaced(from, to) {
    return (text) => {
      assert.ok(text.includes(from));
      return text.replace(from, to);
    };
  }

  test("but none where each keeps to its own", () => {
    assert.deepStrictEqual(faultsOf({}), []);
  });

  test.each([
    ["by its id", `$("owned").hidden = true;`, "#owned"],
    ["by the document", `document.getElementById("owned");`, "#owned"],
    [
      "by an id in a list",
      `["lent", "owned"].map(function (id) { return $(id); });`,
      "#owned",
    ],
    [
      "by an id in a record",
      `var HANDLE = { id: "owned" }; $(HANDLE.id).focus();`,
      "#owned",
    ],
    [
      "by an id as a selector",
      `$("lent").parentNode.querySelector("#owned");`,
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
      `[".foot", ".title"].forEach(function (at) { document.querySelector(at); });`,
      ".title",
    ],
    [
      "from the mount point",
      `wrap().querySelector(".total").textContent = "";`,
      ".total",
    ],
    ["upwards from within", `$("lent").closest(".title");`, ".title"],
  ])("when the script reaches an element of a component %s", (_, script, named) => {
    const faults = faultsOf({ script });
    assert.strictEqual(faults.length, 1);
    assert.match(
      faults[0],
      /^script\.js (reaches|names) .* which a component owns$/,
    );
    assert.ok(faults[0].includes(named));
  });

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
    [
      "the content of the mount point",
      `wrap().append(x);`,
      /the content of \.wrap/,
    ],
    [
      "the content of a box",
      `document.querySelector(".foot").textContent = "";`,
      /the content of \.foot/,
    ],
  ])("when the script reaches %s", (_, script, expected) => {
    const faults = faultsOf({ script });
    assert.strictEqual(faults.length, 1);
    assert.match(faults[0], expected);
  });

  test.each([
    ["sets an attribute", `wrap().setAttribute("data-view", "both");`, "data-view"],
    ["reads an attribute", `if (wrap().getAttribute("data-view")) go();`, "data-view"],
    ["writes by a function", `write(wrap(), "data-view", "both");`, "data-view"],
    ["writes the data set", `wrap().dataset.view = "both";`, "data-view"],
    ["toggles a class", `wrap().classList.toggle("dragging", on);`, "dragging"],
    ["removes a property", `wrap().style.removeProperty("--width");`, "--width"],
    [
      "asks by the selector",
      `document.querySelector(".wrap").style.setProperty("--width", "1px");`,
      "--width",
    ],
  ])("when the script %s of the mount point that the frame owns", (_, script, name) => {
    assert.deepStrictEqual(faultsOf({ script }), [
      `script.js reaches ${name} of .wrap, which the frame owns`,
    ]);
  });

  test("when the script keeps the mount point in a variable", () => {
    assert.deepStrictEqual(faultsOf({ script: `var el = wrap(); write(el);` }), [
      "script.js keeps .wrap in a variable, which hides what it does there",
    ]);
  });

  test("but none for an attribute of the same name on another element", () => {
    assert.deepStrictEqual(
      faultsOf({ script: `h("p", { "data-view": "own" }); wrap().inert = true;` }),
      [],
    );
  });

  test("when an element is taken off the list and the script still writes it", () => {
    const page = (text) =>
      replaced(
        '<HandedOver as="div" class',
        "<div class",
      )(text).replace("</HandedOver>", "</div>");
    const faults = faultsOf({ page, handedOver: [] });
    for (const id of ["lent", "within"])
      assert.ok(
        faults.includes(`script.js reaches #${id}, which a component owns`),
      );
  });

  test.each([
    [".wrap", [".foot"]],
    [".foot", [".wrap"]],
  ])(
    "when the attributes of %s are taken off the list and the script still writes them",
    (selector, attributesHandedOver) => {
      assert.deepStrictEqual(
        [...new Set(faultsOf({ attributesHandedOver }))],
        [`script.js reaches ${selector}, which a component owns`],
      );
    },
  );

  test.each([
    [
      "changes an attribute of it",
      { page: replaced('id="lent" hidden', 'id="lent" hidden={!count}') },
      /changes hidden/,
    ],
    [
      "spreads attributes on it",
      { page: replaced('id="lent" hidden', 'id="lent" {...rest}') },
      /changes \.\.\./,
    ],
    [
      "changes an element in it",
      {
        page: replaced('<span id="within">', '<span id="within" title={count}>'),
      },
      /changes title/,
    ],
    [
      "changes a text in it",
      { page: replaced(">Text<", ">{count}<") },
      /changes the content/,
    ],
    [
      "puts a component in it",
      { page: replaced(">Text<", "><Other /><") },
      /<Other> of page\.tsx stands within/,
    ],
    [
      "looks it up",
      { component: `document.getElementById("lent").hidden = true;` },
      /other\.tsx reaches #lent/,
    ],
    [
      "looks up what is in it",
      { component: `document.querySelector("#within");` },
      /other\.tsx reaches #within/,
    ],
  ])("when a component %s, though it is handed over", (_, sources, expected) => {
    const faults = faultsOf(sources);
    assert.strictEqual(faults.length, 1);
    assert.match(faults[0], expected);
  });

  test.each([
    [
      "changes one of a box",
      {
        page: replaced('<div class="foot">', '<div class="foot" inert={!count}>'),
      },
      /changes inert/,
    ],
    [
      "spreads some on a box",
      { page: replaced('<div class="foot">', '<div class="foot" {...rest}>') },
      /changes \.\.\./,
    ],
    [
      "looks up a box",
      { component: `document.querySelector(".foot").inert = true;` },
      /other\.tsx reaches \.foot/,
    ],
    [
      "looks up the mount point",
      { component: `document.querySelector(".wrap").inert = true;` },
      /other\.tsx reaches \.wrap/,
    ],
    [
      "mounts the page and writes there",
      { mount: `wrap.setAttribute("data-view", "both");` },
      /mount\.tsx reaches \.wrap/,
    ],
  ])(
    "when a component %s, though the attributes are handed over",
    (_, sources, expected) => {
      const faults = faultsOf(sources);
      assert.strictEqual(faults.length, 1);
      assert.match(faults[0], expected);
    },
  );

  test("when a component renders an element of its own that is handed over", () => {
    const faults = faultsOf({ component: `const a = <p id="lent" />;` });
    assert.ok(
      faults.includes("<p> of other.tsx renders #lent, which is handed over"),
    );
  });

  const made = `$("lent").append(h("div", { class: "spot" }));`;

  test("but none where it only makes a mount point", () => {
    assert.deepStrictEqual(
      faultsOf({ script: made, mountPoints: [".spot"] }),
      [],
    );
  });

  test.each([
    [
      "the script fills a mount point",
      { script: `h("div", { class: "spot" }, "text");` },
      /script\.js fills \.spot/,
    ],
    [
      "the script gives a mount point its text",
      { script: `h("div", { class: "spot", text: "text" });` },
      /script\.js fills \.spot/,
    ],
    [
      "the script looks a mount point up",
      { script: `${made} document.querySelector(".spot").remove();` },
      /script\.js reaches \.spot/,
    ],
    ["nothing makes a mount point", {}, /does not make it/],
    [
      "a component renders a mount point",
      { script: made, component: `const a = <div class="spot" />;` },
      /rendered by a component/,
    ],
  ])("when %s", (_, sources, expected) => {
    const faults = faultsOf({ ...sources, mountPoints: [".spot"] });
    assert.ok(faults.some((fault) => expected.test(fault)), faults.join("; "));
  });

  test("when a list names an element that no component hands over", () => {
    assert.deepStrictEqual(
      faultsOf({
        handedOver: ["lent", "gone"],
        attributesHandedOver: [".wrap", ".foot", ".gone"],
      }),
      [
        "#gone is handed over, but not rendered once as such",
        ".gone is handed over, but rendered by no component",
      ],
    );
  });
});
