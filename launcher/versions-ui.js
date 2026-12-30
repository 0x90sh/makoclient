/// The family a version belongs to: "1.21.11" is in "1.21", "26.1.2" is in "26".
export function versionLine(id) {
  const [major, minor] = id.split(".");
  return major === "1" ? `1.${minor}` : major;
}

/// The versions by family, oldest first. A version our server keeps closed counts as not available.
export function versionLines(versions, closed = []) {
  const lines = new Map();
  for (const version of versions) {
    const line = versionLine(version.id);
    if (!lines.has(line)) lines.set(line, []);
    const available = version.available && !closed.includes(version.id);
    lines.get(line).push({ ...version, available });
  }
  const key = (line) => line.split(".").map(Number);
  const older = ([a], [b]) => {
    const [x, y] = [key(a), key(b)];
    return x[0] - y[0] || (x[1] ?? 0) - (y[1] ?? 0);
  };
  return new Map([...lines].sort(older));
}

/// What a card says. A family with one version, or with one that can be played, is called like that version.
export function lineLabel(line, versions) {
  const playable = versions.filter((version) => version.available);
  const [only] = playable.length === 1 ? playable : versions;
  if (playable.length === 1 || versions.length === 1)
    return { name: only.id, summary: only.summary };
  return { name: `${line}.x`, summary: `${versions.length} versions` };
}
