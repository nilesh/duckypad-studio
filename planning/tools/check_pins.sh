#!/usr/bin/env bash
# Fails if any external workspace dependency is not pinned with "=x.y.z" (DPS-001).
set -euo pipefail
cd "$(dirname "$0")/../.."
bad=$(awk '/^\[workspace.dependencies\]/{f=1;next} /^\[/{f=0} f && /=/ && !/path *=/ && !/^#/' Cargo.toml | grep -v '"=' || true)
if [ -n "$bad" ]; then echo "Unpinned dependencies:"; echo "$bad"; exit 1; fi
for m in crates/*/Cargo.toml; do
  # Only dependency sections; [package], [features] and [lints] have their own keys.
  deps=$(awk '/^\[/{f=($0 ~ /dependencies/)} f && !/^\[/' "$m")
  if echo "$deps" | grep -E '^[a-zA-Z0-9_-]+ *= *("|\{ *version)' ; then
    echo "Crate-level dependency not from the workspace in $m"; exit 1
  fi
done
echo "all dependencies pinned"
