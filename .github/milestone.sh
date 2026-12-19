#!/bin/sh
# Stops a commit from raising the milestone, the first number of the version,
# which only the owner does (docs/versioning.md §5).
#
#   milestone.sh <last release> <next release> < commit messages since
#
# Fails if the next release has a higher first number and no commit asks for
# that release by name.
set -eu
last=$1
next=$2
[ "${next%%.*}" -gt "${last%%.*}" ] || exit 0
if grep -q -i "^Release-As: *$next *\$"; then
  echo "milestone $next, asked for by the owner"
  exit 0
fi
echo "::error::The next release would be $next, a new milestone, and nobody asked for one. A commit marked as breaking does this from 1.0 on. Do not merge the release pull request: commit a line \"Release-As: <the number wanted>\" first (docs/versioning.md §5)."
exit 1
