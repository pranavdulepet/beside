#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
output=${1:-site/docs}
mkdir -p "$output"
for source in docs/*.md SECURITY.md; do
  page=$(basename "$source" .md | tr '[:upper:]' '[:lower:]')
  title=$(sed -n '1s/^# //p' "$source")
  pandoc --from=gfm --to=html5 --standalone --template=scripts/site-guide.html \
    --lua-filter=scripts/site-guides.lua --metadata "pagetitle=$title" "$source" \
    --output "$output/$page.html"
done
