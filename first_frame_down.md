# First-frame DOWN: bypass the one-frame candidate confirmation

## Result

The remaining one-frame first-touch delay was removed by patching two ILM
instructions in the NT36536 firmware. A new touch now enters the report state
`1` (DOWN) on the **same scan frame** instead of spending one frame in state
`3` (candidate, skipped by the report stage).

Measured on `0x119454` (output slot 0 state) and `0x130900` (event buffer):

* Before: `state 3 (no event) -> state 1 + EVT (next frame, ~6-8 ms later)
  -> state 2 (move)`.
* After the patch: `state 1 + EVT` on the first reported frame -> `state 2`
  (move) on the next frame. Both center and edge taps report this way.
  `getevent -lt /dev/input/event4` shows exactly one `BTN_TOUCH DOWN` and one
  `UP` per tap, with normal `ABS_MT_POSITION`/`PRESSURE` updates in between.

## Where the candidate state comes from

The state machine is inside ILM `0x1cf90`. The obvious state-3 stores at
`0x1de44`/`0x1de54` (and the `0x1de2c` branch that leads to them) only
transition an **already existing** candidate on the following frame; patching
them to state 1 did not change the first frame (`0x1e5aa` was the real first
frame writer, in the block `0x1e348..0x1e6bc`):

* `0x1e5aa`: `movi55 a0, 3` then `swi a0, [s1 + 36]` — sets a new slot's
  initial state to `3`.
* `0x1e5b4`: `movi55 a5, 3` then `swi a5, [s1 + 36]` — same state-3 result
  on the hold-counter branch.

Changing only these two immediates to `1` makes the candidate immediately
reportable and avoids duplicate DOWNs: the next frame sees old state `1`
(not `3`) and takes the normal tracking transition to state `2`.

| ILM address | Original | Patched | Meaning |
|---|---|---|---|
| `0x1e5aa` | `84 03` | `84 01` | `movi55 a0, 3` -> `movi55 a0, 1` |
| `0x1e5b4` | `84 a3` | `84 a1` | `movi55 a5, 3` -> `movi55 a5, 1` |

### Combined image also bakes the two DLM fixes

The module firmware additionally changes the DLM image itself (DLM base
`0x100000`, file offset `0x22000`):

| CPU address | DLM image offset | Stock | Patched | Purpose |
|---|---|---|---|---|
| `0x114abd` | `0x14abd` | `00` | `01` | skip edge/grip hold filter (`0x6dfc`/`0x6d96`) |
| `0x114e78` | `0x14e78` | `78 00` (120) | `b0 04` (1200) | ~10 s active-scan timeout |

Baking these into the DLM image is what makes all three fixes survive touch-IC
resets and display off/on reloads automatically; no screen-wake runtime pokes
are required in patched-firmware mode.

## Firmware CRC / checksum format (NT36536)

The hardware image check uses **CRC-32/MPEG-2** (poly `0x04C11DB7`, init
`0xFFFFFFFF`, no reflection, no final XOR) over **`size + 1` bytes**, with each
4-byte word fed byte-reversed (little-endian word treated MSB-first). The
stored little-endian CRCs cover:

* ILM: file offset `0x250`, length `0x1fe43 + 1` bytes. Copies at header
  `0x18`, `0x118`, `0x22c`.
* DLM: file offset `0x22000`, length `0x159f7 + 1` bytes. Copies at header
  `0x1c`, `0x11c`, `0x23c`.

The FAE header also contains self-checking metadata blocks (CRC stored at the
end of each block; CRC over preceding bytes, and CRC over the whole block with
its CRC appended = `0`):

| Block | Stored CRC offset |
|---|---|
| header copy 1 (`0x000..0x0ff`) | `0x0fc` |
| header copy 2 (`0x100..0x1ff`) | `0x1fc` |
| info block (`0x200..0x21f`) | `0x21c` |
| compact header (`0x220..0x24f`) | `0x24c` |

Finally the whole FAE file must pass the driver's additive `CheckSum` at the
last 4 bytes (`fwsize - 4`), computed over `fwsize - 4` bytes plus
`fwsize - 5`, negated.

Patched v4.2 FAE (`FW_NT36536_HUAXING_FAE.img`, 258048 bytes):

* MD5 `e7e8893a017f4c7477b8f26cd550e895`
* ILM CRC `0x32d850cc`
* DLM CRC `0xcd100781`
* file CheckSum `0xfef8a2b5`

(v4.1, before adding the smoothing-disable DLM bytes, had MD5
`29f899dcdd34fa41b3b3f5fb80035cb3`, DLM CRC `0x96bcced0`, CheckSum
`0xfef89eb1`.)

In addition to the first-frame DOWN, edge-filter and active-scan DLM patches,
v4.2 sets DLM `0x114e3b=00` and `0x114e3c=00` (config `+3`/`+4`), disabling the
moving-average and IIR coordinate smoothing stages; see
[smooth.md](smooth.md).

After loading, the chip registers confirm the image:
`R_ILM_CHECKSUM=0x32d850cc`, `R_DLM_CHECKSUM=0xcd100781`;
DLM reads back `0x114abd=01`, `0x114e78=b004`,
`0x114e38=01 01 01 00 00 00 ...`.

## Persistence

`magisk/nt36536_active_scan/` now ships the patched FAE:

1. `service.sh` waits for Android boot completion, sets the SELinux label
   `u:object_r:vendor_configs_file:s0` on the module FAE, bind-mounts it over
   `/odm/firmware/tp/24924/FW_NT36536_HUAXING_FAE.img` in the init mount
   namespace, and triggers `/proc/touchpanel/tp_fw_update` once.
2. The driver caches the image in `g_fw_buf`; subsequent touch resets and
   screen off/on reloads reuse the patched firmware and its baked DLM values.
3. Rollback: create
   `/data/adb/modules/nt36536_active_scan/disable_fw_patch` and reboot. The
   service then skips the bind-mount/firmware load and enters the old
   stock-firmware fallback loop that pokes `0x114e78=1200` and `0x114abd=1`
   on boot and screen wake.

## Experiment A: higher scan / report rate

No host-accessible scan-rate control was found:

* `0x7D`/`0x7E` game mode host commands return `0xFB` (rejected), including
  stock test firmware; `game_switch_support` only attempts that rejected path.
* Extended `0x7F` subcommands `0x00..0xFF` (arg 0; extra args for selected
  subcommands) and sensitivity/smoothing changes did not change the report
  cadence (`README.md` scan-rate findings).
* Display modes top out at 144 Hz (`dumpsys SurfaceFlinger` modes: 120/144).
  The touch IRQ/event rate already reaches ~240 Hz while moving/holding; the
  remaining first-touch latency was the one-frame candidate confirmation,
  which is what the ILM patch above removes.
