#!/bin/sh
# Starts DACOS from the card, in .dacos, where this file is. The lines in
# hook.sh call it when the player is turned on. It ends with 0 when nothing
# else is to be started, and with 1 when the stock player is.
#
# docs/start-from-card-plan.md says why it does what it does.
D=${0%/*}
CARD=${D%/.dacos}
# DACOS says this when the system is going down.
GOING_DOWN=10
# Ending sooner than this it did not work.
SOON=${DACOS_SOON:-15}
# How long the system is given to go down.
DOWN=${DACOS_DOWN:-60}

# Asked for in the power menu: the stock player, this one time.
if [ -e "$D/stock-once" ]; then
	rm -f "$D/stock-once" "$D/starting"
	sync
	exit 1
fi
[ -f "$D/dacos" ] || exit 1

# The player went down twice in a row, soon after DACOS was started and
# without being told to: the stock player, this one time.
if [ "$(cat "$D/starting" 2>/dev/null)" = 2 ]; then
	rm -f "$D/starting"
	sync
	exit 1
fi
if [ -e "$D/starting" ]; then echo 2 > "$D/starting"; else echo 1 > "$D/starting"; fi
sync
(sleep $((SOON * 2)); rm -f "$D/starting"; sync) &
WAIT=$!

# Since the player was turned on: its clock may be set meanwhile, by years.
seconds() {
	if [ -r /proc/uptime ]; then
		cut -d. -f1 /proc/uptime
	else
		date +%s
	fi
}

left=2
while [ $left -gt 0 ]; do
	left=$((left - 1))
	[ -f "$D/run.log" ] && mv -f "$D/run.log" "$D/run-before.log"
	began=$(seconds)
	"$D/dacos" run --alone --music "$CARD" > "$D/run.log" 2>&1
	code=$?
	lasted=$(($(seconds) - began))
	echo "start.sh: ended with $code after $lasted s" >> "$D/run.log"
	rm -f "$D/starting"
	sync
	if [ $code = $GOING_DOWN ]; then
		sleep $DOWN
		# It did not go down after all.
		break
	fi
	[ $lasted -lt $SOON ] && break
done
kill $WAIT 2>/dev/null
# However DACOS ended, the screen is on for what comes next.
FB=/sys/class/graphics/fb0/blank
LIGHT=/sys/class/backlight/backlight_pwm0/brightness
[ -w $FB ] && echo 0 > $FB
[ -w $LIGHT ] && echo 60 > $LIGHT
exit 1
