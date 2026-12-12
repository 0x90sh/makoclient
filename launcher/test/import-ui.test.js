import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  changedIds,
  groupSummary,
  importErrorMessage,
  logoUrl,
  rowModel,
  importedMessage,
  offerSources,
  offerText,
  plural,
} from "../import-ui.js";

const plan = (...items) => ({
  groups: [{ group: "video", items }, { group: "hud", items: [] }],
});
const item = (id, unchanged = false, selected = true) => ({
  id,
  unchanged,
  selected,
});
const source = (name, supported = true) => ({
  source: name,
  label: name,
  supported,
});

test("changedIds keeps only selected items that change", () => {
  const result = changedIds(
    plan(item("a"), item("b", true), item("c", false, false), item("d")),
  );
  assert.deepEqual(result, ["a", "d"]);
});

test("offerSources hides unsupported clients and clients with no changes", () => {
  const plans = new Map([
    ["lunar", plan(item("a"))],
    ["badlion", plan(item("a", true))],
  ]);
  const sources = [
    source("lunar"),
    source("badlion"),
    source("labymod", false),
    source("dawn"),
  ];
  assert.deepEqual(
    offerSources(sources, plans).map((entry) => entry.source),
    ["lunar", "dawn"],
  );
});

test("offer and result lines match the product text", () => {
  assert.equal(
    offerText("Lunar Client"),
    "Coming from Lunar Client? Import your settings and play like you always do, with better FPS.",
  );
  assert.equal(
    offerText("Minecraft"),
    "Coming from Minecraft? Import your settings and play like you always do, with better FPS.",
  );
  assert.equal(
    rowModel({ source: "vanilla", label: "Minecraft" }, undefined).text,
    "Coming from Minecraft? Import your settings and play like you always do, with better FPS.",
  );
  assert.equal(
    rowModel(lunar, undefined).text,
    offerText("Lunar Client", "lunar"),
  );
  assert.equal(importedMessage("Lunar Client", 26), "Imported 26 settings from Lunar Client");
  assert.equal(importedMessage("Minecraft", 1), "Imported 1 setting from Minecraft");
  assert.equal(plural(0, "setting"), "0 settings");
});

test("import errors are plain sentences", () => {
  assert.equal(importErrorMessage("Mako Client is running. Close it first."), "Close the game first.");
  assert.equal(importErrorMessage("sign in first, please"), "Sign in first.");
  assert.equal(importErrorMessage("disk full"), "Disk full.");
});

const lunar = { source: "lunar", label: "Lunar Client", supported: true };
const labels = (model) => model.actions.map((action) => action.label);

test("offer row has Import settings and Not now", () => {
  const model = rowModel(lunar, undefined);
  assert.equal(model.state, "offer");
  assert.equal(model.icon, "moon");
  assert.deepEqual(labels(model), ["Import settings", "Not now"]);
});

test("rows show the client logo only for a safe PNG data URL", () => {
  const logo = "data:image/png;base64,AQID";
  assert.equal(rowModel({ ...lunar, icon: logo }, undefined).image, logo);
  assert.equal(rowModel({ ...lunar, icon: logo }, { kind: "importing" }).image, logo);
  assert.equal(rowModel(lunar, undefined).image, "");
  assert.equal(rowModel({ ...lunar, icon: null }, undefined).image, "");
  for (const bad of [
    "https://example.com/logo.png",
    "data:image/svg+xml;base64,AQID",
    'data:image/png;base64,AQID" onerror="x',
    "javascript:alert(1)",
    42,
  ])
    assert.equal(logoUrl(bad), "", String(bad));
});

test("busy row shows a disabled Importing button", () => {
  const model = rowModel(lunar, { kind: "importing" });
  assert.equal(model.state, "importing");
  assert.deepEqual(labels(model), ["Importing…"]);
  assert.equal(model.actions[0].id, "busy");
});

test("success row has a check, the count, the summary and Undo", () => {
  const model = rowModel(lunar, {
    kind: "done",
    message: importedMessage("Lunar Client", 23),
    summary: groupSummary(
      {
        groups: [
          { group: "video", items: [item("a"), item("b"), item("c")] },
          { group: "controls", items: [item("d")] },
          { group: "sound", items: [item("g")] },
          { group: "packs", items: [item("h")] },
          { group: "servers", items: [item("i"), item("j")] },
          { group: "mods", items: [] },
          { group: "hud", items: [item("e"), item("f")] },
        ],
      },
      ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j"],
    ),
    backup: { id: "x" },
  });
  assert.equal(model.state, "done");
  assert.equal(model.icon, "check");
  assert.equal(model.text, "Imported 23 settings from Lunar Client");
  assert.equal(model.summary, "Video 3 · Controls 1 · Sound 1 · Resource packs 1 · Servers 2 · HUD 2");
  assert.deepEqual(labels(model), ["Undo"]);
});

test("error row shows the reason and Try again", () => {
  const model = rowModel(lunar, { kind: "error", message: "Close the game first." });
  assert.equal(model.state, "error");
  assert.equal(model.text, "Close the game first.");
  assert.deepEqual(labels(model), ["Try again"]);
});

test("undo shows Undoing then Settings restored with no actions", () => {
  const undoing = rowModel(lunar, { kind: "undoing" });
  assert.equal(undoing.text, "Undoing…");
  assert.deepEqual(undoing.actions, []);
  const restored = rowModel(lunar, { kind: "restored" });
  assert.equal(restored.text, "Settings restored");
  assert.equal(restored.icon, "check");
  assert.deepEqual(restored.actions, []);
});

test("launcher markup has only the one-click import controls", () => {
  const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
  for (const id of ["import-sources", "import-empty", "import-status", "import-hint-open", "import-hint-dismiss"])
    assert.ok(html.includes(`id="${id}"`), id);
  for (const id of ["import-preview", "import-groups", "import-unchanged", "import-backups", "import-apply", "import-undo-dialog", "import-hint-choose"])
    assert.ok(!html.includes(`id="${id}"`), id);
  assert.ok(html.includes("Mods → Settings → Import"));
});

test("style.css braces are balanced", () => {
  const css = readFileSync(new URL("../style.css", import.meta.url), "utf8");
  let depth = 0;
  for (const char of css.replace(/\/\*[\s\S]*?\*\//g, "")) {
    if (char === "{") depth += 1;
    if (char === "}") depth -= 1;
    assert.ok(depth >= 0, "closing brace without an opening brace");
  }
  assert.equal(depth, 0);
});
