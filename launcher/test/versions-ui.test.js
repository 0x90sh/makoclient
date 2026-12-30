import assert from "node:assert/strict";
import test from "node:test";
import { lineLabel, versionLine, versionLines } from "../versions-ui.js";

const versions = [
  { id: "26.1.2", available: false },
  { id: "26.3", available: false },
  { id: "1.21.11", available: true, summary: "Modern SMP" },
  { id: "1.21.10", available: false },
  { id: "1.8.9", available: true, summary: "Legacy PvP" },
];

test("versions belong to a family", () => {
  assert.deepEqual(["1.8.9", "1.21", "26.3", "27"].map(versionLine), ["1.8", "1.21", "26", "27"]);
});

test("families are sorted from old to new", () => {
  const lines = versionLines(versions);
  assert.deepEqual([...lines.keys()], ["1.8", "1.21", "26"]);
  assert.equal(lines.get("26").length, 2);
  assert.equal(lines.get("1.21")[0].available, true);
});

test("a version the server keeps closed is not available", () => {
  const lines = versionLines(versions, ["1.21.11"]);
  assert.equal(lines.get("1.21")[0].available, false);
  assert.equal(lines.get("1.8")[0].available, true);
  assert.equal(versions[2].available, true, "the list itself stays as it is");
});

test("a family with one playable version is called like that version", () => {
  const label = (line, closed) => lineLabel(line, versionLines(versions, closed).get(line));
  assert.deepEqual(label("1.8"), { name: "1.8.9", summary: "Legacy PvP" });
  assert.deepEqual(label("1.21"), { name: "1.21.11", summary: "Modern SMP" });
  assert.deepEqual(label("1.21", ["1.21.11"]), { name: "1.21.x", summary: "2 versions" });
  assert.deepEqual(label("26"), { name: "26.x", summary: "2 versions" });
});
