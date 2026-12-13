# キョウセイ支配

Package version, 2024, from the disc image (`kss.iso`). Game files sit at the top of the disc. The tools read straight from the image: `bsxx-tool check kss.iso`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `kss.exe` | `2d14dab923bd4f63309e02ddc0bde0312ee0e2d87cf84db67d9cbdbd9de94281` | The engine. PE time stamp 2024-03-06 04:25:08 UTC, 32-bit, not packed. |
| `boot.exe` | `a6e6bdd2d39b8d36c4e61e8857ad847a67abb8add53bc66cc586fc9263f69127` | Time stamp 2024-03-06. |
| `StartUp.exe` | `6c8fbda66551e6d1f9ae5f364747be730c02336df6e2a1704449177378eea988` | Launcher, time stamp 2024-05-01. |
| `bsxx.dat` | `233a5933c0bc365558a772bbc151473a83090c1550e9510f9195153ba9c95b6e` | Script, `BSXScript 3.3`. |

## What reads

- 21 archives, all `BSAr` version 3, 22,794 files.
- 6,898 pictures (7,200 frames): BGRA with LZ or run-length, BGR with LZ or run-length, 8-bit with run-length. All decode.
- The script: 1.85 MB of code, 2,970 labels, 36,707 messages, 82 `#` and 1 `@` variables. Every instruction has a known length.

## Not yet

Everything that runs. The `.link`, `_layout` and `.db` files, `bsxx.cfg`, `cg.dat` and `scene.dat`.
