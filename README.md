<div align="center">
  <img width="331" height="296" alt="image" src="https://github.com/user-attachments/assets/937068df-e37f-46b2-9a1d-0f01e2ec0333" />
  <h1>BrainFuck++</h1>

[![build](https://img.shields.io/badge/build-passing-brightgreen)](https://github.com/JohnRichard4096/BrainFuckPP)
[![license](https://img.shields.io/badge/license-MIT-blue)](https://github.com/JohnRichard4096/BrainFuckPP)
[![rust](https://img.shields.io/badge/rust-1.93%2B-orange)](https://github.com/JohnRichard4096/BrainFuckPP)
[![version](https://img.shields.io/badge/version-1.3.0-informational)](https://github.com/JohnRichard4096/BrainFuckPP)
[![docs](https://img.shields.io/badge/docs-docs%2F-blueviolet)](docs/index.md)

</div>

**Brainfuck++**(BF++) — a superset of Brainfuck, the way C++ is a superset of C. Every
Brainfuck program runs unchanged; the extension adds a second, orthogonal axis —
four 8-bit registers beside the tape — without redefining a single Brainfuck
command.

Shipped as a Rust toolchain: compiler, bytecode container, virtual machine, and
a GDB-style debugger.

> [!NOTE]
> this is a joke project. Please do not use it to build anything for production.

Repository: <https://github.com/JohnRichard4096/BrainFuckPP>

| Binary    | Role                              |
| --------- | --------------------------------- |
| `bfpp`    | run source or a `.bff` file       |
| `bfppc`   | compile to `.bff` or bundle a standalone executable (`--native`) |
| `bfppdbg` | interactive debugger              |

## Quick start

```sh
git clone https://github.com/JohnRichard4096/BrainFuckPP
cd BrainFuckPP
cargo build --release

./target/release/bfpp examples/hello.bf
./target/release/bfppc examples/hello.bf && ./target/release/bfpp examples/hello.bff
./target/release/bfppdbg examples/hello.bf
```

## The extension in one table

Two axes, never a grid. `> <` move the tape head, `^ v` move the register
selection, and the two never interfere.

| Symbol               | Axis     | Effect                                          |
| -------------------- | -------- | ----------------------------------------------- |
| `+ - . , [ ]`        | tape     | unchanged Brainfuck                             |
| `> <`                | tape     | move the head                                   |
| `{ }`                | register | add to the selected register                    |
| `^ v`                | register | select the next / previous register             |
| `@`                  | bridge   | `R[i] = tape[head]`                             |
| `*`                  | bridge   | `tape[head] = R[i]`                             |
| `:`                  | bridge   | `R[i] = head`                                   |
| `!`                  | bridge   | `head = R[i]`                                   |
| `%& %\| %~ %^ %< %>` | register | bitwise and / or / not / xor / shl / shr        |
| `%S`                 | trap     | syscall: `R0` picks the call, `R2:R3` the block |
| `%I %A %L %W`        | bridge   | wide addressing through a register pair         |

A `%` token is two characters and is never split: `%&` is one command, and a
stray `%` is a compile error. Bitwise operations read the sibling register
`R[rptr ^ 1]`, so `(R0, R1)` and `(R2, R3)` never overlap.

Printing `A` by accumulating in a register instead of on the tape:

```sh
bfpp examples/registers.bf | xxd    # -> 00000000: 41
```

The tape is only an I/O buffer there; the arithmetic happens on the vertical
axis.

Bitwise arithmetic needs no immediates — the second operand is a register:

```sh
bfpp -e '{{{{{{{{{{{{^{{{{{{{{{{v%&*.' | xxd   # 12 & 10 -> 0x08
```

## Brainfuck compatibility mode

`--compat` compiles the source as plain Brainfuck: every bf++ token is consumed
and dropped, so the program runs as if the extension did not exist.

```sh
bfpp -e '+++{^@*:!v%&%S.'            # bf++: exits silently
bfpp --compat -e '+++{^@*:!v%&%S.'   # plain Brainfuck: prints 0x03
```

A `%` token is dropped whole, so `%<` does not become `<`. Comments are lexical
rather than semantic, so `//` still swallows its line. The compiled bytecode
uses only opcodes `0x00`–`0x06`, so `bfppc --compat` writes a format-1 container
that any 1.x runner can read.

## Examples

The files in `examples/` cover every symbol the language has, and
`tests/examples.rs` enforces both that coverage and each file's claimed output.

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
implementation. Their comments contain no command characters, so even a
compiler without comment syntax sees a no-op line.

| File | Demonstrates | Output |
| --- | --- | --- |
| `bf/hello.bf` | the classic seven-loop hello world | `Hello World!` |
| `bf/cat.bf` | `,[.,]` | echoes stdin |
| `bf/reverse.bf` | `>,[>,]<[.<]` | `cba` from `abc` |

Design rationale, including what was rejected and why, is in
[CHANGELOG.md](CHANGELOG.md).

## Documentation

| Document                               | What it covers                                  |
| -------------------------------------- | ----------------------------------------------- |
| [docs/index.md](docs/index.md)         | overview and five-minute tour                   |
| [docs/format.md](docs/format.md)       | source syntax, bytecode, `.bff` container       |
| [docs/bfpp.md](docs/bfpp.md)           | the runner                                      |
| [docs/bfppc.md](docs/bfppc.md)         | the compiler                                    |
| [docs/bfppdbg.md](docs/bfppdbg.md)     | the debugger REPL                               |
| [docs/embedding.md](docs/embedding.md) | Rust library and C ABI, by example              |
| [docs/api.md](docs/api.md)             | API reference: every type, field and function   |
| [CHANGELOG.md](CHANGELOG.md)           | release history, and why each decision was made |

## Embedding

```rust
use bfpp::{Config, Debugger};

let mut dbg = Debugger::from_source("++++++++[>++++<-]>.", Config::default())?;
dbg.run()?;
let info = dbg.info();
assert_eq!(info.stdout, b" ");
assert_eq!(info.regs, [0; 4]);
# Ok::<(), bfpp::Error>(())
```

`cargo build --release` also produces `libbfpp.so` and `libbfpp.a` with
`include/bfpp.h` for other languages. Details in
[docs/embedding.md](docs/embedding.md).

## Tests

```sh
cargo test
```

## License

MIT
