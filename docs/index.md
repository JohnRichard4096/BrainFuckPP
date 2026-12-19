# bf++ documentation

bf++ is a superset of Brainfuck, the way C++ is a superset of C: every
Brainfuck program runs unchanged, and the extension adds a second axis of state
beside the tape. It ships as a toolchain — a compiler, a bytecode container, a
virtual machine, and a GDB-style debugger.

Repository: <https://github.com/JohnRichard4096/BrainFuckPP>

## Contents

| Document                     | What it covers                                  |
| ---------------------------- | ----------------------------------------------- |
| [format](format.md)          | source syntax, bytecode, `.bff` container       |
| [bfpp](bfpp.md)              | the runner: execute source or a `.bff`          |
| [bfppc](bfppc.md)            | the compiler: source → `.bff`                   |
| [bfppdbg](bfppdbg.md)        | the debugger REPL                               |
| [embedding](embedding.md)    | Rust library and C ABI, by example              |
| [api](api.md)                | API reference: every type, field and function   |
| [CHANGELOG](../CHANGELOG.md) | release history, and why each decision was made |

## The three binaries

| Binary    | Role                              |
| --------- | --------------------------------- |
| `bfpp`    | run source or a `.bff` file       |
| `bfppc`   | compile source into a `.bff` file |
| `bfppdbg` | interactive debugger              |

## Two axes, not a grid

The machine has two independent state axes:

- **horizontal** — a tape of 8-bit cells with a movable head
- **vertical** — four 8-bit registers with a movable selection

They are orthogonal, not a 2-D grid: there is no `(x, y)` coordinate, and no
instruction ever reads both axes at once except the four explicit bridges.

| Symbol               | Axis     | Effect                                 |
| -------------------- | -------- | -------------------------------------- |
| `+ -`                | tape     | add to `tape[head]`                    |
| `> <`                | tape     | move `head`                            |
| `. ,`                | tape     | output / input on `tape[head]`         |
| `[ ]`                | tape     | loop on `tape[head]`                   |
| `{ }`                | register | add to `R[rptr]`                       |
| `^ v`                | register | move `rptr`                            |
| `@`                  | bridge   | `R[rptr] = tape[head]`                 |
| `*`                  | bridge   | `tape[head] = R[rptr]`                 |
| `:`                  | bridge   | `R[rptr] = head`                       |
| `!`                  | bridge   | `head = R[rptr]`                       |
| `%& %\| %~ %^ %< %>` | register | bitwise on `R[rptr]` and its sibling   |
| `%S`                 | trap     | syscall: `R0` picks, `R2:R3` addresses |
| `%I %A %L %W`        | bridge   | wide addressing through a pair         |

The point of the split is that **no Brainfuck command ever looks at the
register selection**. `+` means "add to the tape cell" in every context, so a
Brainfuck fragment keeps its meaning wherever it is pasted. That is what makes
the extension a superset rather than a redefinition.

The `%` tokens hold that promise at token granularity: `%&` means the same thing
wherever it appears, and `%` on its own is not a command but a compile error.

## A five-minute tour

```sh
git clone https://github.com/JohnRichard4096/BrainFuckPP
cd BrainFuckPP
cargo build --release

# run source directly
./target/release/bfpp examples/hello.bf

# compile once, run the container
./target/release/bfppc examples/hello.bf
./target/release/bfpp examples/hello.bff

# disassemble either form
./target/release/bfpp -d examples/hello.bf
./target/release/bfpp -d --symbols examples/registers.bf

# debug it
./target/release/bfppdbg examples/hello.bf
```

Inside `bfppdbg`, `start` stops before the first instruction, `step` walks one
instruction, `disas` shows the listing with a `►` marker, and `quit` leaves.

## The extension in practice

Printing `A` (65) the Brainfuck way accumulates on the tape. The bf++ way
accumulates in a register and uses the tape only as an I/O buffer:

```bfpp
^                select R1   (rptr starts at 0, which is R0)
{{{{...{{{       R1 = 65     (65 braces)
*                tape[head] = R1
v                back to R0
.                print
```

That is `examples/registers.bf`. The long run of `{` folds into one `radd 65`
instruction, exactly as a run of `+` folds into one `add`.

Indirect addressing uses two registers — one for the address, one for the
value:

```text
>>>+++      tape[3] = 3
^:          R1 = head = 3
<<<         head = 0
!           head = R1 = 3
^@          R2 = tape[3]
v<<<        head = 0
^*          tape[0] = R2
v.          print tape[0]   -> 3
```

That is `examples/indirect.bf`. Addresses travel through `:` and `!`, values
through `@` and `*`.

## The examples

Between them the files in `examples/` use every symbol the language has.
`tests/examples.rs` enforces that, and checks each one against the output its
comment claims.

| File | Demonstrates | Output |
| --- | --- | --- |
| `hello.bf` | the eight Brainfuck commands | `Hello World!` |
| `multiline.bf` | the same program split across lines | `Hello World!` |
| `add.bf` | `,` and `.` inside a loop | `7` from `34` |
| `echo.bf` | `[.,]` | echoes stdin |
| `registers.bf` | `{ } ^ v @ *` | `A` |
| `indirect.bf` | `: !` | `0x03` |
| `decrement.bf` | `}` counting a register down | `321` |
| `bitwise.bf` | `%& %\| %^ %~` | `08 0e 06 f3` |
| `shift.bf` | `%< %>` | `10 10 00` |
| `wide.bf` | `%W %L %I %A` | `34 2c` |
| `syscall.bf` | `%S` write, then exit | `hi` |

`examples/bf/` holds original Brainfuck instead — programs that run on any
implementation, not just this one. Their comments contain no command
characters, so even a compiler without comment syntax sees a no-op line.

| File | Demonstrates | Output |
| --- | --- | --- |
| `bf/hello.bf` | the classic seven-loop hello world | `Hello World!` |
| `bf/cat.bf` | `,[.,]` | echoes stdin |
| `bf/reverse.bf` | `>,[>,]<[.<]` | `cba` from `abc` |

`tests/examples.rs` also checks that these compile to the same bytecode in both
dialects, which is what "dialect-neutral" is supposed to mean.

## Hard limits worth knowing up front

- **Two address windows.** `:` and `!` stop at `0..=255`; `%A` and `%I` reach
  `0..=65535` through a register pair. The tape itself may be longer than either
  window — `>` still reaches every cell.
- **`^` has no direct form.** Reaching R3 from R0 costs three instructions.
  That is the price of a one-byte encoding.
- **Registers cannot drive a loop directly.** `[ ]` always tests the tape, so a
  register counter has to be stored to the tape, looped on, and loaded back.

## See also

- [CHANGELOG](../CHANGELOG.md) — why the extension looks like this, and what was rejected
- [format](format.md) — the exact syntax and bytecode
