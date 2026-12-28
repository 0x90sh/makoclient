import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import {
  DEFAULT_MODE,
  MODES,
  QUICK_SETUP_OTHER_VERSION,
  QUICK_SETUP_WAIT,
  canOfferQuickSetup,
  describeCap,
  modeLabel,
  quickSetupHint,
  resultLine,
  validMode,
} from "../quick-setup-ui.js";

const video = { render_distance: 6, fancy: false, smooth_lighting: 0 };
const report = (mode, cap, overrides = {}) => ({
  mode,
  applied: true,
  choice: { api: "vulkan", video, cap },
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

test("the result line names the mode and the frame rate cap", () => {
  assert.equal(
    resultLine(report("max", { kind: "uncapped" })),
    "Max performance: Vulkan, render distance 6, Fast, smooth lighting off. No frame rate limit, VSync off.",
  );
  assert.equal(
    resultLine(report("power_saver", { kind: "limit", fps: 60 })),
    "Power saver: Vulkan, render distance 6, Fast, smooth lighting off. Frame rate capped at 60 FPS.",
  );
  assert.equal(
    resultLine(report("balanced", { kind: "keep" })),
    "Balanced: Vulkan, render distance 6, Fast, smooth lighting off.",
  );
  assert.equal(describeCap(undefined), "");
});

test("the result line explains failures without a mode", () => {
  assert.match(resultLine(report("max", null, { choice: null })), /Nothing was changed/);
  assert.match(
    resultLine(report("max", { kind: "keep" }, { applied: false })),
    /could not be saved/,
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
