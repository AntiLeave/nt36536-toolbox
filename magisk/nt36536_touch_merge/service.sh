#!/system/bin/sh
# Magisk late_start service: merge touchscreen + stylus evdev devices.
#
# The NT36536 touchscreen (event4) and active stylus (event6) are separate
# input devices. Android 16 delivers them as two independent MotionEvent
# streams with pointer id 0 each, which makes apps/games see "pointer stealing".
# touchmerge grabs both original devices and creates one uinput MT device
# (touchpanel_mt) carrying finger slots 0..9 and the stylus in slot 10 with
# MT_TOOL_PEN. Android then sees a single multi-touch stream: finger + stylus
# become distinct pointers in the same MotionEvent.
#
# The daemon exits if either grab fails; the loop restarts it. If the daemon
# is not running, the original event4/event6 devices are ungrabbed and normal
# single-device touch/pen behavior is restored automatically.

MODDIR=${0%/*}
BIN="$MODDIR/touchmerge"
LOG=/data/local/tmp/nt36536_touch_merge.log

chmod 755 "$BIN" 2>/dev/null

i=0
while [ ! -e /dev/input/event4 ] || [ ! -e /dev/input/event6 ] || [ ! -e /dev/uinput ]; do
    sleep 1
    i=$((i + 1))
    [ $i -ge 120 ] && exit 0
done

i=0
while [ "$(getprop sys.boot_completed)" != "1" ] && [ $i -lt 120 ]; do
    sleep 1
    i=$((i + 1))
done
sleep 1

while true; do
    "$BIN" >> "$LOG" 2>&1
    sleep 1
done