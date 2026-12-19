# Format reference

Three layers: source syntax, bytecode, and the `.bff` container.

## Source syntax

Twenty-eight symbols: seventeen single characters across two orthogonal axes
plus four bridges, and eleven two-character `%` tokens.

| Token | Axis     | Meaning                                            |
| ----- | -------- | -------------------------------------------------- |
| `+`   | tape     | `tape[head] += 1`                                  |
| `-`   | tape     | `tape[head] -= 1`                                  |
| `>`   | tape     | `head += 1`                                        |
| `<`   | tape     | `head -= 1`                                        |
| `.`   | tape     | write `tape[head]`                                 |
| `,`   | tape     | read one byte into `tape[head]`                    |
| `[`   | tape     | jump past the matching `]` if `tape[head] == 0`    |
| `]`   | tape     | jump back to the matching `[` if `tape[head] != 0` |
| `{`   | register | `R[rptr] += 1`                                     |
| `}`   | register | `R[rptr] -= 1`                                     |
| `^`   | register | `rptr = (rptr + 1) % 4`                            |
| `v`   | register | `rptr = (rptr + 3) % 4`                            |
| `@`   | bridge   | `R[rptr] = tape[head]`                             |
| `*`   | bridge   | `tape[head] = R[rptr]`                             |
| `:`   | bridge   | `R[rptr] = head`                                   |
| `!`   | bridge   | `head = R[rptr]`                                   |
| `//`  | —        | comment to end of line                             |

### The `%` tokens

`%` is a prefix, not a command. It is always followed immediately by one
selector, and the pair is one token: `%&` is a single command, never `%`
followed by `&`.

| Token | Axis     | Meaning                                          |
| ----- | -------- | ------------------------------------------------ |
| `%&`  | register | `R[rptr] &= R[rptr ^ 1]`                         |
| `%\|` | register | `R[rptr] \|= R[rptr ^ 1]`                        |
| `%~`  | register | `R[rptr] = !R[rptr]`                             |
| `%^`  | register | `R[rptr] ^= R[rptr ^ 1]`                         |
| `%<`  | register | `R[rptr] <<= R[rptr ^ 1]`, zero at a count of 8+ |
| `%>`  | register | `R[rptr] >>= R[rptr ^ 1]`, zero at a count of 8+ |
| `%S`  | trap     | syscall: `R0` picks the call, `R2:R3` the block  |
| `%I`  | bridge   | `head = pair`                                    |
| `%A`  | bridge   | `pair = head`                                    |
| `%L`  | bridge   | `pair = tape[head..head + 2]`, little-endian     |
| `%W`  | bridge   | `tape[head..head + 2] = pair`, little-endian     |

The sibling of `R[n]` is `R[n ^ 1]`: the other half of the same even-aligned
pair. `(R0, R1)` and `(R2, R3)` are the pairs, and the wide forms key on the
even base, so `%I` and `%A` mean the same thing whether `rptr` is 0 or 1, 2 or 3.

`%S` is the one instruction that does not consult `rptr`. It is a machine-level
trap, not an axis operation, so it uses fixed registers.

Anything else is ignored, **except a stray `%`**: a `%` with no selector after
it, or with a selector that is not in the table, is a compile error. That is the
only way source can fail to compile.

### Dialects

The compiler has two dialects, selected at compile time.

| Dialect | Recognises |
| ------- | ---------- |
| `Bfpp` | all twenty-eight symbols — the default |
| `Brainfuck` | the eight Brainfuck commands, plus `//` |

In the `Brainfuck` dialect every extension token is consumed and dropped, so the
program runs as plain Brainfuck and the bytecode uses only opcodes `0x00`–`0x06`.
Two rules make that safe:

- A `%` token is dropped whole. `%<` does not become `<`, because dropping only
  the prefix would silently turn a shift into a move.
- Comments are lexical rather than semantic, so `//` still swallows its line.
  That is the one carry-over from bf++, and it is deliberate: removing it would
  make text the author meant as a comment start executing.

A stray `%` is a compile error in `Bfpp` and mere noise in `Brainfuck`.

### State

| State     | Initial     | Notes                                     |
| --------- | ----------- | ----------------------------------------- |
| `tape[]`  | 30000 cells | 8-bit cells, grows to the right on demand |
| `head`    | 0           | tape index; moving left of 0 is a fault   |
| `R[0..3]` | all zero    | four 8-bit registers                      |
| `rptr`    | 0           | which register `{ } @ * : !` act on       |
| `exit`    | none        | status handed over by `%S` number 0       |

### The two axes never meet by accident

`+ - . , [ ]` always act on the tape. `{ }` always acts on the selected
register. `> <` always move the head. `^ v` always move the selection. No
instruction does two of those at once, so a Brainfuck fragment means the same
thing no matter where it is pasted.

The four bridges are the only place the axes touch, and **none of them moves
`rptr`**. Selection changes only on `^` and `v` — there is no implicit
"switch back after the operation" behaviour.

The `%` tokens keep that promise at token granularity rather than character
granularity: `%&` has one meaning wherever it appears, but `%` alone is not a
command at all.

### Comments

`//` swallows the rest of its line **including command characters**, so
brackets inside a comment never unbalance the program:

```bfpp
// this line is entirely ignored: + - < > [ ] . , { } ^ v @ * : !
+++            // cell 0 = 3
[>++++++++<-]  // cell 1 = 24
>.
```

Source may span any number of lines.

### Folding

The compiler folds runs of one family into a single instruction. There are four
families, and they are never merged across each other:

| Family | Symbols | Folds into                       |
| ------ | ------- | -------------------------------- |
| add    | `+ -`   | `add i32`                        |
| move   | `> <`   | `move i32`                       |
| radd   | `{ }`   | `radd i32`                       |
| focus  | `^ v`   | up to three 1-byte `up` / `down` |

Keeping the families apart is what preserves the order of `>+<`, and what stops
`{+` from being read as "add two to one unit" — those are two different cells.

`^ v` folds modulo four, so `^^^^` disappears entirely and `^v` compiles to
nothing. A run keeps the direction the source wrote: `v` is one `down`, `vv` is
two `down`s, and `vvv` is three `down`s rather than one `up`.

### Loop lowering

A loop compiles to a `jz` that skips past the body when the cell is zero,
followed by the body, followed by a `jnz` back to the first instruction of the
body. The `jz` operand points just past the `jnz`.

Loops always test the tape. A register counter has to be stored to the tape
first, looped on, and loaded back.

## Bytecode

One opcode byte, optionally followed by a little-endian 32-bit operand. Jump
targets are absolute byte offsets into the code vector, resolved at compile
time, so `[` and `]` cost one branch each instead of a rescan.

| Byte   | Mnemonic  | Operand | Effect                                        |
| ------ | --------- | ------- | --------------------------------------------- |
| `0x00` | `halt`    | —       | stop                                          |
| `0x01` | `add`     | `i32`   | `tape[head] += delta`, wrapping at 8 bits     |
| `0x02` | `move`    | `i32`   | `head += delta`                               |
| `0x03` | `out`     | —       | write `tape[head]`                            |
| `0x04` | `in`      | —       | read one byte into `tape[head]`               |
| `0x05` | `jz`      | `u32`   | jump if `tape[head] == 0`                     |
| `0x06` | `jnz`     | `u32`   | jump if `tape[head] != 0`                     |
| `0x07` | `radd`    | `i32`   | `R[rptr] += delta`, wrapping at 8 bits        |
| `0x08` | `up`      | —       | `rptr = (rptr + 1) % 4`                       |
| `0x09` | `down`    | —       | `rptr = (rptr + 3) % 4`                       |
| `0x0A` | `load`    | —       | `R[rptr] = tape[head]`                        |
| `0x0B` | `store`   | —       | `tape[head] = R[rptr]`                        |
| `0x0C` | `addr`    | —       | `R[rptr] = head`; faults when `head > 255`    |
| `0x0D` | `ind`     | —       | `head = R[rptr]`; grows the tape when needed  |
| `0x0E` | `and`     | —       | `R[rptr] &= R[rptr ^ 1]`                      |
| `0x0F` | `or`      | —       | `R[rptr] \|= R[rptr ^ 1]`                     |
| `0x10` | `not`     | —       | `R[rptr] = !R[rptr]`                          |
| `0x11` | `xor`     | —       | `R[rptr] ^= R[rptr ^ 1]`                      |
| `0x12` | `shl`     | —       | `R[rptr] <<= R[rptr ^ 1]`; zero at 8 or more  |
| `0x13` | `shr`     | —       | `R[rptr] >>= R[rptr ^ 1]`; zero at 8 or more  |
| `0x14` | `syscall` | —       | trap: `R0` picks, `R2:R3` addresses the block |
| `0x15` | `indw`    | —       | `head = pair`; grows the tape when needed     |
| `0x16` | `addrw`   | —       | `pair = head`; faults when `head > 0xFFFF`    |
| `0x17` | `loadw`   | —       | `pair = tape[head..head + 2]`, little-endian  |
| `0x18` | `storew`  | —       | `tape[head..head + 2] = pair`, little-endian  |

`0x00`–`0x06` are the Brainfuck primitives and their meaning never changed.
`0x07`–`0x0D` are the register extension. `0x0E`–`0x18` are the bitwise,
syscall and wide-addressing extension. Only `radd` carries an operand, so every
instruction after `0x06` costs one byte except register arithmetic.

`ind`, `indw` and `syscall` have no static target, so they never enter the jump
table and `verify` does not check them.

### Listing

`bfpp -d` renders the stream with mnemonics:

```
$ bfpp -d -e '+[>+<-].'
0000  add 1
0005  jz 0023
000a  move 1
000f  add 1
0014  move -1
0019  add -1
001e  jnz 000a
0023  out
0024  halt
```

`--symbols` echoes the source symbols instead, which is useful when comparing a
listing against the file it came from:

```
$ bfpp -d --symbols -e '+[>+<-].'
0000  +
0005  [
000a  >
000f  +
0014  <
0019  -
001e  ]
0023  .
0024  halt
```

The extension mixes into the same stream:

```
$ bfpp -d -e '^+++*v.'
0000  up
0001  add 3
0006  store
0007  down
0008  out
0009  halt
```

## .bff container

A fixed 36-byte header followed by the bytecode. All integers little-endian.

| Offset | Size | Field                                    |
| ------ | ---- | ---------------------------------------- |
| 0      | 4    | magic, `b"BFC\0"`                        |
| 4      | 2    | container format version (currently `2`) |
| 6      | 16   | compiler name, NUL padded (`"bf++"`)     |
| 22     | 2    | compiler major                           |
| 24     | 2    | compiler minor                           |
| 26     | 2    | compiler patch                           |
| 28     | 4    | bytecode length                          |
| 32     | 4    | bytecode CRC-32                          |
| 36     | ..   | bytecode                                 |

### Validation

Loading rejects a file before running a single instruction if any of these
fail:

- fewer than 36 bytes
- magic mismatch
- container format newer than this build supports
- compiler name is not `bf++`
- compiler **major** version differs
- declared length disagrees with the actual file size
- CRC-32 mismatch

A differing **minor** or **patch** version is accepted, with a note on stderr:

```
bfpp: note: bytecode built by bf++ 1.2.0, running bf++ 1.0.0
```

### Versioning

`FORMAT_VERSION` tracks the **instruction set**, not the byte layout. It is `2`
as of bf++ 1.1.0, because `0x0E`–`0x18` were added; a build that only knows
`FORMAT_VERSION` 1 rejects such a file at load instead of hitting an unknown
opcode halfway through a run.

The compiler version is a separate axis and moves on its own schedule. bf++ 1.1.0
adds instructions without breaking any existing one, so the compiler **major**
stays `1`: a 1.0.0 build reading a 1.1.0 file passes the compiler check (minor
differs, accepted with a note) and is then stopped by the format version, which
is the check that actually matters.

Recompile with [`bfppc`](bfppc.md) when a file is refused.

One case writes a lower version on purpose: `bfppc --compat` compiles in the
Brainfuck dialect, which emits nothing past `0x06`, so the file is honestly a
format-1 container and any 1.x runner can read it. The compiler version in the
header still says `1.2.0`; the two axes are independent.

### History

- `1.2.0` — no new opcodes. Brainfuck compatibility mode, and `bfppc --compat`
  writes `FORMAT_VERSION` `1` because that dialect emits nothing past `0x06`.
- `1.1.0` — bitwise operations, the `%S` syscall trap, and wide addressing:
  `and`, `or`, `not`, `xor`, `shl`, `shr`, `syscall`, `indw`, `addrw`, `loadw`,
  `storew`. `FORMAT_VERSION` 1 → 2.
- `1.0.0` — the register extension: `radd`, `up`, `down`, `load`, `store`,
  `addr`, `ind`. Container layout unchanged, `FORMAT_VERSION` stayed `1`.
- Before `1.0.0` — early internal experiments, never released under a version
  number. The magic was renamed from `RBF\x1a` to `BFC\0` when the project
  became bf++. Files from before the rename are not recognised and fall through
  to the source path.

## See also

- [bfppc](bfppc.md) — produces the container
- [bfpp](bfpp.md) — consumes it
- [CHANGELOG](../CHANGELOG.md) — why the instruction set looks like this
- [embedding](embedding.md) — the same structures through the C ABI
