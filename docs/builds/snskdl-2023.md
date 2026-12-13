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
