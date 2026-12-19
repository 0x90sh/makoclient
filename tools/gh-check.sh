#!/usr/bin/env bash
# Lint and test the current branch on GitHub's machines (free for this public repo)
# instead of building on the laptop or the Proxmox container.
#
#   tools/gh-check.sh [-p "crate other-crate"] [-f "test(/name/)"] [--no-clippy] [--no-tests]
#
# The branch must be pushed first. Waits for the run and prints the failed steps' log tail.
# Exit code: 0 when the run passed.
set -euo pipefail

packages=""
filter=""
clippy=true
tests=true
while [ $# -gt 0 ]; do
  case "$1" in
    -p) packages="$2"; shift 2 ;;
    -f) filter="$2"; shift 2 ;;
    --no-clippy) clippy=false; shift ;;
    --no-tests) tests=false; shift ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

branch="$(git rev-parse --abbrev-ref HEAD)"
head="$(git rev-parse HEAD)"
if [ "$(git rev-parse "origin/$branch" 2>/dev/null)" != "$head" ]; then
  echo "push $branch first (origin/$branch is not at HEAD)" >&2
  exit 2
fi

started="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
gh workflow run agent-check.yml --ref "$branch" \
  -f packages="$packages" -f filter="$filter" -f clippy="$clippy" -f tests="$tests"

run=""
for _ in $(seq 1 30); do
  run="$(gh run list --workflow agent-check.yml --branch "$branch" --event workflow_dispatch \
    --json databaseId,createdAt,headSha -q ".[] | select(.createdAt >= \"$started\" and .headSha == \"$head\") | .databaseId" | head -n1)"
  [ -n "$run" ] && break
  sleep 2
done
[ -n "$run" ] || { echo "run did not start" >&2; exit 1; }
echo "run: $(gh run view "$run" --json url -q .url)"

# Poll the run's own result; network drops on the laptop must not end or fail the wait.
status=""
for _ in $(seq 1 360); do
  status="$(gh run view "$run" --json status,conclusion -q '.status + " " + .conclusion' 2>/dev/null || true)"
  case "$status" in completed*) break ;; esac
  sleep 15
done
case "$status" in
  "completed success") echo "passed" ;;
  completed*)
    gh run view "$run" --log-failed 2>/dev/null | tail -n 80 || true
    echo "failed (${status#completed })"
    exit 1 ;;
  *) echo "still running after 90 min: $status" >&2; exit 1 ;;
esac
