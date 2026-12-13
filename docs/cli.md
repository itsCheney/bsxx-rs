# Command line

`bsxx-tool <command> ...`

A game path may be a folder or a package disc image (`.iso`); images are read in place. A file argument may also go through an image: `bsxx-tool ls kss.iso/Graphics.bsa`, `bsxx-tool text kss.iso/bsxx.dat`. The game folder is the one holding `bsxx.dat`, wherever it sits in the image. Names ignore case and accept `\` or `/`.

| Command | What it does |
| --- | --- |
| `ls <archive>` | Lists the files of a `BSAr` archive with offset and size. |
| `extract <archive> <dir> [filter]` | Extracts files, or only those whose path contains `filter`. |
| `png <file> <dir>` | Decodes a `BSS-Graphics` file, or every frame of a composition, to PNG. |
| `script <file>` | Shows a script's header, tables, the first strings of each table and an opcode count. |
| `text <file>` | Prints the messages in code order, with the speaker's name. |
| `dis <file>` | Lists the instructions with their operand bytes. |
| `check <dir\|iso>` | Opens every archive of the game, then decodes every image and script in them and every loose one. Prints counts and the first errors. |
| `files <dir\|iso>` | Lists every file of the game with its size. |
| `cat <dir\|iso> <file>` | Writes one file of the game to stdout, for example to hash it: `bsxx-tool cat kss.iso kss.exe \| sha256sum`. |
| `run <file> [max]` | Runs a script headless from its `boot` label and logs each engine opcode with its arguments. Stops at the first choice, a quit, or after `max` engine opcodes (100,000 by default). |
