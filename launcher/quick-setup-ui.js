export const API_NAMES = { dx12: "DirectX 12", vulkan: "Vulkan", gl: "OpenGL" };

export const MODES = [
  {
    id: "max",
    label: "Max performance",
    hint: "The highest FPS. Picks the fastest graphics API and the lightest video settings.",
  },
  {
    id: "balanced",
    label: "Balanced",
    hint: "The best-looking settings that stay smooth on your monitor.",
  },
  {
    id: "power_saver",
    label: "Power saver",
    hint: "Caps FPS at your monitor refresh rate and uses light settings. Less heat and battery use.",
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

export function describeCap(cap) {
  if (cap?.kind === "limit") return `Frame rate capped at ${cap.fps} FPS.`;
  if (cap?.kind === "uncapped") return "No frame rate limit, VSync off.";
  return "";
}

export function resultLine(report) {
  const choice = report.choice;
  if (!choice) return "No graphics API worked on this PC. Nothing was changed.";
  if (!report.applied)
    return "The settings could not be saved. Nothing was changed.";
  const api = API_NAMES[choice.api] ?? choice.api;
  const settings = `${modeLabel(report.mode)}: ${api}, ${describeVideo(choice.video)}.`;
  return [settings, describeCap(choice.cap)].filter(Boolean).join(" ");
}
