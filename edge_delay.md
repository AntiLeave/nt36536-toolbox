# Edge tap latency (grip/edge hold filter)

## Symptom

Taps near the screen edge have an extra ~70 ms delay before the first
`ABS_MT_TRACKING_ID` / `BTN_TOUCH DOWN` reaches evdev.  Center taps are
reported immediately.  The delay is in the touch IC firmware, not in the
kernel driver.

## Mechanism

The touch pipeline in ILM runs `0x1cf90` to build the slot table at
`0x119454`, then calls `0x6dfc` (`0xae32` @ `0xb4c0`) for edge/zone
filtering:

* `0x6dfc` reads DLM byte `0x114abd`.  If it is non-zero, `0x6dfc`
  returns immediately.
* If `0x114abd == 0`, `0x6dfc` calls `0x6d96`, which calls:
  * `0x60fa` — computes edge-zone flags/counters from the slot coordinates;
  * `0x6578` — per-slot filter that can overwrite the slot state with `0`
    (`0x6ade` / `0x6cfc`).

For a new edge touch, `0x1cf90` writes `state=1/2` to the slot, but the
edge filter clears it back to `0` on each of the next ~8 frames.  Only
when the edge hold condition expires does the slot state stay at `2`, and
that is when the event buffer packet becomes visible.  For a center touch
none of those clearing paths run, so the slot goes `3 -> 1 -> 2`
immediately.

Diagnostic evidence (fast `nvt mon` of `0x119454`, ~1 ms/cycle):

* Before the workaround, edge taps showed `state=2` pulses followed by
  `state=0` every frame for ~8 frames, then a persistent `state=2`.
* After setting `0x114abd = 1`, edge taps went `state=3 -> state=1 ->
  state=2` in consecutive frames, exactly like center taps.
* `getevent -lt /dev/input/event4` confirmed normal touch down/move/up
  delivery at the edge and center.

ILM code cannot be patched over `/proc/NVTSPI` at runtime (writes to ILM
are ignored), whereas DLM bytes are writable.  `0x114abd` is therefore the
clean runtime switch.

## Fix

```sh
echo 0 > /proc/touchpanel/irq_depth
/data/local/tmp/nvt poke 0x114abd 01 0 1
echo 1 > /proc/touchpanel/irq_depth
```

The touch IC reloads its DLM configuration on display off/on. Module v4.2
bakes both values into the DLM image loaded by the patched firmware
(`0x114e78 = 0x04b0`, `0x114abd = 01`), so they survive firmware reloads and
screen off/on automatically. In stock-firmware fallback mode
(`disable_fw_patch`), `service.sh` applies the same two values at runtime on
boot and on every screen wake. Details are in
[first_frame_down.md](first_frame_down.md) and
[active_scan.md](active_scan.md).

Revert: create `disable_fw_patch` in the module directory, or remove the
module, then reboot; or reload stock firmware with
`echo 1 > /proc/touchpanel/tp_fw_update`.
