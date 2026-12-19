# bfppdbg — the debugger

`bfppdbg` is a GDB-style REPL with pwndbg-style disassembly.

## Usage

```sh
bfppdbg [--compat] <FILE.bf|FILE.bff>
```

Source files are compiled with debug info, so `list` can show the original
lines. `.bff` files carry no debug info, and `list` says so.

`--compat` compiles the source as plain Brainfuck, dropping every bf++ token, so
you can step through what the program does without the extension. It has no
effect on a `.bff` file, which is already compiled.

## Commands

| Command              | Alias     | Effect                                        |
| -------------------- | --------- | --------------------------------------------- |
| `run`                | `r`       | restart and run to a breakpoint or exit       |
| `start`              |           | restart and stop before the first instruction |
| `step`               | `s`, `si` | execute one instruction                       |
| `next`               | `n`       | execute one instruction, stepping over a loop |
| `continue`           | `c`       | resume to a breakpoint or exit                |
| `break [ADDR]`       | `b`       | set a breakpoint (default: current pc)        |
| `delete ID`          | `d`       | remove a breakpoint                           |
| `info <what>`        | `i`       | `breakpoints`, `registers`, `loops`           |
| `disassemble [ADDR]` | `disas`   | 16 instructions from ADDR                     |
| `x [ADDR] [COUNT]`   |           | dump tape cells (default: ptr, 16)            |
| `print [ADDR]`       | `p`       | show one cell                                 |
| `backtrace`          | `bt`      | loop frames containing pc                     |
| `list`               | `l`       | source around the current instruction         |
| `help`               | `h`, `?`  | command list                                  |
| `quit`               | `q`       | leave                                         |

Addresses are hex, with or without a `0x` prefix.

## Disassembly

The listing marks the current instruction with `►` and shows the raw bytes:

```
► 0000  01 08 00 00 00  add 8
  0005  05 96 00 00 00  jz 0096
  000a  02 01 00 00 00  move 1
```

The extension mixes into the same stream, one byte per instruction except
`radd`:

```
► 0000  08              up
  0001  07 41 00 00 00  radd 65
  0006  0b              store
  0007  09              down
  0008  03              out
```

## Machine state

After every step the debugger prints both axes:

```
► 0001  07 41 00 00 00  radd 65
  ptr=0 cell=0 steps=1
  rptr=1  R0=00 R1=00 R2=00 R3=00
```

`ptr` and `cell` are the horizontal axis; `rptr` and `R0..R3` are the vertical
one. Because `@ * : !` behave differently depending on which register is
selected, `rptr` is not optional information — without it the same bytecode
looks ambiguous.

## `info registers`

```
pc      0x0001
ptr     0
cell    0x00 (0)
steps   1
tape    30000 cells
code    10 bytes
 R0     0x00 (0)
►R1     0x00 (0)
 R2     0x00 (0)
 R3     0x00 (0)
```

`►` marks the selected register.

## A session

```
$ bfppdbg examples/hello.bf
bfppdbg — bf++ debugger. Type 'help' for commands.
(bfppdbg) start
Temporary breakpoint at 0x0000
► 0000  01 08 00 00 00  add 8
  ptr=0 cell=0 steps=0
  rptr=0  R0=00 R1=00 R2=00 R3=00
(bfppdbg) b 5
Breakpoint 1 at 0x0005
(bfppdbg) c
Breakpoint 1 at 0x0005
► 0005  05 96 00 00 00  jz 0096
  ptr=0 cell=8 steps=1
  rptr=0  R0=00 R1=00 R2=00 R3=00
(bfppdbg) next
► 0096  02 02 00 00 00  move 2
  ptr=0 cell=0 steps=554
  rptr=0  R0=00 R1=00 R2=00 R3=00
```

## `next` semantics

At a loop head (`jz`), `next` sets a temporary breakpoint on the loop exit and
runs there, instead of walking the body instruction by instruction. This
matches GDB's `next` stepping over a loop.

## `backtrace`

Bytecode has no call stack, so `bt` reports which loop bodies contain the pc:

```
#0  loop 000a..0091
```

Frames come out outermost first. The same chain is appended to runtime fault
reports, so a fault inside nested loops shows the nesting without you having to
ask.

## `list`

`list` maps the current pc back to a source offset and prints a few lines
around it, with `>` marking the current line:

```
    2  // Anything after // is ignored
    3
>   4  ++++++++[>++++[>++>+++>+++>+<<<<-]
    5  >+>+>->>+[<]<-]
    6  >>.
```

This needs the source spans that only come from compiling a `.bf` file. Loading
a `.bff` leaves `list` with nothing to show.

## Faults

A fault stops the session and prints the machine state, including both axes and
the loop frames:

```
(bfppdbg) c
head 0x012c does not fit in an 8-bit register
  at pc=0x0006  ptr=300  cell=0x00  steps=3
  rptr=R1  R0=00 R1=00 R2=00 R3=00
  tape[0x0128..0x0138] = 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
              ^ ptr -> 0x00
```

The faulting instruction is not retired, so `pc` still points at it. `reset` or
`run` starts over from a clean machine.

## Input

The program reads its input from the same terminal, so a `,` instruction will
wait for you to type a line. To feed data non-interactively, pipe it in:

```sh
printf 'hi' | bfppdbg examples/echo.bf
```

## History

Command history is kept in `.bfppdbg_history` in the working directory.

## Embedding

The REPL is a thin front end over `bfpp::Debugger`. To drive the debugger from
your own code, see [embedding](embedding.md) and [api](api.md).

## See also

- [bfpp](bfpp.md) — run without stopping
- [format](format.md) — what the listing is showing
- [CHANGELOG](../CHANGELOG.md) — why the register file is part of the machine state
