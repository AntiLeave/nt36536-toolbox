#!/system/bin/sh
# Magisk late_start service: keep the NT36536 touch controller in active scan mode.
#
# Firmware keeps a 16-bit timeout at DLM 0x114E78 (signed halfword, in ~120 Hz
# frames). After a touch ends the IC stays in active scan mode for that many
# frames before dropping to the low-power idle scan mode. Stock value is 120
# (~1 s on a 120 Hz display). Setting it to 0x7FFF (~273 s at 120 Hz, the max
# positive signed 16-bit value) practically removes the slow-down between taps.
#
# RAM is reset when the touch IC is re-initialised (e.g. after reboot/resume),
# so re-assert the value periodically. Remove this module directory (or reboot)
# to revert to stock behaviour.

MODDIR=${0%/*}
BIN="$MODDIR/nvt"
LOG=/data/local/tmp/nt36536_active_scan.log

# Wait for the Novatek SPI proc node and Android boot completion.
i=0
while [ ! -e /proc/NVTSPI ] && [ $i -lt 120 ]; do
    sleep 1
    i=$((i + 1))
done
while [ "$(getprop sys.boot_completed)" != "1" ]; do
    sleep 1
done
sleep 3

echo "nt36536_active_scan: started $(date)" >> "$LOG" 2>/dev/null

while true; do
    if [ -e /proc/NVTSPI ]; then
        "$BIN" poke 0x114e78 ff7f 0 1 >/dev/null 2>&1
    fi
    sleep 10
done
