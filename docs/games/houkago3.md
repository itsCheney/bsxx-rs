# 放課後3 ～狙われた純潔～

2016 package (disc image, 2016-02-26). The files are at the disc root. No installer archive is needed.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `hkg3.exe` | `72630d6ee8b5261d2f11739e01b259192aa45ab2e901814a3b6132ccc8288d54` | The engine. PE time stamp 2016-01-22 10:46:09 UTC, 32-bit, not packed. |
| `startup.exe` | `330a59c2b09385456ec9446eb8ee257f5584fc32ab2b19d480454a308e5fd80d` | Launcher, time stamp 2016-01-22. |
| `boot.exe` | `2463e82e6798fa4567661d645e50a7cf7b054471637e256f876c5c853d2ecab7` | Time stamp 2015-12-11. |
| `bsxx.dat` | `7ea0efd7d12867b6e827e5bb616ed12cde6ce339f6ea70bd0b85ebd5b831f1ce` | Script, `BSXScript 3.1`. Header field 0x18 is 0 (0x8A in 3.2 and 3.3). |

## What reads

- 15 archives, 20,276 files.
- 7,020 pictures. Frames: BGRA with LZ 5,031, BGRA with run-length 1,020, BGRA uncompressed 48, BGR with LZ 185, BGR with run-length 2, 8-bit with LZ and palette 996, 8-bit with run-length and palette 1. All decode.
- 27 frames are 8-bit with no palette (palette offset field 0): 26 with run-length and 1 uncompressed. They include the button hit maps under `system/talk/gamemenu/*_hit.bsg`. The reader shows them as grey. How the engine uses them is not known.
- The script: 1.63 MB of code, 2,467 labels, 32,212 messages, 45 character names, 108 `#` and 1 `@` variables.
- `bsxx-tool check` reports 0 errors.

The engine is not packed, so it can be read for the VM work.

## Trace

The original program, run under Wine from the title through a new game to the first map, agrees call for call with the runtime (143 calls; see [trace.md](../trace.md#checks-so-far)).

## Not yet

Everything that runs: the VM, engine calls, screens. The `.link`, `_layout` and `.db` files and `bsxx.cfg`.
