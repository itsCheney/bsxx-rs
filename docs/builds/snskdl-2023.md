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
| Frame update: wait and state machine, transition step | 0x40B330 |
| Transition start (id, duration) | 0x4108F0 |
| Transition step | 0x410950 |
| Transition finish | 0x410A80 |
| Message shown, decides skip, auto or click wait | 0x411A80 |
| End of a wait (runs layer actions to their end) | 0x411B90 |
| Clear skip, clear auto | 0x411CC0, 0x411DB0 |
| Transition dispatcher | 0x461530 |
| Transition kernels | 0x439480 to 0x43B5D0 |
| Layer manager singleton accessor | 0x4618E0 |
| Layer load by kind, per-kind handlers | 0x42A270, 0x42CA00 to 0x42D400 |
| Layer: image change (0x39), replace (0x21), show (0x22) | 0x42AE10, 0x42AC60, 0x42BBF0 |
| Layer: timed action, named action, stop actions | 0x42BDE0, 0x42C000, 0x42C230 |
| Layer swap | 0x497EE0 |
| Slot by number, slot by name, take a free slot, move to tail | 0x4980B0, 0x498130, 0x497B90, 0x498040 |
| Screen effect slot (0x24) | 0x454950 |
| Task start, task update | 0x455F40, 0x4560A0 |
| View object, per-frame view update | 0x45BFE0, 0x45BC80 |
| Picture loader by name (solid colours, placeholder, composite) | 0x444C40 |
| Picture decoder | 0x5498C0 |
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

## Sound

How these fit together is in [../sound.md](../sound.md).

| What | Address |
| --- | --- |
| String lookup (string index to text) | 0x403F10 |
| BGM play (crossfade, same-name check) | 0x463DD0 |
| BGM selector play wrapper | 0x45AA50 |
| BGM fade-out start (also `bgm_stop`) | 0x4035B0 |
| Track start with fade-in | 0x463BB0 |
| Fade-in thread, fade-out thread | 0x462480, 0x462610 |
| BGM duck re-apply | 0x44CC80 |
| SE track create and register (0x2E, 0x32) | 0x464180 |
| SE stop by name, stop group | 0x464390, 0x464590 |
| Voice play and register (kind 4 or 5) | 0x467000 |
| Voice stop by name, stop by kind | 0x467250, 0x467450 |
| Voice per-frame update and BGM ducking | 0x466620 |
| Voice length for auto mode | 0x4684B0 |
| Apply volumes from `default volume` | 0x44E2F0 |
| Set track volume (decibel formula) | 0x44CB70 |
| Streaming thread (decode, refill, loop restart) | 0x463140 |
| Ogg header to wave format and length | 0x462EF0 |
| Resource manager build (8 classes) | 0x47E6A0 |
| Scan `X*.bsa`, `X*.mod`, `X*` folders | 0x469E70 |
| Save, load (BGM, looping SEs, looping voices) | 0x414740, 0x415230 |
| Scene reset (stops sounds) | 0x411B90 |
