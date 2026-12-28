# Keep NT36536 in active scan mode after finger-up (Magisk module)

## Symptom

When playing rhythm games, the first tap after a short finger-up pause feels
slower than taps made while the finger was continuously down.

## Root cause found in firmware

The Novatek NT36536 firmware has a **post-touch active-scan timeout**:

* At DLM `0x114E78` there is a 16-bit parameter (little-endian, loaded as a
  signed halfword). Stock value: `0x0078` = **120**.
* The firmware keeps the touch IC in its **active/touch scan mode** for this
  many ~120 Hz frames after the last finger is lifted, then switches to its
  low-power **idle scan mode** (where the first-touch detection takes longer).
* 120 frames at 120 Hz = **1.0 s**. With the value changed to `6000`, the IC
  stayed in active scan mode for >12 s after release; with `0x7FFF` it stays
  active for ~273 s at 120 Hz (~227 s at 144 Hz).

### Evidence

* DLM snapshot capture around press/release: idle-task counters (`0x115D1A`,
  `0x115D6A`, `0x119814`, which increment at ~120 Hz while idle) stay frozen
  during a touch and for ~1 s after release, then resume. Their threshold is
  read from the config struct pointer at `0x11602C -> 0x114E78`.
* MMIO polling (`0x1FB200..0x1FB27F`, `0x1FB300..0x1FB37F`) shows two distinct
  signatures:
  * idle: `0x1FB200/201/202/22D/25E` toggle, `0x1FB241/256` silent;
  * active touch: `0x1FB200/201/202/22D` silent, `0x1FB241` (~600/s) and
    `0x1FB256` (~220/s) toggle.
  After release with stock `0x114E78=120`, the idle signature returns after
  ~1 s. With `0x114E78=6000`, the **active-touch signature was still present
  14 s after release** while no finger was down.

## Fix

Poke DLM `0x114E78` to `0x7FFF` (32767, the largest positive signed 16-bit
value) via `/proc/NVTSPI`:

```sh
nvt poke 0x114e78 ff7f 0 1
```

`0x114E78` is read-only configuration in DLM; writing it through the NVTSPI
mailbox works and takes effect immediately. It is RAM, so it is reset on
touch IC re-init / reboot, hence the Magisk module re-applies it every 10 s.

### Magisk module

`magisk/nt36536_active_scan/` contains:

* `module.prop`
* `service.sh` – waits for `/proc/NVTSPI` + boot completion, then pokes
  `0x114E78 = 0x7FFF` every 10 s (log: `/data/local/tmp/nt36536_active_scan.log`).
* `nvt` – compiled helper from this repo (raw syscall, aarch64).

Install by copying the folder to `/data/adb/modules/nt36536_active_scan` as
root and rebooting.

Revert: remove the module folder and reboot, or immediately restore stock
behaviour with `nvt poke 0x114e78 7800 0 1`.

### Note on the 0x7FFF limit

Because the firmware loads the field as a signed halfword, the maximum
practical timeout is ~4.5 minutes without touching the screen. During gameplay
the timer is reset by every touch, so the IC stays in active mode throughout
a play session. After boot or a >4.5 min no-touch break the IC drops to idle
mode again; the first tap wakes it into the long active window.
