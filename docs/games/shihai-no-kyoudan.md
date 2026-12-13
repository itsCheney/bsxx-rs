# 支配の教壇

Package version, 2018. Disc layout with `setup.exe`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `snk.exe` | `bddbbc67c99216e8ac29f2626cc315e44b4ccef57c3fc085664e7f567ac6757b` | The engine. PE time stamp 2018-05-24 20:15:01 UTC, 32-bit. Not packed, `.text` entropy 6.65. |
| `startup.exe` | `7374ee58664e7b432712e06e1545449dbd202f9be491cb40ca1c4b81e86f9b18` | Launcher, time stamp 2018-05-18. |
| `boot.exe` | `195c1fb11f7118ee8e41a9c0281a35f395a398460a2325e830b64e7302976cfb` | Time stamp 2018-05-18. |
| `bsxx.dat` | `e828e37bf532e26c87bd24959be886c7c785de80770ca06ac2b3a254b5ce177b` | Script, `BSXScript 3.2`. |

## What reads

- 14 archives, all `BSAr` version 3, 19,958 files.
- 6,710 pictures. 18 of them are 8-bit button masks (`talk/*_hit.bsg`) with palette offset 0 and no palette; they decode as grey.
- The script: 1.55 MB of code, 2,360 labels, 32,389 messages. Every instruction has a known length.
