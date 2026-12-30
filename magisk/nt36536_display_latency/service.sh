#!/system/bin/sh
MODDIR=${0%/*}

# Wait for boot completion.
i=0
while [ "$(getprop sys.boot_completed)" != "1" ] && [ $i -lt 120 ]; do
    sleep 2
    i=$((i+1))
done

# Give VRR/Scene/GameManager a moment to settle after boot.
sleep 10

# Persist 144Hz. ColorOS/Scene may reset the refresh settings back to 120Hz
# during boot, which would bypass the 144Hz XML entry and add ~5ms.
settings put system peak_refresh_rate 144 2>/dev/null
settings put system min_refresh_rate 144 2>/dev/null
settings put system user_preferred_refresh_rate 144.0 2>/dev/null

# Also pin the active display mode to 144Hz through the SurfaceFlinger
# backdoor (mode id 6 = 144Hz on this panel).  Re-assert during the first
# minute after boot to survive late VRR/Scene mode changes; the last call
# keeps the override active until the next reboot.
n=0
while [ $n -lt 10 ]; do
    service call SurfaceFlinger 1035 i32 6 >/dev/null 2>&1
    sleep 5
    n=$((n+1))
done
