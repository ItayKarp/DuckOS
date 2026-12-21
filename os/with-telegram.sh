#!/bin/sh
# Runs a command with the ID that Telegram knows DACOS by, for a build that
# has Telegram in it:
#
#   os/with-telegram.sh os/build-mips.sh
#   os/with-telegram.sh cargo run -p dacos-sim -- --telegram data/telegram-card
#
# The ID (TELEGRAM_API_ID and TELEGRAM_API_HASH) is in a file outside the
# repository and never goes into it. Without it everything builds as well,
# only without Telegram.
set -eu
FILE="${DACOS_TELEGRAM:-$HOME/.config/dacos/telegram.env}"
if [ ! -r "$FILE" ]; then
  echo "no file with the ID: $FILE" >&2
  exit 1
fi
set -a
. "$FILE"
set +a
exec "$@"
