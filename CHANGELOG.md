# Changelog

All notable changes to bf++ are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/spec/v2.0.0.html) for the compiler
version. The `.bff` container version is tracked separately — see
[Versioning](#versioning).

## [1.2.0] — 2026-12-19

### Added

- **Brainfuck compatibility mode.** `Dialect::Brainfuck`, plus `compile_in`,
  `compile_with_spans_in`, `run_source_in` and `Debugger::from_source_in`. The
  three binaries take `--compat`. Every bf++ token is consumed and dropped, so
  the program runs as plain Brainfuck and the bytecode uses only `0x00`–`0x06`.
- **`examples/bf/`** — original Brainfuck (`hello`, `cat`, `reverse`), written
  so that even the comments contain no command characters. `tests/examples.rs`
  checks they compile to the same bytecode in both dialects.
- `format::encode_with_version`, so a caller can claim a lower container
  version when the bytecode really is a subset of it.

### Changed

- `bfppc --compat` writes `FORMAT_VERSION` `1` instead of `2`. A
  Brainfuck-dialect program emits nothing past `0x06`, so the lower claim is
  honest and any 1.x runner can read the file. The compiler version in the
  header still says `1.2.0`; the two axes stay independent.
- `--compat` on a `.bff` input prints a note and changes nothing — the bytecode
  is already fixed.

### Design notes

- **A `%` token is dropped whole.** `%<` does not become `<`. Dropping only the
  prefix would silently turn a shift into a pointer move, which is the kind of
  bug that reads as a compiler fault rather than a dialect one.
- **Comments are lexical, not semantic.** `//` still swallows its line in the
  Brainfuck dialect. The dialect changes which commands are recognised, not how
  the source is cut into tokens. Removing comment syntax would make text the
  author meant as a comment start executing, which is the worse failure.
- **A stray `%` is noise, not an error, in this dialect.** Compatibility mode
  should not produce bf++-specific diagnostics.

## [1.1.0] — 2026-12-19

### Added

- **Bitwise operations.** `%&`, `%|`, `%~`, `%^`, `%<`, `%>` — and, or, not,
  xor, shift left, shift right. Opcodes `0x0E`–`0x13`.
- **Syscall trap.** `%S`, opcode `0x14`. `R0` selects the call, `R2:R3` address
  an eight-byte argument block on the tape. Calls: `0` exit, `1` read, `2`
  write, `3` brk. `exit` becomes the process exit status.
- **Wide addressing.** `%I`, `%A`, `%L`, `%W` — indirect jump, store address,
  load word, store word. Opcodes `0x15`–`0x18`. The addressable window widens
  from `0..=255` to `0..=65535` without touching the register width.
- `Vm::exit_code()` reports the status handed over by `%S` number 0.
- `Tape::ensure`, `Tape::read_at`, `Tape::write_at` for absolute access.
- `Error::DanglingPrefix`, `Error::BadSelector`, `Error::UnknownSyscall`,
  `Error::SyscallBlockOutOfRange`, `Error::AddressOverflowWide`.
- `MAX_TAPE` (65536) and `SYSCALL_BLOCK_SIZE` (8) constants.
- Five examples — `decrement.bf`, `bitwise.bf`, `shift.bf`, `wide.bf`,
  `syscall.bf` — so that `examples/` covers every symbol. `tests/examples.rs`
  enforces the coverage and each file's claimed output.

### Changed

- `FORMAT_VERSION` 1 → 2. The instruction set grew, so an older runner now
  rejects a newer file at load instead of meeting an unknown opcode mid-run.
- `bfpp` exits with the status passed to `%S` number 0, not always `0`.
- A stray `%` is a compile error. It is the first source construct that can fail
  to compile; everything else unrecognised is still ignored.

### Design notes

- **`%` is a prefix, not a command.** `%&` is one token; `%` alone is an error.
  This relaxes the "every command means the same thing in every context" rule
  from character granularity to token granularity, once, deliberately. The
  alternative — six new single characters — would have needed `^`, `<` and `>`
  to carry a second meaning, which is exactly what the superset promise forbids.
- **No immediates.** Brainfuck has none at the source level: `+` is always
  `+1`. The `add i32` operands in the bytecode are a folding optimisation, not a
  language feature. So bitwise operations take their second operand from a
  register, and masking with `0x0F` costs fifteen `{` or one loop. That is the
  Brainfuck way and it is deliberate.
- **Registers stay 4 × 8 bits.** Widening them would break `@ *` symmetry,
  silently change `radd` wrap semantics in existing files, and change
  `BfppDebugInfo.regs` — a C ABI break. Wide addressing buys the same window for
  none of those costs.
- **Fixed even-aligned pairs.** `(R0, R1)` and `(R2, R3)`; the sibling of `R[n]`
  is `R[n ^ 1]`. Sliding pairs would overlap, so writing `R1` would corrupt both
  `(R0, R1)` and `(R1, R2)`.
- **Shift counts saturate.** A count of 8 or more gives `0`. Wrapping modulo 8
  would make `shl 8` the identity, which is not a shift.
- **`%S` ignores `rptr`.** It is a machine-level trap, not an axis operation, so
  it uses fixed registers the way a hardware trap does. Four 8-bit registers
  cannot hold `(number, pointer, length, return)` at once, so the arguments live
  in a tape block.
- **Folding follows the algebra.** `%^%^` and `%~%~` cancel (self-inverse);
  `%&%&` and `%|%|` collapse (idempotent); shifts do not fold. Folding never
  crosses a focus change, but a run that folds away does not block it.

## [1.0.0] — 2026-12-19

### Added

- **A second axis.** Four 8-bit registers `R0..R3` with a movable selector
  `rptr`, beside the tape. `{ }` add to the selected register, `^ v` move the
  selection, wrapping modulo 4.
- **Four bridges.** `@` (`R[rptr] = tape[head]`), `*` (`tape[head] = R[rptr]`),
  `:` (`R[rptr] = head`), `!` (`head = R[rptr]`). None of them moves `rptr`.
- Opcodes `0x07`–`0x0D`: `radd`, `up`, `down`, `load`, `store`, `addr`, `ind`.
- `radd` folds like `add`, so the two axes have the same code density.
- Fault reports carry `rptr` and the register file alongside the tape window.

### Design notes

- **Two axes, never a grid.** There is no `(x, y)` coordinate. `+ - . , [ ]`
  only ever touch the tape; `{ }` only ever touch the register file. No
  instruction reads both axes at once except the four explicit bridges, so a
  Brainfuck fragment keeps its meaning wherever it is pasted.
- **No implicit selection change.** The bridges never move `rptr`; selection
  changes only on `^` and `v`. An invariant like "the selection is 0 when
  Brainfuck code runs" would be fragile, so the design avoids needing one.
- **The container version did not move.** The byte layout was untouched, so
  `FORMAT_VERSION` stayed `1` and the compiler major version gated the
  instruction set instead. That held while the extension shipped with a major
  bump; 1.1.0 showed it does not hold for an additive release.

## Early internal experiments — unversioned

Before 1.0.0 the project was an internal experiment and never carried a release
version. What changed in that period:

- The magic was renamed from `RBF\x1a` to `BFC\0` when the project became
  bf++. Files from before the rename are not recognised and fall through to the
  source path.
- The instruction set and the container layout were still moving, so nothing
  from this period is supported and no compatibility is promised.

## Versioning

Two version numbers move independently.

| Number | Lives in | Tracks |
| ------ | -------- | ------ |
| compiler version | `Cargo.toml`, and the `.bff` header | the toolchain |
| `FORMAT_VERSION` | `src/format.rs`, and the `.bff` header | the instruction set |

`FORMAT_VERSION` is a floor, not an equality check: a build accepts any file at
or below its own version, and rejects anything newer before running a single
instruction. It moves whenever an opcode is added, because that is the change an
older runner cannot survive.

The compiler version moves on its own schedule. An additive release keeps the
major at `1`; a 1.0.0 build reading a 1.1.0 file passes the compiler check
(minor differs, accepted with a note) and is then stopped by the format version,
which is the check that actually describes the instruction set.

[1.2.0]: https://github.com/JohnRichard4096/BrainFuckPP/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/JohnRichard4096/BrainFuckPP/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/JohnRichard4096/BrainFuckPP/releases/tag/v1.0.0
