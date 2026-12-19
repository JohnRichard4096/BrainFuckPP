# bf++

[![build](https://img.shields.io/badge/build-passing-brightgreen)](https://github.com/JohnRichard4096/BrainFuckPP)
[![license](https://img.shields.io/badge/license-MIT-blue)](https://github.com/JohnRichard4096/BrainFuckPP)
[![rust](https://img.shields.io/badge/rust-1.93%2B-orange)](https://github.com/JohnRichard4096/BrainFuckPP)
[![version](https://img.shields.io/badge/version-1.0.0-informational)](https://github.com/JohnRichard4096/BrainFuckPP)
[![docs](https://img.shields.io/badge/docs-docs%2F-blueviolet)](docs/index.md)

**Brainfuck++** — a superset of Brainfuck, the way C++ is a superset of C. Every
Brainfuck program runs unchanged; the extension adds a second, orthogonal axis —
four 8-bit registers beside the tape — without redefining a single Brainfuck
command.

Shipped as a Rust toolchain: compiler, bytecode container, virtual machine, and
a GDB-style debugger.

> **Note:** this is a joke project. Please do not use it to build anything for production.

Repository: <https://github.com/JohnRichard4096/BrainFuckPP>

| Binary | Role |
| --- | --- |
| `bfpp` | run source or a `.bff` file |
| `bfppc` | compile source into a `.bff` file |
| `bfppdbg` | interactive debugger |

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

| Symbol | Axis | Effect |
| --- | --- | --- |
| `+ - . , [ ]` | tape | unchanged Brainfuck |
| `> <` | tape | move the head |
| `{ }` | register | add to the selected register |
| `^ v` | register | select the next / previous register |
| `@` | bridge | `R[i] = tape[head]` |
| `*` | bridge | `tape[head] = R[i]` |
| `:` | bridge | `R[i] = head` |
| `!` | bridge | `head = R[i]` |

Printing `A` by accumulating in a register instead of on the tape:

```sh
bfpp examples/registers.bf | xxd    # -> 00000000: 41
```

The tape is only an I/O buffer there; the arithmetic happens on the vertical
axis.

Design rationale, including what was rejected and why, is in
[docs/rfc.md](docs/rfc.md).

## Documentation

| Document | What it covers |
| --- | --- |
| [docs/index.md](docs/index.md) | overview and five-minute tour |
| [docs/format.md](docs/format.md) | source syntax, bytecode, `.bff` container |
| [docs/bfpp.md](docs/bfpp.md) | the runner |
| [docs/bfppc.md](docs/bfppc.md) | the compiler |
| [docs/bfppdbg.md](docs/bfppdbg.md) | the debugger REPL |
| [docs/embedding.md](docs/embedding.md) | Rust library and C ABI, by example |
| [docs/api.md](docs/api.md) | API reference: every type, field and function |
| [docs/rfc.md](docs/rfc.md) | the register extension: rationale and decisions |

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

98 unit tests, 33 end-to-end CLI tests, 3 documentation examples, 3 doctests.

## License

MIT
