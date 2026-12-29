#!/system/bin/sh
# Magisk late_start service for NT36536:
#   1. keep active scan mode after finger-up (DLM 0x114E78 = 1200);
#   2. bypass the edge/grip tap-hold filter (DLM 0x114ABD = 1).
#
# Stock firmware keeps its active scan mode for DLM 0x114E78 (signed 16-bit,
# in ~120 Hz frames; stock 120 = ~1 s) after the last finger is lifted, then
# drops to idle scan mode. Raising this field to 1200 (~10 s at 120 Hz,
# ~8.3 s at 144 Hz) keeps short pauses between taps in active scan mode while
# still expiring normally. (0x7FFF breaks touch once the timeout finally
# expires, so keep the value moderate.)
#
# DLM 0x114ABD is checked at the top of 0x6DFC. When non-zero, firmware skips
# 0x6D96 (edge-zone tracking + 0x6578 slot hold/release logic), which otherwise
# clears a new edge touch's slot state for ~8 frames (~70 ms) before reporting
# it. Setting 0x114ABD = 1 makes edge taps report at the same latency as
# center taps.
#
# The touch IC reloads its config on display off/on, so re-apply both values
# on every screen wake. While poking, temporarily disable the touch IRQ so the
# driver cannot read the event buffer with the chip page register moved; the
# nvt helper restores the event-buffer page (0x130900) before returning.

MODDIR=${0%/*}
BIN="$MODDIR/nvt"
LOG=/data/local/tmp/nt36536_active_scan.log
BL=/sys/class/backlight/panel0-backlight/brightness
IRQ=/proc/touchpanel/irq_depth

log() { echo "$(date '+%m-%d %H:%M:%S') $*" >> "$LOG" 2>/dev/null; }

# Wait for the Novatek SPI proc node and Android boot completion.
i=0
while [ ! -e /proc/NVTSPI ] && [ $i -lt 120 ]; do
    sleep 1
    i=$((i + 1))
done
while [ "$(getprop sys.boot_completed)" != "1" ]; do
    sleep 1
done
sleep 2

apply() {
    [ -e /proc/NVTSPI ] || return
    if [ -w "$IRQ" ]; then
        echo 0 > "$IRQ" 2>/dev/null
    fi
    "$BIN" poke 0x114e78 b004 0 1 >/dev/null 2>&1
    "$BIN" poke 0x114abd 01 0 1 >/dev/null 2>&1
    if [ -w "$IRQ" ]; then
        echo 1 > "$IRQ" 2>/dev/null
    fi
    log "applied 0x114e78=1200 (10s) + 0x114abd=1 (edge filter off)"
}

last=0
while true; do
    br=$(cat "$BL" 2>/dev/null)
    case "$br" in
        ''|*[!0-9]*) br=0 ;;
    esac
    if [ "$br" -gt 0 ] 2>/dev/null; then cur=1; else cur=0; fi
    if [ "$cur" != "$last" ]; then
        if [ "$cur" = "1" ]; then
            apply
        fi
        last=$cur
    fi
    sleep 0.2
done
