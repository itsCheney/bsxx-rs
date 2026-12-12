# Command line

`bsxx-tool <command> ...`

| Command | What it does |
| --- | --- |
| `ls <archive>` | Lists the files of a `BSAr` archive with offset and size. |
| `extract <archive> <dir> [filter]` | Extracts files, or only those whose path contains `filter`. |
| `png <file> <dir>` | Decodes a `BSS-Graphics` file, or every frame of a composition, to PNG. |
| `script <file>` | Shows a script's header, tables, the first strings of each table and an opcode count. |
| `text <file>` | Prints the messages in code order, with the speaker's name. |
| `dis <file>` | Lists the instructions with their operand bytes. |
| `check <dir>` | Opens every archive under `dir`, then decodes every image and script in them and every loose one. Prints counts and the first errors. |
