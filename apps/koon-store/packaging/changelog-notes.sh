#!/usr/bin/env bash
# Prints the body of the `## [VERSION]` section of CHANGELOG.md (without the
# heading). Exits non-zero when the section is missing or empty, so a release
# without a changelog entry fails.
#   packaging/changelog-notes.sh 0.1.0 > release-notes.md
set -euo pipefail

version="${1:?usage: changelog-notes.sh VERSION [CHANGELOG.md]}"
changelog="${2:-CHANGELOG.md}"

notes="$(awk -v heading="## [${version}]" '
  /^## \[/ {
    if (found) exit
    if (index($0, heading) == 1) { found = 1; next }
  }
  /^\[[^]]+\]: / { if (found) exit }
  found { print }
' "$changelog")"

if [ -z "$(printf '%s' "$notes" | tr -d '[:space:]')" ]; then
  echo "error: no CHANGELOG entry for version ${version} in ${changelog}" >&2
  exit 1
fi
printf '%s\n' "$notes"
