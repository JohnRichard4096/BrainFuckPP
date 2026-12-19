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

### Addresses

`:` stores `head` into a register, so the addressable window is `0..=255`. Two
consequences:

- `:` faults with `AddressOverflow` when `head > 255`. This is reachable only
  after `>` has walked past 255; `!` cannot cause it, because its source is
  already 8-bit.
- `!` can only jump inside `0..=255`. The tape itself may be longer — `>` still
  reaches every cell — but indirect addressing is limited to the first 256.

`!` grows the tape when the target is past the end, matching what `>` does.

### Errors

- Unbalanced brackets are reported with the byte offset of the offending `[`
  or `]`.
- Corrupt bytecode is rejected at runtime: unknown opcodes, truncated operands
  and out-of-range jumps all produce faults instead of panics.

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

| Fault               | Cause                 |
| ------------------- | --------------------- |
| `PointerUnderflow`  | `<` on cell 0         |
| `AddressOverflow`   | `:` with `head > 255` |
| `StepLimitExceeded` | `--max-steps` reached |

`BadJumpTarget`, `InvalidOpcode` and `TruncatedInstruction` only come from
corrupt bytecode.

Out-of-memory is not a fault: an unbounded tape (`+[>+]`) makes the allocator
abort the process, and no `Result` is returned.

## Exit status

| Code | Meaning                                    |
| ---- | ------------------------------------------ |
| 0    | the program ran to completion              |
| 1    | compile error, runtime error, or bad usage |

## See also

- [bfppc](bfppc.md) — produce the `.bff` this binary loads
- [format](format.md) — what the bytecode and container look like
- [bfppdbg](bfppdbg.md) — step through the same program
