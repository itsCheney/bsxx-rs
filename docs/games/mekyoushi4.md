# 牝教師4 ～穢された教壇～

Package version, 2014. Disc layout: everything in one folder with `setup.exe`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `mk4.exe` | `8c2dee13d9fc77b32cfe3fd7a8e071e6d8cb3bb908ab6b9154cd26f3a89d3aac` | The engine. PE time stamp 2014-11-19 11:02:02 UTC, 32-bit. Not packed: normal sections, `.text` entropy 6.65. |
| `startup.exe` | `82f762b0a61bb09d22b711349f7578a0215560007e7c309e2999b5f246ba4f7a` | Launcher, time stamp 2014-10-15. |
| `bsxx.dat` | `9555cbf67d847732dc27a2e2c25ed4a4e1c06ec952073eff4c9cf026ec02248f` | Script, `BSXScript 3.1`. |

## What reads

- 15 archives, all `BSAr` version 3, 22,814 files.
- 6,810 pictures: BGRA, BGR and 8-bit, with LZ, run-length or none. All decode.
- The script: 1.79 MB of code, 2,432 labels, 44,041 messages. Every instruction has a known length; the lengths are the same as in 3.2.
