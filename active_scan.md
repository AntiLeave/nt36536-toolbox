# Delay the NT36536 post-touch scan slow-down (active scan timeout)

## Symptom

In rhythm games the first tap after a short finger-up pause has noticeably
higher latency than taps made while the finger is already down.

## Mechanism

The Novatek NT36536 firmware keeps the touch IC in its active/touch scan mode
for a timeout after the last finger is lifted, then drops to its idle scan
mode (where the first-touch detection is slower).

* The timeout is the signed 16-bit field at DLM `0x114E78` (little-endian),
  read by firmware helpers `0x1366E` and `0x137D0`.
* Stock value: `0x0078` = **120** frames (~120 Hz) = **~1 s** on a 120 Hz
  display.
* Evidence: with the stock value, the idle-task counters in DLM (`0x115D1A`,
  `0x115D6A`, `0x119814`, incrementing at ~120 Hz) stay frozen during touch
  and for ~1 s after release, then resume. With `0x114E78 = 600`, they stayed
  frozen for ~5 s after release. MMIO polling (`0x1FB200..0x1FB27F`,
  `0x1FB300..0x1FB37F`) shows the corresponding active-scan signature
  (`0x1FB241`, `0x1FB256` toggling; `0x1FB200/201/202/22D` silent) instead of
  the idle signature.

## Safe value: 1200 (~10 s)

Raise `0x114E78` to **1200** (`0x04B0`, bytes `b0 04` in little-endian):

```sh
nvt poke 0x114e78 b004 0 1
```

* 1200 frames at 120 Hz = **~10 s**; at 144 Hz = ~8.3 s.
* Every touch resets the firmware's idle timer, so in rhythm games the IC
  stays in active scan mode through normal play (touch gaps << 10 s).
* When the timeout expires normally, the IC goes to idle scan mode and touch
  still works (verified: 600 frames / 5 s expires cleanly and the next tap is
  detected normally).
* **Do not use 0x7FFF**: while it keeps active mode for ~273 s, after the
  timeout eventually expires the firmware stops detecting touch entirely
  (firmware idle counters keep running, `touch-00` IRQ count freezes, no
  checksum errors). Forcing a firmware reload recovers it. 1200 avoids this.

### Important page-pointer pitfall

`/proc/NVTSPI` memory accesses change the touch IC's page register. The
Novatek driver's IRQ path reads the event buffer (page `0x130900`) without
re-setting the page. If a read/write tool leaves the page elsewhere (e.g. on
`0x114E00`), the driver reads garbage and logs `i2c/spi packet checksum not
match` / `pen packet checksum not match`, and the system appears to have lost
touch.

* `nvt` now restores the event-buffer page (`ff 26 12`) after every
  `poke` / `dump` / `bufmon` / `chgmon`.
* Before poking at runtime, the module disables the touch IRQ
  (`echo 0 > /proc/touchpanel/irq_depth`), pokes, restores the page, then
  re-enables the IRQ (`echo 1 > ...`), so no IRQ read can race with the poke.
* Recovery if touch is unresponsive and `dmesg` shows checksum mismatch:
  `nvt /proc/NVTSPI w:ff2612`; or reload firmware with
  `echo 1 > /proc/touchpanel/tp_fw_update`.

## Magisk module

`magisk/nt36536_active_scan/` (v4.2):

* `module.prop`
* `FW_NT36536_HUAXING_FAE.img` – patched firmware with:
  * ILM first-frame DOWN patch (`0x1e5aa`/`0x1e5b4`: state 3 -> 1), see
    [first_frame_down.md](first_frame_down.md);
  * DLM `0x114E78 = 0x04b0` (1200, ~10 s active-scan timeout) baked in at DLM
    offset `0x14e78`;
  * DLM `0x114ABD = 01` (disable edge/grip hold filter) baked in at DLM offset
    `0x14abd`;
  * DLM `0x114E3B = 00` and `0x114E3C = 00` (config `+3`/`+4`): disable the two
    coordinate smoothing stages `0x1b2f4` and `0x1b48c`;
  * all region/header CRCs and file CheckSum updated.
* `service.sh` – waits for `/proc/NVTSPI`, `/proc/touchpanel/tp_fw_update` and
  boot completion, then bind-mounts the module FAE over
  `/odm/firmware/tp/24924/FW_NT36536_HUAXING_FAE.img` in the init mount
  namespace (SELinux label `u:object_r:vendor_configs_file:s0`) and triggers
  `echo 1 > /proc/touchpanel/tp_fw_update` once. The driver caches the image
  in `g_fw_buf`, so touch-IC resets and display off/on reload the patched
  firmware and baked DLM values automatically (no screen-wake poke loop in
  normal mode). Log: `/data/local/tmp/nt36536_active_scan.log`.
* `nvt` – helper built from this repo (`src/main.rs`), aarch64 static ELF.

Install: copy the folder to `/data/adb/modules/nt36536_active_scan` as root and
reboot. Fallback/rollback: create
`/data/adb/modules/nt36536_active_scan/disable_fw_patch` and reboot; the
service then skips the patched firmware and uses the old runtime DLM poke loop
(`0x114e78=b004`, `0x114abd=01` on boot and every screen wake) with stock
firmware. Removing the module and rebooting restores stock behavior.
