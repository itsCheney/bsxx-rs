# 侵蝕

DL version, 2023. The archive unpacks to a flat game folder.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `snskdl.exe` | `3aafb764b0ec05703c016f36a80e57eed9a4b7da1c94d632cee7f838f9881ca2` | The engine. PE time stamp 2023-08-15 02:02:50 UTC, 32-bit, not packed. |
| `boot.exe` | `491e03232085c95ade4c6df10da3c016664240ec2bc67af92653287157fe4899` | Time stamp 2023-08-15. |
| `startup.exe` | `8c4a1349906196473edf46108d27d01fece58741a4e748f1b8da3c896ec09bb0` | Launcher, time stamp 2023-08-28. |
| `bsxx.dat` | `1fc3c55324786094c76497df3b35ef415214c502d8b03f3458405cb45f827c77` | Script, `BSXScript 3.3`. |

## What reads

- 21 archives, all `BSAr` version 3, 22,803 files.
- 7,165 pictures (7,482 frames): BGRA with LZ or run-length, BGR with LZ or run-length, 8-bit with run-length. All decode.
- The script: 1.96 MB of code, 2,943 labels, 36,301 messages, 78 `#` and 1 `@` variables. Every instruction has a known length; 3.3 needed no reader changes.

## Not yet

Everything that runs. The `.link`, `_layout` and `.db` files, `bsxx.cfg`, `cg.dat` and `scene.dat`.
