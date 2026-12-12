#!/usr/bin/env bash
# Publishes the planning files to GitHub: labels, milestones, story issues and
# wiki pages. Safe to re-run: existing labels, milestones and issues are skipped.
#
# Needs: gh (logged in with write access to nilesh/duckypad-studio), git.
# Usage: planning/publish.sh [--dry-run]
set -euo pipefail
REPO="nilesh/duckypad-studio"
DRY=0; [ "${1:-}" = "--dry-run" ] && DRY=1
cd "$(dirname "$0")/.."            # repo root
run() { if [ $DRY = 1 ]; then echo "+ $*"; else "$@"; fi; }

python3 planning/tools/gen_stories.py >/dev/null
python3 planning/tools/gen_wiki.py >/dev/null

echo "== labels"
existing_labels=$(gh label list -R "$REPO" --limit 200 --json name -q '.[].name' || true)
label() { grep -qx "$1" <<<"$existing_labels" || run gh label create "$1" -R "$REPO" --color "$2" --description "$3"; }
label story 0A5FD6 "User story"
label needs-hardware D93F0B "Needs a run on Nilesh's Mac with the duckyPad"
label draft CCCCCC "Story not yet Ready"
for e in E0 E1 E2 E3 E4 E5 E6 E7 E8 E9 E10 E11 E12; do label "epic:$e" 5319E7 "Epic $e"; done

echo "== milestones"
existing_ms=$(gh api "repos/$REPO/milestones?state=all&per_page=100" -q '.[].title' || true)
for m in 0.1.0-beta.1 0.2.0-beta.1 0.3.0-beta.1 1.0.0 1.1.0 1.2.0; do
  grep -qx "v$m" <<<"$existing_ms" || run gh api "repos/$REPO/milestones" -f title="v$m" >/dev/null
done

echo "== issues"
map=planning/issue-map.tsv; touch "$map"
existing_issues=$(gh issue list -R "$REPO" --state all --limit 500 --json number,title -q '.[] | "\(.number)\t\(.title)"' || true)
for f in planning/issues/DPS-*.md; do
  head=$(head -1 "$f" | sed 's/^# //; s/ (`needs-hardware`)//')
  id=${head%%:*}
  num=$(awk -F'\t' -v id="$id" 'index($2, id": ")==1 {print $1}' <<<"$existing_issues" | head -1)
  if [ -n "$num" ]; then echo "$id exists as #$num"; grep -q "^$id	" "$map" || printf '%s\t%s\n' "$id" "$num" >> "$map"; continue; fi
  epic=$(grep -m1 '^| Epic / Initiative' "$f" | sed -E 's/.*\[(E[0-9]+) .*/\1/')
  rel=$(grep -m1 '^| Target release' "$f" | sed -E 's/\| Target release \| (.*) \|/\1/')
  labels="story,epic:$epic"
  grep -q 'needs-hardware' <(head -1 "$f") && labels="$labels,needs-hardware"
  grep -q '^| Status | Draft' "$f" && labels="$labels,draft"
  if [ $DRY = 1 ]; then echo "+ issue $head [$labels] v$rel"; continue; fi
  url=$(gh issue create -R "$REPO" --title "$head" --body-file "$f" --label "$labels" --milestone "v$rel")
  printf '%s\t%s\n' "$id" "${url##*/}" >> "$map"
  echo "$id -> $url"
done

echo "== wiki"
tmp=$(mktemp -d)
if ! git clone -q "https://github.com/$REPO.wiki.git" "$tmp/wiki" 2>/dev/null; then
  echo "Wiki repository not found. Create the first wiki page in the GitHub web UI, then re-run."; exit 1
fi
cp planning/wiki/*.md "$tmp/wiki/"
cp DECISIONS.md "$tmp/wiki/Decisions.md"
[ -f planning/design-document.md ] && cp planning/design-document.md "$tmp/wiki/Design-Document.md"
[ -f planning/development-plan.md ] && cp planning/development-plan.md "$tmp/wiki/Development-Plan.md"
# Link story IDs on epic pages to their issues.
while IFS=$'\t' read -r id num; do
  sed -i.bak "s#^| $id |#| [$id](https://github.com/$REPO/issues/$num) |#" "$tmp"/wiki/E*.md
done < "$map"
rm -f "$tmp"/wiki/*.bak
# Commit as the GitHub no-reply address: GitHub refuses pushes that would
# publish a private email.
noreply=$(gh api user -q '"\(.id)+\(.login)@users.noreply.github.com"')
( cd "$tmp/wiki" && git add -A && { git diff --cached --quiet || run git -c user.name="$(gh api user -q .login)" -c user.email="$noreply" commit -qm "Update design, epic and process pages"; } && run git push -q )
echo "done"
