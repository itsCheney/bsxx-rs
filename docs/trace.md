# Traces

A trace lists the calls the engine makes while a script runs, in order. Two traces of the same script can be compared call by call, which shows where this VM and the original program part.

## Making traces

```sh
bsxx-tool run bsxx.dat 2000 --trace run.json
```

The run writes one call for each thing the engine would be handed: a reset, a message, a label, an engine opcode. There is no clock and no result. `pc` is the VM's pc right after the fetch, counted from the start of the code; the original's trace records the same value.

The original side comes from `tools/trace/probe.py`, which runs the game's program under Wine, stops at the addresses a spec names and writes the same file with `producer.kind` `original`. The spec is kept outside the repo; the addresses for each build are in its page under [builds/](builds/snskdl-2023.md), which also shows how to start that build under the probe. The probe has no BSXX-only code: its spec expressions read the VM's stack and string tables (`*` and `&` in expressions, `table` arguments for string tables, `if` for arguments only some calls carry, `sub_names` to name calls by opcode).

## Comparing

```sh
bsxx-tool diff original.json run.json --ignore pc --from label:22
```

The first file is taken as right. At a difference the next calls of both sides (`--window`, 200) are aligned to find where they agree again, so a missing call and a changed call show as separate divergences:

```text
compared 5 expected and 4 actual calls; the first 1 agree
divergence 1 at compared call 1 / 1:
    #0 image_load("black", 1)
  - #1 commit(1, 5)
  then they agree again (1 expected, 0 actual calls differ)
```

`-` lines are only in the expected trace, `+` only in the actual one; `#n` is the call's place in its trace. The exit code is 1 when they differ.

`--only` and `--skip` take call names (`commit`) or kinds (`message`); `--from` starts each trace at its first match, with an optional first argument (`message:120`); `--ignore` leaves fields out (`tick`, `script`, `pc`, `args`, `result`); `--show` and `--max` set how many calls of a divergence and how many divergences are listed. A block of up to 8 calls repeated right after itself counts once (`--no-squash` keeps them), since wait loops run as often as the wait takes. `--leftovers` lets an expected call match when its arguments end with the actual call's, for values a handler leaves on the original's stack.

## Checks so far

| Game | Run | Result |
| --- | --- | --- |
| 侵蝕 | Title, new game, three map picks, to the first night (`snap --title 1 --until map --click 660,380 --pick 80,480 --pick 270,200 --clicks 1500`) | All 696 calls of the original agree (`--from label:35 --ignore pc,tick`). |
| 放課後3 | Title, new game, to the first map (`snap --title 1 --until map`) | All 143 calls agree with `--ignore pc,tick --skip lua`. |

The 2014 to 2020 programs do nothing for opcode 0x41 and their probe spec reads no argument for it, while the runtime's trace carries the Lua text; use `--skip lua` for those builds. 放課後3's program needs a `bsxx.ini` in the folder its registry `DataPath` names (see [builds/engine-2014-20.md](builds/engine-2014-20.md)); the disc has none, the game's launcher writes it.

## The file

One JSON document with one call per line:

```json
{
  "format": "silky-trace",
  "version": 1,
  "producer": {"kind": "runtime", "name": "bsxx-tool run", "version": "0.1.0"},
  "notes": ["run <script> 2000"],
  "calls": [
    {"pc":17545,"call":"label","args":[21]},
    {"pc":17605,"call":"image_load","args":["black",1]}
  ]
}
```

`game` and `notes` are optional and not compared. A call has `call` and, when known, `tick`, `script`, `pc`, `args` (numbers and strings) and `result`. Files of another `format` or `version` are refused.

## Call names

| Call | Arguments |
| --- | --- |
| `reset`, `quit`, `close` | none |
| `message` | message text, then the character name when the message has a name (kind 1 and up) |
| `label` | label number |
| engine opcode | the opcode's name from [vm.md](vm.md) (`image_load`, `commit`, `wait`, ...), then its stack arguments in order; strings are shown as text |
| `op.<n>` | an engine opcode without a name, `n` in decimal; no arguments |

A string argument whose index is outside the string table is written as the number itself; so is a message or name index outside its table, and a negative `loop_se_stop` or `loop_voice_stop` argument (all).
