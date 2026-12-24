#!/bin/sh
# Starts DACOS from the card, in .dacos, where this file is. The lines in
# hook.sh call it when the player is turned on. It ends with 0 when nothing
# else is to be started, and with 1 when the stock player is.
#
# docs/start-from-card-plan.md says why it does what it does, and
# docs/update-plan.md what it does with a new version. In .dacos:
#
#   dacos         the version in use
#   dacos-before  the one before it
#   dacos-new     a newer one, whole and checked
#   install       the listener wants dacos-new; its number is in it
#   go-back       the listener wants dacos-before; the number of dacos
#   trial         dacos is new and has not shown yet that it works. Its
#                 number, and "tried" under it once it was started. DACOS
#                 removes this file when it has run well for a minute.
#   went-back     the number of a version that was taken back, and why
#
# The power may go between any two lines. The order is such that what is
# left then is carried on with at the next start.
D=${0%/*}
CARD=${D%/.dacos}
# DACOS says this when the system is going down.
GOING_DOWN=10
# And this when it has left `install` or `go-back` here.
CHANGE=11
# Ending sooner than this it did not work.
SOON=${DACOS_SOON:-15}
# How long the system is given to go down.
DOWN=${DACOS_DOWN:-60}
# Told 3, the system forgets what it has read of files that are not in use.
MEMORY=${DACOS_MEMORY:-/proc/sys/vm/drop_caches}

# Asked for in the power menu: the stock player, this one time.
if [ -e "$D/stock-once" ]; then
	rm -f "$D/stock-once" "$D/starting"
	sync
	exit 1
fi
# Back to the version before. Why: "failed" or "asked".
go_back() {
	if [ -f "$D/dacos-before" ]; then
		echo "$1 $2" > "$D/went-back"
		sync
		mv -f "$D/dacos-before" "$D/dacos"
		sync
	fi
	rm -f "$D/trial" "$D/go-back" "$D/starting"
	sync
}

# Does what `install` and `go-back` ask for.
change() {
	if [ -f "$D/install" ]; then
		want=$(cat "$D/install")
		if [ -f "$D/dacos-new" ]; then
			chmod 755 "$D/dacos-new" 2>/dev/null
			if [ -n "$want" ] && [ "$("$D/dacos-new" version 2>/dev/null | cut -d' ' -f2)" = "$want" ]; then
				echo "$want" > "$D/trial"
				sync
				[ -f "$D/dacos" ] && mv -f "$D/dacos" "$D/dacos-before"
				sync
				mv -f "$D/dacos-new" "$D/dacos"
				sync
			else
				# It does not even say what it is.
				echo "$want failed" > "$D/went-back"
				rm -f "$D/dacos-new"
			fi
		fi
		rm -f "$D/install" "$D/starting"
		sync
	fi
	[ -f "$D/go-back" ] && go_back "$(cat "$D/go-back")" asked
}

change
# It was started, and neither showed that it works nor was turned off by the
# listener: the player crashed, or hung until it was turned off by force.
if [ -f "$D/trial" ] && grep -q tried "$D/trial"; then
	go_back "$(head -n 1 "$D/trial")" failed
fi
[ -f "$D/dacos" ] || { [ -f "$D/dacos-before" ] && mv -f "$D/dacos-before" "$D/dacos"; }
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
	[ -f "$D/trial" ] && { echo tried >> "$D/trial"; sync; }
	# The system may still have a page of the program that it read wrong, and
	# would give the next one the same (docs/hardware.md, 2026-12-22).
	[ -w "$MEMORY" ] && echo 3 > "$MEMORY"
	began=$(seconds)
	"$D/dacos" run --alone --music "$CARD" > "$D/run.log" 2>&1
	code=$?
	lasted=$(($(seconds) - began))
	echo "start.sh: ended with $code after $lasted s" >> "$D/run.log"
	rm -f "$D/starting"
	sync
	if [ $code = $CHANGE ] && { [ -f "$D/install" ] || [ -f "$D/go-back" ]; }; then
		change
		left=2
		continue
	fi
	if [ $code = $GOING_DOWN ]; then
		# Turned off in the middle of its trial, it has another.
		if [ -f "$D/trial" ]; then
			head -n 1 "$D/trial" > "$D/trial.tmp" && mv -f "$D/trial.tmp" "$D/trial"
			sync
		fi
		sleep $DOWN
		# It did not go down after all.
		break
	fi
	if [ -f "$D/trial" ]; then
		go_back "$(head -n 1 "$D/trial")" failed
		left=2
		continue
	fi
	[ $lasted -lt $SOON ] && break
done
kill $WAIT 2>/dev/null
# DACOS stops the system's Bluetooth while it is off. If it crashed then, it
# is started again for the stock player, as the system itself does it.
RESTS=${DACOS_RESTS:-/tmp/dacos-bt-rests}
if [ -e "$RESTS" ]; then
	rm -f "$RESTS"
	(bt_suspend; bt_resume) > /dev/null 2>&1 &
fi
# If it crashed while it held the charging, the battery would never fill.
CHARGER=${DACOS_CHARGER:-/sys/class/power_supply/axp_battery/charger}
[ -w "$CHARGER" ] && echo 1 > "$CHARGER"
# However DACOS ended, the screen is on for what comes next.
FB=/sys/class/graphics/fb0/blank
LIGHT=/sys/class/backlight/backlight_pwm0/brightness
[ -w $FB ] && echo 0 > $FB
[ -w $LIGHT ] && echo 60 > $LIGHT
exit 1
