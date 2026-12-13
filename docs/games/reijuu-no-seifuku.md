# 隷従の制服

2025. Download layout: no installer, `startup.exe` with `startup.ini` and `startup.bmp`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `rsdl.exe` | `9d25ebe5f5f63972135fff3811832dfa39723409cab98759e96e18d8d1cc6756` | The engine. PE time stamp 2025-08-15 06:44:19 UTC, 32-bit. Not packed, `.text` entropy 6.65. |
| `startup.exe` | `6c8fbda66551e6d1f9ae5f364747be730c02336df6e2a1704449177378eea988` | Launcher, time stamp 2024-05-01. |
| `boot.exe` | `02464b840f3c91cf8d1c7159dab9612ba955621710abdca15013c63a88906c17` | Time stamp 2025-08-15. |
| `bsxx.dat` | `0947d577e5ff1b02ca1656002a0f5ed3339c5b5233fa0b2b2d98343de6ebae7c` | Script, `BSXScript 3.3`, 6,240,692 bytes. |

## What reads

- 21 archives, all `BSAr` version 3, 22,704 files. New next to the older titles: `embed.bsa` and a Lua file in the archives (the folder ships `COPYING_lua`).
- 6,783 pictures. All decode.
- The script: 1.82 MB of code, 2,978 labels, 35,566 messages. Every instruction has a known length.

## Not yet

The Lua files and what calls them.
