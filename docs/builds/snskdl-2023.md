# Engine of 侵蝕 (2023)

`snskdl.exe`, SHA-256 `3aafb764b0ec05703c016f36a80e57eed9a4b7da1c94d632cee7f838f9881ca2`, PE time stamp 2023-08-15 02:02:50 UTC, 32-bit, image base 0x400000. Script `BSXScript 3.3`. The VM description in [../vm.md](../vm.md) was read from this build.

| What | Address |
| --- | --- |
| Script loader | 0x449B00 |
| VM fetch loop | 0x44A120 |
| VM reset (opcode 0x00) | 0x44A010 |
| Call, return | 0x44BDC0, 0x44B2C0 |
| Engine step (runs one engine opcode) | 0x40E580 |
| Frame update | 0x40B330 |
| Choice resolve | 0x44B380 |
| Named commands (0x37) | 0x40FA70 |
| Message (0x1D) | 0x410FB0 |
| Image layer manager vtable | 0x57AD3C |
| Probe point: fetch has returned, opcode in `eax`, VM in `ebx` | 0x40E5F2 |

The VM object at the probe point (`ebx`), as the probe spec reads it:

| Field | Offset |
| --- | --- |
| pc (from the code start, already past the instruction) | +0x08 |
| sp | +0x0C |
| stack (array of i32; argument n at `stack[sp+n]`) | +0x18 |
| String constants: offsets (u32 per entry, in UTF-16 units), text block, count | +0x6C, +0x70, +0x74 |
| Character names: offsets, block, count | +0x9C, +0xA0, +0xA4 |
| Messages: offsets, block, count | +0xA8, +0xAC, +0xB0 |

Fetch's out parameter, at `[esp+0x20]` at the probe point, points to the byte after the opcode (a message's kind, then its message and name indices).

The program only starts when its launcher `boot.exe` started it, and does not start under a debugger, so the probe starts `boot.exe` and attaches once the game runs:

```sh
wine python.exe probe.py --via 'Z:\game\boot.exe' --exe 'Z:\game\snskdl.exe' --cwd 'Z:\game' \
    --attach-after 4 --spec snskdl-2023.json --out original.json
```

Attaching after start-up misses the first calls of `boot` (the logo); compare with `--from`.
