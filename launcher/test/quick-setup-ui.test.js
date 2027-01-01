import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  DEFAULT_MODE,
  MODES,
  QUICK_SETUP_OTHER_VERSION,
  QUICK_SETUP_WAIT,
  canOfferQuickSetup,
  errorReport,
  modeLabel,
  quickSetupHint,
  resultDetails,
  resultLine,
  validMode,
} from "../quick-setup-ui.js";

const video = { render_distance: 6, fancy: false, smooth_lighting: 0 };
const run = (overrides = {}) => ({
  api: "vulkan",
  video,
  outcome: "ok",
  fps: 1500.4,
  held: false,
  ...overrides,
});
const report = (mode, overrides = {}) => ({
  mode,
  applied: true,
  choice: { api: "vulkan", video },
  runs: [run()],
  ...overrides,
});

test("Max performance is the first mode and the default", () => {
  assert.equal(DEFAULT_MODE, "max");
  assert.equal(MODES[0].id, DEFAULT_MODE);
  assert.deepEqual(
    MODES.map((mode) => mode.id),
    ["max", "balanced", "power_saver"],
  );
  assert.ok(MODES.every((mode) => mode.hint.length > 0 && !mode.hint.includes("\n")));
});

test("unknown saved modes fall back to the default", () => {
  assert.equal(validMode("balanced"), "balanced");
  assert.equal(validMode("power_saver"), "power_saver");
  assert.equal(validMode(undefined), "max");
  assert.equal(validMode("120"), "max");
  assert.equal(modeLabel("power_saver"), "Power saver");
  assert.equal(modeLabel("nope"), "Max performance");
});

test("the result is in plain words with the settings on a details line", () => {
  assert.equal(
    resultLine(report("max")),
    "Done. Your game now uses simple graphics for more speed, with no FPS limit. It reached about 1,500 FPS in the test.",
  );
  assert.equal(
    resultLine(report("power_saver", { runs: [run({ fps: 60, held: true })] })),
    "Done. Your game now uses simple graphics for more speed, with no FPS limit. Your screen held the test back, so the real speed is unknown.",
  );
  assert.equal(
    resultDetails(report("balanced")),
    "Balanced · Vulkan · render distance 6, Fast, smooth lighting off · no FPS limit, VSync off",
  );
});

test("the result line explains failures without a mode", () => {
  assert.match(resultLine(report("max", { choice: null })), /Nothing was changed/);
  assert.match(resultLine(report("max", { applied: false })), /could not be saved/);
  assert.equal(resultDetails(report("max", { applied: false })), "");
});

test("an error report carries no paths", () => {
  assert.equal(
    errorReport("cannot open C:\\Users\\Jan Novak\\a.json: denied"),
    "Mako optimize report\nError: cannot open <path>",
  );
});

test("the dialog has the three modes and no target FPS picker", () => {
  const html = readFileSync(new URL("../index.html", import.meta.url), "utf8");
  const app = readFileSync(new URL("../app.js", import.meta.url), "utf8");
  for (const mode of MODES)
    assert.ok(html.includes(`name="quick-setup-mode" value="${mode.id}"`));
  assert.ok(!/target fps/i.test(html));
  assert.ok(!app.includes("quick-setup-target"));
  assert.ok(!app.includes("target_fps"));
});

test("quick setup is offered only when signed in and the game files are present", () => {
  const ready = {
    clientAvailable: true,
    signedIn: true,
    devBuild: false,
    filesPresent: true,
    gameVersion: "1.8.9",
  };
  assert.equal(canOfferQuickSetup(ready), true);
  assert.equal(canOfferQuickSetup({ ...ready, signedIn: false }), false);
  assert.equal(canOfferQuickSetup({ ...ready, signedIn: false, devBuild: true }), true);
  assert.equal(canOfferQuickSetup({ ...ready, filesPresent: false }), false);
  assert.equal(canOfferQuickSetup({ ...ready, filesPresent: undefined }), false);
  assert.equal(canOfferQuickSetup({ ...ready, clientAvailable: false }), false);
  assert.match(QUICK_SETUP_WAIT, /Sign in/);
});

test("quick setup measures 1.8.9 and is not offered for another version", () => {
  const modern = {
    clientAvailable: true,
    signedIn: true,
    devBuild: false,
    filesPresent: true,
    gameVersion: "1.21.11",
  };
  assert.equal(canOfferQuickSetup(modern), false);
  assert.equal(canOfferQuickSetup({ ...modern, gameVersion: undefined }), false);
  assert.equal(quickSetupHint(false, "1.21.11"), QUICK_SETUP_OTHER_VERSION);
  assert.equal(quickSetupHint(false, "1.8.9"), QUICK_SETUP_WAIT);
  assert.equal(quickSetupHint(true, "1.8.9"), "");
});

test("the first-run offer waits for the same condition", () => {
  const app = readFileSync(new URL("../app.js", import.meta.url), "utf8");
  assert.ok(app.includes("if (!quickSetupReady() || quickSetupBlocked()) return;"));
  assert.ok(app.includes('$("#open-quick-setup").title'));
});
