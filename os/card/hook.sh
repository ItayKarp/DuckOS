# The lines that go into /usr/bin/hiby_player.sh of the stock system, after
# its first. See docs/start-from-card-plan.md.
#
# DACOS: with a card in that has .dacos/start.sh on it, that comes first.
# It ends with 0 when there is nothing left to do here. In every other case,
# and without the card, the stock player starts below as it always has.
CARD=/usr/data/mnt/sd_0
PART=/dev/mmcblk0p1
OURS=
if [ -b $PART ]; then
	n=0
	while ! grep -q " $CARD " /proc/mounts; do
		n=$((n+1))
		if [ $n -gt 20 ]; then
			mkdir -p $CARD
			mount -t vfat,exfat $PART $CARD && OURS=yes
			break
		fi
		sleep 0.1
	done
	if [ -f $CARD/.dacos/start.sh ]; then
		sh $CARD/.dacos/start.sh && exit 0
	fi
	[ -n "$OURS" ] && umount $CARD
fi
