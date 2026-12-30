#!/system/bin/sh
# Magisk late_start service for NT36536.
#
# Patched FAE firmware (FW_NT36536_HUAXING_FAE.img in this module) carries:
#   - ILM 0x1e5aa and 0x1e5b4: movi ...,3 -> movi ...,1, so a new touch
#     starts at state 1 (DOWN) instead of state 3 (candidate, skipped by the
#     report stage until the next scan frame);
#   - DLM 0x114abd = 1 (CPU address; DLM offset 0x14abd): bypass the
#     edge/grip tap-hold filter in 0x6dfc/0x6578;
#   - DLM 0x114e78 = 0x04b0 (1200, ~10 s at 120 Hz / ~8.3 s at 144 Hz):
#     keep active scan mode after finger-up instead of stock 0x0078 (~1 s);
#   - DLM 0x114e3b = 0 and 0x114e3c = 0 (config enable bytes +3/+4):
#     disable both adaptive moving-average (0x1b2f4) and exponential-IIR
#     (0x1b48c) coordinate smoothing stages. The sensitive/deadzone stage
#     (0x1bf18, config +2) stays enabled.
# All region/header CRCs and the file-level CheckSum are updated.
#
# On boot the stock DT-loaded firmware is replaced by this image through
# /proc/touchpanel/tp_fw_update. The FAE file is bind-mounted over the stock
# /odm file in the init mount namespace (with an SELinux label ueventd can
# read) so requests by the touch driver use the patched image. The driver
# caches the image in g_fw_buf, so later resets and screen off/on reload the
# patched firmware (including the two patched DLM bytes) automatically.
#
# To revert to stock firmware: create disable_fw_patch in this module directory
# and reboot. In that fallback mode the old runtime DLM poke loop is used.

MODDIR=${0%/*}
BIN="$MODDIR/nvt"
FW_PATCH="$MODDIR/FW_NT36536_HUAXING_FAE.img"

# Zip extraction may not preserve the executable bit; make sure the helper
# installed from a packaged module can be executed directly.
chmod 755 "$BIN" 2>/dev/null
FW_TARGET="/odm/firmware/tp/24924/FW_NT36536_HUAXING_FAE.img"
FW_LOAD="/proc/touchpanel/tp_fw_update"
LOG=/data/local/tmp/nt36536_active_scan.log
BL=/sys/class/backlight/panel0-backlight/brightness
IRQ=/proc/touchpanel/irq_depth

log() { echo "$(date '+%m-%d %H:%M:%S') $*" >> "$LOG" 2>/dev/null; }

# Wait for the Novatek SPI proc node, firmware-load node and Android boot.
i=0
while [ ! -e /proc/NVTSPI ] && [ $i -lt 120 ]; do
    sleep 1
    i=$((i + 1))
done
i=0
while [ ! -e "$FW_LOAD" ] && [ $i -lt 120 ]; do
    sleep 1
    i=$((i + 1))
done
while [ "$(getprop sys.boot_completed)" != "1" ]; do
    sleep 1
done
sleep 2

irq_depth() {
    sed -n 's/^depth:\([0-9][0-9]*\).*/\1/p' "$IRQ" 2>/dev/null
}

apply_dlm() {
    [ -e /proc/NVTSPI ] || return
    local d
    d=$(irq_depth)
    [ "$d" = "0" ] && echo 0 > "$IRQ" 2>/dev/null
    "$BIN" poke 0x114e78 b004 0 1 >/dev/null 2>&1
    "$BIN" poke 0x114abd 01 0 1 >/dev/null 2>&1
    [ "$d" = "0" ] && echo 1 > "$IRQ" 2>/dev/null
    log "applied 0x114e78=1200 (10s) + 0x114abd=1 (edge filter off)"
}

if [ -f "$MODDIR/disable_fw_patch" ]; then
    # Stock-firmware fallback: apply the DLM fixes at runtime after boot and
    # after every screen off->on transition (the IC reloads stock DLM on reset).
    log "fw patch disabled by disable_fw_patch; using stock firmware + runtime DLM pokes"
    apply_dlm
    last=0
    while true; do
        br=$(cat "$BL" 2>/dev/null)
        case "$br" in
            ''|*[!0-9]*) br=0 ;;
        esac
        if [ "$br" -gt 0 ] 2>/dev/null; then cur=1; else cur=0; fi
        if [ "$cur" != "$last" ]; then
            if [ "$cur" = "1" ]; then
                apply_dlm
            fi
            last=$cur
        fi
        sleep 0.2
    done
fi

# Normal patched-firmware mode: mount patched FAE and load it once.
if [ ! -f "$FW_PATCH" ] || [ ! -e "$FW_LOAD" ]; then
    log "patched fw or tp_fw_update missing; skip firmware load"
    exit 0
fi

chmod 644 "$FW_PATCH" 2>/dev/null
chcon u:object_r:vendor_configs_file:s0 "$FW_PATCH" 2>/dev/null
if [ -x /system/bin/nsenter ]; then
    /system/bin/nsenter -t 1 -m -- mount -o bind "$FW_PATCH" "$FW_TARGET" 2>/dev/null
else
    mount -o bind "$FW_PATCH" "$FW_TARGET" 2>/dev/null
fi

want=$(md5sum "$FW_PATCH" 2>/dev/null | cut -d' ' -f1)
got=$(md5sum "$FW_TARGET" 2>/dev/null | cut -d' ' -f1)
if [ -z "$want" ] || [ "$want" != "$got" ]; then
    log "bind mount verification failed ($want != $got); using stock firmware"
    exit 0
fi

log "mounted patched FAE over $FW_TARGET; loading firmware"
echo 1 > "$FW_LOAD" 2>/dev/null
log "firmware load finished (0x114abd=1, 0x114e78=1200, smoothing disabled in DLM)"
