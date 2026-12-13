# 淫獄の放課後

DL version, 2023 (archive dated 2023-01-27). The files sit at the top of the game folder, with no `data` folder.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `ingkdl.exe` | `070d225ef5bcdf4dfa1a4113ef8e2991ed129b7db0a449b342cfcb4504e75a38` | The engine. PE time stamp 2022-12-05 10:08:33 UTC, 32-bit, not packed (normal `.text`). |
| `startup.exe` | `53f9ae74095b04a92ef087570f5c93a0d3da7f69914750053151ae9bf2eee6eb` | Launcher, time stamp 2022-12-05. |
| `boot.exe` | `3a791b159ae05a5d6c924ec9aecdebeb010b1d3629c88369679070774f04843f` | Time stamp 2011. |
| `bsxx.dat` | `62f0a113093bf093b723a30d2c1978e30604ea81ec1e3c83b6730a524c3b7b1a` | Script, `BSXScript 3.3`. |

## What reads

- 21 archives, all `BSAr` version 3, 22,472 files.
- 7,028 pictures. Frames: BGRA with LZ 3,680, BGRA with run-length 2,426, 8-bit with run-length 1,077, BGR with run-length 86, BGR with LZ 1. All decode.
- The script: 1.76 MB of code, 2,651 labels, 33,346 messages, 32 character names, 57 `#` and 1 `@` variables. Every instruction has a known length.
- `bsxx-tool check` reports 0 errors.

The engine is not packed, so it can be read for the VM work.

Sound: `bgm.bsa`, `se.bsa`, `sesys.bsa` and `Voice01.bsa` to `Voice05.bsa` index and play with `bsxx-audio` (see [../sound.md](../sound.md)).

## Not yet

Everything that runs: the VM, engine calls, screens. The `.link`, `_layout` and `.db` files and `bsxx.cfg`.
