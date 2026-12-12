#!/usr/bin/env bash
# Fails if any commit in the given range names the AI assistant in its message,
# author or committer. Rule: CLAUDE.md, "Commits".
# Usage: check_commit_messages.sh <rev-range>   (for example origin/dev..HEAD)
set -euo pipefail
range="${1:?usage: check_commit_messages.sh <rev-range>}"
pattern='claude|anthropic'
bad=0
while read -r sha; do
  if git log -1 --format='%an%n%ae%n%cn%n%ce%n%B' "$sha" | grep -qiE "$pattern"; then
    echo "::error::commit ${sha:0:7} mentions the assistant: $(git log -1 --format=%s "$sha")"
    bad=1
  fi
done < <(git rev-list "$range")
[ "$bad" -eq 0 ] && echo "commit messages clean ($(git rev-list --count "$range") checked)"
exit "$bad"
