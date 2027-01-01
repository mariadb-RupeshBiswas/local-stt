#!/bin/sh
# Prints the CHANGELOG.md section for one version, for the GitHub release notes.
# Usage: sh dev/release-notes.sh 0.12.3 [CHANGELOG.md]
set -eu
version=$1
file=${2:-CHANGELOG.md}
# GitHub shows every line break of a release note, so wrapped lines are joined.
notes=$(awk -v head="## [$version]" '
  function flush() { if (held != "") print held; held = "" }
  index($0, head) == 1 { on = 1; next }
  on && /^## \[/ { exit }
  !on { next }
  /^$/ || /^[#|!]/ { flush(); print; next }
  /^ *[-*] / { flush(); held = $0; next }
  { sub(/^ +/, ""); held = (held == "" ? $0 : held " " $0) }
  END { flush() }
' "$file" | sed -e '/./,$!d')
if [ -z "$notes" ]; then
  echo "no CHANGELOG section for $version" >&2
  exit 1
fi
anchor=v$(echo "$version" | tr . -)
printf '%s\n\n---\n\n' "$notes"
printf '**Get it:** menu bar or tray icon > Check for Updates..., or run `uvx local-stt` if you are new.\n\n'
printf "**More:** [What's new](https://mariadb-rupeshbiswas.github.io/local-stt/whats-new.html#%s) in plain words, and the [full changelog](https://github.com/mariadb-RupeshBiswas/local-stt/blob/main/CHANGELOG.md).\n" "$anchor"
