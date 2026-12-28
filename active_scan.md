# Delay the NT36536 post-touch scan slow-down (active scan timeout)

## Symptom

In rhythm games the first tap after a short finger-up pause has noticeably
higher latency than taps made while the finger is already down.

## Mechanism

The Novatek NT36536 firmware keeps the touch IC in its active/touch scan mode
for a timeout after the last finger is lifted, then drops to its idle scan
mode (where the first-touch detection is slower).

* The timeout is the signed 16-bit field at DLM `0x114E78` (little-endian),
  read by firmware helper `0x1366E` and compared against the elapsed-time
  counter around `0x1A19E` / `0x1A23A`.
* Stock value: `0x0078` = **120** frames (~120 Hz) = **~1 s** on a 120 Hz
  display.
* Evidence: with the stock value, the idle-task counters in DLM (`0x115D1A`,
  `0x115D6A`, `0x119814`, incrementing at ~120 Hz) stay frozen during touch
  and for ~1 s after release, then resume. With `0x114E78 = 6000`, they stayed
  frozen for >12 s after release. MMIO polling (`0x1FB200..0x1FB27F`,
  `0x1FB300..0x1FB37F`) shows the corresponding active-scan signature
  (`0x1FB241`, `0x1FB256` toggling; `0x1FB200/201/202/22D` silent) instead of
  the idle signature.

## Fix

Raise `0x114E78` to `0x7FFF` (32767, largest positive signed 16-bit value,
~273 s at 120 Hz / ~227 s at 144 Hz):

```sh
nvt poke 0x114e78 ff7f 0 1
```

Every touch resets the firmware's idle timer, so during a play session the IC
stays in active scan mode continuously. After boot, or after >~4.5 min without
touching the screen, the IC falls back to idle mode; the next tap wakes it into
another long active window.

### Important page-pointer pitfall

`/proc/NVTSPI` memory accesses change the touch IC's page register. The
Novatek driver's IRQ path reads the event buffer (page `0x130900`) without
re-setting the page. If a read/write tool leaves the page elsewhere (e.g. on
`0x114E00`), the driver reads garbage and logs `i2c/spi packet checksum not
match` / `pen packet checksum not match`, and the system appears to have lost
touch. Reboots may not fix it if a boot script pokes again.

* `nvt` now restores the event-buffer page (`ff 26 12`) after every
  `poke` / `dump` / `bufmon` / `chgmon`.
* Before poking at runtime, the module disables the touch IRQ
  (`echo 0 > /proc/touchpanel/irq_depth`), pokes, restores the page, then
  re-enables the IRQ (`echo 1 > ...`), so no IRQ read can race with the poke.
* Recovery if touch is unresponsive and `dmesg` shows checksum mismatch:
  restore the page with `nvt /proc/NVTSPI w:ff2612`, or reload firmware with
  `echo 1 > /proc/touchpanel/tp_fw_update`.

## Magisk module

`magisk/nt36536_active_scan/`:

* `module.prop`
* `service.sh` – waits for `/proc/NVTSPI` + boot completion, watches the panel
  backlight (`/sys/class/backlight/panel0-backlight/brightness`) and applies
  `0x114E78 = 0x7FFF` (IRQ-gated, page restored) on boot and on every screen
  wake. The touch IC reloads its DLM config on display off/on, so the value
  has to be re-applied on wake. Log: `/data/local/tmp/nt36536_active_scan.log`.
* `nvt` – helper built from this repo (`src/main.rs`), aarch64 static ELF.

Install: copy the folder to `/data/adb/modules/nt36536_active_scan` as root and
reboot. Revert: remove the module and reboot (`echo 1 > /proc/touchpanel/tp_fw_update`
reloads stock firmware immediately).
