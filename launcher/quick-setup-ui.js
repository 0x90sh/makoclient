export const API_NAMES = { dx12: "DirectX 12", vulkan: "Vulkan", gl: "OpenGL" };

export const MODES = [
  {
    id: "max",
    label: "Max performance",
    hint: "The highest FPS. Simple graphics that still play well.",
  },
  {
    id: "balanced",
    label: "Balanced",
    hint: "The best-looking graphics that stay smooth on your screen.",
  },
  {
    id: "power_saver",
    label: "Power saver",
    hint: "The simplest graphics, for weak PCs and laptops. No FPS limit.",
  },
];

export const DEFAULT_MODE = "max";

// Quick setup measures this version; its video settings do nothing in another one.
export const QUICK_SETUP_VERSION = "1.8.9";
export const QUICK_SETUP_WAIT = "Sign in and let the game files download first.";
export const QUICK_SETUP_OTHER_VERSION = "Only for Minecraft 1.8.9. Choose it on Play.";

export function canOfferQuickSetup({
  clientAvailable,
  signedIn,
  devBuild,
  filesPresent,
  gameVersion,
}) {
  return Boolean(
    clientAvailable &&
      (signedIn || devBuild) &&
      filesPresent &&
      gameVersion === QUICK_SETUP_VERSION,
  );
}

export function quickSetupHint(ready, gameVersion) {
  if (gameVersion !== QUICK_SETUP_VERSION) return QUICK_SETUP_OTHER_VERSION;
  return ready ? "" : QUICK_SETUP_WAIT;
}

export function modeLabel(id) {
  return (MODES.find((mode) => mode.id === id) ?? MODES[0]).label;
}

export function validMode(id) {
  return MODES.some((mode) => mode.id === id) ? id : DEFAULT_MODE;
}

export function describeVideo(video) {
  const parts = [
    `render distance ${video.render_distance}`,
    video.fancy ? "Fancy" : "Fast",
  ];
  parts.push(
    ["smooth lighting off", "smooth lighting min", "smooth lighting max"][
      video.smooth_lighting
    ] ?? "",
  );
  return parts.filter(Boolean).join(", ");
}

function looks(video) {
  if (!video.fancy) return "simple graphics for more speed";
  if (video.render_distance >= 16) return "the best-looking graphics";
  if (video.render_distance >= 12) return "normal graphics";
  return "slightly simpler graphics";
}

export function fpsText(run) {
  const fps = `${Math.round(run.fps).toLocaleString("en-US")} FPS`;
  return run.held ? `${fps} (screen limit)` : fps;
}

export function resultLine(report) {
  const choice = report.choice;
  if (!choice) return "The test did not work on this PC. Nothing was changed.";
  if (!report.applied)
    return "The settings could not be saved. Nothing was changed.";
  const line = `Done. Your game now uses ${looks(choice.video)}, with no FPS limit.`;
  const run = (report.runs ?? []).find(
    (run) =>
      run.api === choice.api &&
      run.video.render_distance === choice.video.render_distance &&
      run.video.fancy === choice.video.fancy &&
      run.video.smooth_lighting === choice.video.smooth_lighting,
  );
  if (run?.held)
    return `${line} Your screen held the test back, so the real speed is unknown.`;
  if (run?.outcome === "ok")
    return `${line} It reached about ${Math.round(run.fps).toLocaleString("en-US")} FPS in the test.`;
  return line;
}

export function resultDetails(report) {
  const choice = report.choice;
  if (!choice || !report.applied) return "";
  const api = API_NAMES[choice.api] ?? choice.api;
  return `${modeLabel(report.mode)} · ${api} · ${describeVideo(choice.video)} · no FPS limit, VSync off`;
}

export function errorReport(message) {
  const text = String(message)
    .split("\n")
    .map((line) => line.replace(/\S*[\\/].*$/, "<path>"))
    .join(" ")
    .slice(0, 300);
  return `Mako optimize report\nError: ${text}`;
}
