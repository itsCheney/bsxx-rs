# 支配の教壇II

Package version, 2020. Disc layout with `setup.exe`.

| File | SHA-256 | Notes |
| --- | --- | --- |
| `snk2.exe` | `8469be06f9de9cb144245420239887730b2f9540ca5eb416a9cffbf106d9fabc` | The engine. PE time stamp 2020-03-31 09:01:07 UTC, 32-bit. Not packed, `.text` entropy 6.65. |
| `startup.exe` | `cfb69fb727c793f5f1ae6fe02446690e8182ae46863ea26d03fc3849979ea989` | Launcher, time stamp 2020-03-31. |
| `boot.exe` | `ee07a75c8770bf0f12795bd48ac835648fd9d52c919ec4dad2a25445eeed3632` | Time stamp 2020-03-31. |
| `bsxx.dat` | `46aac865e694c481c0b715a99b62a71cd10aa9178e6f5047c22269b35c635b88` | Script, `BSXScript 3.3`, 5,437,852 bytes. |

## What reads

- 17 archives, all `BSAr` version 3, 20,969 files.
- 6,871 pictures, including uncompressed 8-bit ones. All decode.
- The script: 1.90 MB of code, 2,691 labels, 32,267 messages. The header has the same layout as 3.2 and every instruction has a known length.
