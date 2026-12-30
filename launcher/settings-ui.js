import { fpsText } from "./quick-setup-ui.js";

export const SEGMENT_MAX = 4;

export function useSegmented(count) {
  return count >= 2 && count <= SEGMENT_MAX;
}

export function resolveSection(available, wanted) {
  return available.includes(wanted) ? wanted : (available[0] ?? null);
}

export function lastResultText(progress, apiNames) {
  if (progress?.state !== "finished" || !progress.choice) return "";
  const api = progress.choice.api;
  const name = apiNames[api] ?? api;
  const best = (progress.runs ?? [])
    .filter((run) => run.api === api && run.outcome === "ok")
    .reduce((best, run) => (run.fps > (best?.fps ?? 0) ? run : best), null);
  return best ? `${name} · ${fpsText(best)}` : name;
}
