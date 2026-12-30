# nt36536-toolbox

Small `no_std` Rust helper for poking the **Novatek NT36536** touch controller used in the OnePlus Pad 2 Pro / OPPO Pad 4 Pro (OPD2413 / OPD2409, codename `erhai`).

Built for Android arm64 (`aarch64-linux-android`) with only raw syscalls and `rust-lld`, so no NDK / bionic is required. The output is a ~6 KB static ELF.

## Build

```powershell
rustup target add aarch64-linux-android
cargo build --release --target aarch64-linux-android
adb -s <serial> push target/aarch64-linux-android/release/nvt /data/local/tmp/nvt
adb -s <serial> shell chmod 755 /data/local/tmp/nvt
```

To build the helper and package every Magisk module under `magisk/`:

```powershell
pwsh -NoProfile -File .\build.ps1
```

Outputs are written to `dist/`:

- `nt36536_active_scan-v4.2.zip` — module files with the freshly built `nvt`
  binary injected;
- `nt36536_display_latency-v1.1.zip` — overlay module files;
- `SHA256SUMS.txt`.

GitHub Actions runs the same `build.ps1`:

- `.github/workflows/debug.yaml` builds and uploads the module zips on every
  push / pull request;
- `.github/workflows/release.yaml` builds and attaches the zips and checksums
  to a GitHub Release when a `v*` tag is pushed (or manually dispatched).

## Why

`oplus_bsp_tp_novatek_common.ko` creates `/proc/NVTSPI` and `/proc/NVTModeSet` via `nvt_flash_proc_init()`.

* `/proc/NVTSPI` is the **no-flash SPI mailbox** used by this board (`nvt_noflash_read`).
* `/proc/NVTModeSet` is the I2C/flash variant (`nvt_flash_read`); on this SPI-only board its I2C client pointer is NULL and calling `read()` on it **panics the kernel**. Do not use it.

The proc `read()` treats the user buffer as a request packet:

| byte | meaning |
|---|---|
| 0 | bit 7: `1` = SPI read (`CTP_SPI_READ`), `0` = SPI write (`CTP_SPI_WRITE`); bits 6..0: payload length bits 14..8 |
| 1 | payload length bits 7..0 |
| 2.. | payload (MOSI bytes for write; receive buffer for read) |

`cat` cannot set this header, which is why a helper is needed.

## Usage

```sh
# Raw transfers against /proc/NVTSPI
nvt /proc/NVTSPI w:507d s:20 q:50ff00     # SPI write [50 7d], sleep, SPI read [50 ff 00]
nvt /proc/NVTSPI w:ff2612 w:507f10 s:20 q:50ff00   # set page 0x130900, ext host cmd 0x7f 0x10 (pen scan on)

# Scan extended host commands 0x00..0x1f with arg 0, holding each for 300 ms
nvt scan ext 0x00 0x1f 0x00 300

# Read root/system pstore file (drops to uid 1000 after open setup)
nvt cat /sys/fs/pstore/console-ramoops-0 1000
```

Ops: `w:<hex>` SPI write, `q:<hex>` SPI read with explicit MOSI bytes, `r:<n>` SPI read with n zero bytes, `s:<ms>` sleep.

## NT36536 host-command notes (fw `0x2XN242CN1D`, PID `0x5F95`)

Host commands live in the event buffer at `0x130900`, offset `0x50`:

1. Set page: `w:ff 26 12`
2. Write host command at offset 0x50: `w:50 <cmd> [arg...]`
3. Wait ~20 ms, read back: `q:50 ff 00`
4. Status `0x00` = accepted, `0xFB` = invalid/rejected

Confirmed on device:

* `0x51` / `0x53` (power plug out/in), `0x7A/0x7B/0x7C 0x28` (edge limit), `0x7F <subcmd>` accepted.
* **`0x7D` / `0x7E` (game mode on/off) return `0xFB`** — the firmware rejects them.
* Stock raw test firmware (`FW_NT36536_HUAXING_TEST.bin`) also rejects `0x7D`.
* Extended `0x7F` sub-commands `0x00..0xFF` with argument `0` were scanned (plus `0x20` with arguments `1..4`). None changed the stationary report cadence from the idle 8.33 ms (120 Hz) to the moving cadence of 4.17 ms (240 Hz). `smooth=0xFF, sensitive=0xFF` was also tested: stationary touch still stays in the idle tick and only emits sparse frames.
* `nvt dump <addr> <size>` can read live SRAM/register space over the same mailbox (ILM at `0x0`, DLM at `0x100000`).
* Known extended commands seen in driver disassembly / logs: `0x07/0x08` water polling, `0x0C` jitter, `0x0D` smooth, `0x10..0x19` pen scan, `0x25` pen jitter.

Conclusion so far: the idle (≈ display refresh) ↔ moving (≈ 2× display refresh) cadence switch is firmware-internal and not exposed through any of the tested Oplus/Novatek host commands. Direct command probing is in [`tools/`](tools/) (`kdis.py` annotation disassembler, `parse_hold.py` evdev/report-rate analyzer).


## Scan-rate / IRQ findings (2026-12-28, 120 Hz display mode)

* `touch-00` (`/proc/interrupts`, msmgpio 162) is 0 Hz with no finger, and ~240 Hz continuously while a finger is down - both when the finger is held completely still (15 s test, 237-250 Hz per 0.2 s window) and when circling (240.7 Hz). It does not drop to 120 Hz while stationary.
* Sampling the IC event buffer (`0x130900`, first 6 bytes = finger-0 status/X/Y/width) every ~0.5 ms:
  * while circling, the tuple changes ~235 times/s (median interval 4.47 ms, 240 Hz grid);
  * while held still, the tuple stays constant (only rare 1-LSB noise updates), and the gaps between those noise updates are integer multiples of 4.17 ms (e.g. 12.3, 20.6, 29.2, 37.5, 50.2, 75.0, 95.7, 104.2, 170.7, 195.6, 200.1, 303.9, 425.0, 533.4 ms).
* `evdev` (`getevent -tt`) sees only ~6 SYN frames/s during a still hold: Linux input core suppresses repeated identical ABS values, so evdev frame cadence measures distinct data changes, not the IC scan/IRQ rate. The earlier "idle = 1x refresh, moving = 2x refresh" evdev observation is consistent with 240 Hz sampling where evdev only exposes every 2nd frame when stationary.
* 24 DLM bytes that change only during movement (e.g. `0x115ca6` 1->2, `0x1163c8` 1->2, `0x116578` 0->0x0F, `0x114b98/99` 6a64->5a5a, `0x114dfa` 2->1, `0x114e06` 5a->50, `0x1157b4` 87->82, plus `0x115c55`, `0x1163c9/3e9/40e/5c9/5d2/629/6c4/6e4/6f8/720/788/7ac/6c6/6c8`) were poked via `nvt chgmon ... <poke_addr> <poke_data> <us>` while holding still. None changed the stationary cadence (0-2 tuple changes per 250 ms; moving baseline is ~55-60).
* Helper additions: `nvt poke`, `nvt bufmon`, `nvt chgmon` (single-process watch+poke to avoid page interleaving between two `/proc/NVTSPI` users).

## Delay touch scan slow-down after finger-up

The NT36536 firmware keeps active scan mode for DLM `0x114E78` frames (~120 Hz, stock 120 = ~1 s) after the last touch, then drops to idle scan mode. Setting `0x114E78 = 1200` (~10 s at 120 Hz) keeps it active during gameplay; see [active_scan.md](active_scan.md) and the Magisk module in `magisk/nt36536_active_scan/`. (Do not use `0x7FFF`: touch stops being detected after that long timeout eventually expires.)

## Edge tap latency

Edge taps are held by the firmware's edge/grip filter (`0x6dfc` -> `0x6d96` -> `0x6578`), which clears the slot state for ~8 frames before reporting. Setting DLM `0x114ABD = 1` makes `0x6dfc` skip that filter, so edge taps report immediately like center taps. Details are in [edge_delay.md](edge_delay.md).

## First-frame DOWN firmware patch

The remaining one-frame first-touch delay was the state machine's candidate
confirmation: output slot state went `3` (candidate, skipped) on the first
frame, then `1` (DOWN) + event on the next frame. The state-3 stores are in the
`0x1e348..0x1e6bc` block of ILM `0x1cf90` (not the `0x1de` block). Patching
ILM `0x1e5aa: 84 03 -> 84 01` and `0x1e5b4: 84 a3 -> 84 a1` makes the first
frame report state `1` directly (next frame `2` move, one DOWN/UP per tap).
The patched FAE also bakes `DLM 0x114ABD=01` and `DLM 0x114E78=b004` into the
DLM image, and updates the per-region CRCs, header self-CRCs and file
CheckSum. The Magisk module mounts/loads this image once at boot; the driver
caches it for later resets and screen off/on. Details and rollback
(`disable_fw_patch`) are in [first_frame_down.md](first_frame_down.md).

Important: any `/proc/NVTSPI` memory access moves the chip page register; `nvt` now restores page `0x130900` (`ff 26 12`) after every poke/dump/bufmon/chgmon, otherwise the driver reads garbage and logs checksum mismatch.

## Smooth / sensitivity levels (firmware analysis)

`smooth_level` (`0x7F 0x0D` -> DLM `0x115761`) and `sensitive_level`
(`0x7F 0x0C` -> DLM `0x115762`) are not numeric strength scales:

* `smooth_level` only selects whether the adaptive smoothing breakpoints come
  from the runtime config or the fixed values `40/180`; the current DLM config
  already stores `40/180`, so all DT smooth levels currently behave the same.
  The actual smoothing window (`t0/t1`) is in DLM config `0x114e54/0x114e55`.
  Module v4.2 disables both smoothing stages by baking DLM `0x114E3B=0` and
  `0x114E3C=0` into the FAE.
* `sensitive_level` selects the coordinate stabilizer deadzone
  (`T = 8 * raw` internal units = `0.8 * raw` display px) and a
  low-speed gate; `raw=0xFF` is a special scene-default path, not the maximum
  sensitivity. The proc node writes a DT index; a negative value writes a raw
  byte directly.

Details, address map, units and the pending test plan are in
[smooth.md](smooth.md).

## Display pipeline latency / SF phase offsets

The 144 Hz display pipeline analysis found that `/vendor/etc/display/advanced_sf_offsets.xml`
sets SF/app work durations to ~149% of the frame period, adding about 1.3
frames of SurfaceFlinger scheduling latency. `magisk/nt36536_display_latency/`
(v1.1) overlays this XML with tuned per-refresh-rate durations for
30/48/50/60/90/120/144 Hz (plus fallback entries) and its `service.sh` pins
the active mode to 144 Hz after boot (ColorOS/Scene otherwise resets the
system to 120 Hz). It was verified after boot that the overlay is active and
every mode switches to its tuned phase values. Further experiments (SF phase
sweep, GPU min-freq boost, CPU governor, `sched_util_clamp_min`, double
buffering) gave no consistent gain and were not enabled. Details, results and
rollback are in [display_latency.md](display_latency.md).

## License

MIT License. Copyright (c) 2026 HLMC. See [LICENSE](LICENSE).
