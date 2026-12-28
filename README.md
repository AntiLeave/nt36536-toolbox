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
* Extended `0x7F` sub-commands `0x00..0x7F` with argument `0` were scanned while a real finger was held stationary on a 120 Hz display. None changed the stationary report cadence from the idle 8.33 ms (120 Hz) to the moving cadence of 4.17 ms (240 Hz). `0x20` with arguments `1..4` also had no effect.
* Known extended commands seen in driver disassembly / logs: `0x07/0x08` water polling, `0x0C` jitter, `0x0D` smooth, `0x10..0x19` pen scan, `0x25` pen jitter.

Conclusion so far: the idle (≈ display refresh) ↔ moving (≈ 2× display refresh) cadence switch is firmware-internal and not exposed through any of the tested Oplus/Novatek host commands. Direct command probing is in [`tools/`](tools/) (`kdis.py` annotation disassembler, `parse_hold.py` evdev/report-rate analyzer).
