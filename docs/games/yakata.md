# 館 ～官能奇譚～ インモラルエディション

DL version, 2020. Program folder `YKTIEDL`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `data/yktie.exe` | `dd93c61d0bb001dc5abb2366f083137cbbd2f3c232db9ec99314da28349887d1` | The engine. PE time stamp 2020-01-21 03:42:50 UTC, 32-bit. |
| `yktie.exe` | `ea11475de61f586ed5efcd89fb8963386c6f852b088eccd85fb166c8db7a6b07` | Launcher in the top folder, time stamp 2014. |
| `data/bsxx.dat` | `1e7070b4c20e6c574400a2dc1f0aa0bbdc21eae2a11b0caa54f2c1bfab3bbf7f` | Script, `BSXScript 3.2`. |

## What reads

- 15 archives, all `BSAr` version 3, 17,241 files.
- 3,785 pictures (4,010 frames): BGRA with LZ or run-length, BGR with run-length, 8-bit with run-length. All decode.
- The script: 1.29 MB of code, 2,180 labels, 31,495 messages, 15 character names, 41 `#` and 2 `@` variables. Every instruction has a known length.

## Not yet

Everything that runs: the VM, engine calls, screens. The `.link`, `_layout` and `.db` files and `bsxx.cfg`.
