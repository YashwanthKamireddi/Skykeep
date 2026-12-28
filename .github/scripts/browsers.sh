#!/usr/bin/env bash
# Playwright's browsers and the system libraries they need: browsers.sh [--only-shell] chromium [webkit]
# The libraries come through apt.sh first, which gives up on a crawling mirror; Playwright, which
# would wait for it, then finds them installed.
set -euo pipefail
here=$(dirname "$0")
names=(); for a in "$@"; do [[ $a == -* ]] || names+=("$a"); done
"$here/apt.sh"
mapfile -t missing < <(npx playwright install-deps --dry-run "${names[@]}" | grep -oP '^  \K\S+' || true)
if [ ${#missing[@]} -gt 0 ]; then "$here/apt.sh" "${missing[@]}"; fi
npx playwright install --with-deps "$@"
