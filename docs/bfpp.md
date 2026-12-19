# bfpp — the runner

`bfpp` executes Brainfuck source directly, or a `.bff` bytecode file produced by
[`bfppc`](bfppc.md).

## Usage

```sh
bfpp [OPTIONS] <FILE>
bfpp [OPTIONS] -e <CODE>
```

## Options

| Option                | Meaning                                                      |
| --------------------- | ------------------------------------------------------------ |
| `-e, --eval <CODE>`   | Run the code string directly instead of a file               |
| `-d, --disassemble`   | Print the compiled bytecode instead of running it            |
| `--symbols`           | With `-d`, echo source symbols instead of mnemonics          |
| `-n, --max-steps <N>` | Abort after N executed instructions                          |
| `-s, --tape-size <N>` | Initial cell count (default 30000)                           |
| `--no-eof-clear`      | On input EOF, leave the cell untouched instead of zeroing it |
| `--compat`            | Brainfuck compatibility: drop every bf++ token               |
| `-h, --help`          | Print help                                                   |
| `-V, --version`       | Print version                                                |

## Input detection

`bfpp` looks at the first four bytes of the file:

- `BFC\0` → load as a `.bff` container, validate the header, run the bytecode
- anything else → compile the bytes as source

So `bfpp hello.bf` and `bfpp hello.bff` both work, and `-d` disassembles either.

Passing `-` as the file reads from stdin. The program then gets no input of its
own, since stdin was consumed by the source.

## Semantics

### Tape

- Cells are 8-bit and wrap around: `+` past 255 gives 0, `-` below 0 gives 255.
- The tape starts at 30000 cells and grows to the right on demand.
- Moving left of cell 0 is a fault, not a silent wrap.
- `,` reads one byte; on EOF the cell is zeroed unless `--no-eof-clear` is set.
- Output is flushed after every `.`, so interactive programs behave in a
  terminal.

### Registers

- Four 8-bit registers, `R0..R3`, all zero at start.
- `rptr` starts at 0 and is moved only by `^` and `v`, wrapping modulo 4.
- `{ }` add to `R[rptr]` and wrap at 8 bits, exactly like `+ -` on the tape.
- `@ * : !` never move `rptr`. There is no implicit selection change.
- `reset` clears the register file along with the tape.

### Bitwise operations

`%& %| %~ %^ %< %>` read the sibling register `R[rptr ^ 1]` and write
`R[rptr]`. The sibling is the other half of the even-aligned pair, so `(R0, R1)`
and `(R2, R3)` never overlap and a scratch write cannot corrupt an address.

- `%~` is unary: it complements `R[rptr]` and reads no sibling.
- `%<` and `%>` take their count from the sibling, so a shift amount can be
  computed at runtime.
- A count of 8 or more gives `0` rather than wrapping modulo 8, because
  `shl 8` wrapping to `shl 0` would make the identity depend on the width.

There are no immediates: a mask has to be built in a register first, with `{`
or a loop. That is the Brainfuck way and it is deliberate.

### Addresses

There are two address widths.

**Narrow, `0..=255`.** `:` stores `head` into one register and `!` jumps through
one register. `:` faults with `AddressOverflow` when `head > 255`; `!` cannot
cause it, because its source is already 8-bit.

**Wide, `0..=65535`.** `%A` stores `head` into the register pair and `%I` jumps
through it. The pair is keyed on the even base, so it is `R0:R1` when `rptr` is
0 or 1 and `R2:R3` when it is 2 or 3. `%A` faults with `AddressOverflowWide`
past `0xFFFF`.

`%L` and `%W` move a 16-bit word between the tape and the pair, little-endian,
so a wide pointer can be spilled and reloaded without widening the registers.

`!` and `%I` both grow the tape when the target is past the end, matching what
`>` does. The tape never grows past 65536 cells, because no address can reach
further.

### Compatibility mode

`--compat` compiles the source as plain Brainfuck: every bf++ token is consumed
and dropped, so the program runs as if the extension did not exist.

```sh
bfpp -e '+++{^@*:!v%&%S.'            # bf++: exits silently
bfpp --compat -e '+++{^@*:!v%&%S.'   # plain Brainfuck: prints 0x03
```

Two details worth knowing:

- A `%` token is dropped whole. `%<` does not become `<`, because dropping only
  the prefix would silently turn a shift into a move.
- Comments are lexical, not semantic, so `//` still swallows its line. That is
  the one carry-over from bf++, and it is deliberate: removing it would make
  text the author meant as a comment start executing.

A stray `%` is not an error in this mode — it is noise, like any other
unrecognised byte.

`--compat` has no effect on a `.bff` file, which is already compiled; `bfpp`
prints a note and runs the bytecode as it is.

### Syscalls

`%S` is a machine-level trap. It does not consult `rptr`; it uses fixed
registers, the way a hardware trap does:

| Register | Role                           |
| -------- | ------------------------------ |
| `R0`     | call number                    |
| `R1`     | scratch, untouched by the trap |
| `R2:R3`  | block address, little-endian   |

The block is eight bytes on the tape:

```
block + 0   u16   status / return value
block + 2   u16   arg0
block + 4   u16   arg1
block + 6   u16   arg2
```

| Number | Name  | arg0        | arg1   | status          |
| ------ | ----- | ----------- | ------ | --------------- |
| `0`    | exit  | exit code   | —      | does not return |
| `1`    | read  | buffer addr | length | bytes read      |
| `2`    | write | buffer addr | length | bytes written   |
| `3`    | brk   | new break   | —      | previous length |

`exit` stops the machine and becomes the process exit status. `brk` grows the
tape to at least `arg0` and reports the previous length, which is the closest
thing this machine has to a heap break.

### Errors

- Unbalanced brackets are reported with the byte offset of the offending `[`
  or `]`.
- Corrupt bytecode is rejected at runtime: unknown opcodes, truncated operands
  and out-of-range jumps all produce faults instead of panics.
- A `%` with no selector after it, or with a selector that is not one of
  `& | ~ ^ < > S I A L W`, is a compile error. It is the only source construct
  that can fail to compile.

## Examples

```sh
bfpp examples/hello.bf
bfpp examples/multiline.bf                # same program, split across lines
printf '34' | bfpp examples/add.bf        # -> 7
echo 'hi there' | bfpp examples/echo.bf   # -> hi there
bfpp -e '++++++++[>++++<-]>.' | xxd       # -> 00000000: 20
bfpp -d -e '+[>+<-].'
bfpp -d --symbols -e '+[>+<-].'
bfpp examples/registers.bf | xxd          # -> 00000000: 41
bfpp examples/indirect.bf | xxd           # -> 00000000: 03
bfpp examples/decrement.bf                # -> 321
bfpp examples/bitwise.bf | xxd            # -> 00000000: 080e 06f3
bfpp examples/shift.bf | xxd              # -> 00000000: 1010 00
bfpp examples/wide.bf | xxd               # -> 00000000: 342c
bfpp examples/syscall.bf                  # -> hi
bfpp -e '{{{{{{{{{{{{^{{{{{{{{{{v%&*.' | xxd   # 12 & 10 -> 0x08
bfpp -d -e '%&%|%~%^%<%>%S%I%A%L%W'
```

## Faults

A runtime fault unwinds to the host with the machine state attached. Brainfuck
has no way to catch anything, so a fault is always terminal for the program —
there is no recoverable-versus-fatal split, every fault is the same kind of
event.

```
$ bfpp -e '+++++>+++<<'
bfpp: tape pointer moved left of cell 0
  at pc=0x000f  ptr=1  cell=0x03  steps=4
  rptr=R0  R0=00 R1=00 R2=00 R3=00
  tape[0x0000..0x000d] = 05 03 00 00 00 00 00 00 00 00 00 00 00
     ^ ptr -> 0x03
```

- `pc` is the byte offset of the instruction that faulted, so `bfpp -d` can
  show it in context.
- `ptr` and `cell` are the pointer and the value under it at that moment.
- `steps` counts instructions executed before the fault.
- `rptr` names the selected register; `R0..R3` are the four register values.
- The `^` marker sits under the cell the pointer was on.
- `in loop` lines, when present, are the loop bodies containing `pc`, outermost
  first. A stackless machine has no call stack, so this is the closest thing to
  a backtrace it can offer.

An address fault looks the same, with the register file carrying the evidence:

```
$ bfpp -e "$(printf '>%.0s' {1..300})^:"
bfpp: head 0x012c does not fit in an 8-bit register
  at pc=0x0006  ptr=300  cell=0x00  steps=3
  rptr=R1  R0=00 R1=00 R2=00 R3=00
  tape[0x0128..0x0138] = 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
              ^ ptr -> 0x00
```

Faults that a normal program can hit:

| Fault                    | Cause                         |
| ------------------------ | ----------------------------- |
| `PointerUnderflow`       | `<` on cell 0                 |
| `AddressOverflow`        | `:` with `head > 255`         |
| `AddressOverflowWide`    | `%A` with `head > 65535`      |
| `UnknownSyscall`         | `%S` with an undefined number |
| `SyscallBlockOutOfRange` | block or buffer past 65536    |
| `StepLimitExceeded`      | `--max-steps` reached         |

`BadJumpTarget`, `InvalidOpcode` and `TruncatedInstruction` only come from
corrupt bytecode.

Out-of-memory is not a fault: an unbounded tape (`+[>+]`) makes the allocator
abort the process, and no `Result` is returned.

## Exit status

| Code | Meaning                                    |
| ---- | ------------------------------------------ |
| 0    | the program ran to completion              |
| 1    | compile error, runtime error, or bad usage |
| _n_  | the status passed to `%S` number 0         |

## See also

- [bfppc](bfppc.md) — produce the `.bff` this binary loads
- [format](format.md) — what the bytecode and container look like
- [bfppdbg](bfppdbg.md) — step through the same program
