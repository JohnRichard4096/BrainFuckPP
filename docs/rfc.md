# RFC 1 — the orthogonal register extension

| Field           | Value                                                            |
| --------------- | ---------------------------------------------------------------- |
| Status          | implemented, shipped in bf++ 1.0.0                               |
| Supersedes      | the earlier "focus" draft (see §3)                               |
| Affects         | source syntax, instruction set, VM state, fault report, debugger |
| Does not affect | the `.bff` container layout                                      |

## 1. Motivation

The target is a superset in the C++-over-C sense: the original language keeps
working exactly as written, and the extension is additive. Calling bf++ "a
Brainfuck toolchain" undersells that — a toolchain consumes a language, a
superset extends it.

Brainfuck has one axis of state: a tape with a movable head. Every program that
needs more than a handful of live values ends up encoding them as offsets on
that single axis, which is why real Brainfuck code is full of `>>>>>` and
hand-maintained pointer arithmetic.

The extension adds a second axis — four 8-bit registers — so that "where am I"
and "what am I holding" stop competing for the same resource.

The hard constraint is that this must be a **superset**: every Brainfuck program
must keep running, unchanged, with the same meaning.

## 2. The requirement that decides everything

A superset is not "old programs still produce the same output". It is:

> Every Brainfuck command has exactly one meaning, in every context.

That is a property of the grammar, not of the initial state. If `+` means "add
to whatever is currently selected", then `+` has two meanings and the superset
property is only preserved by an invariant ("the selection is 0 when Brainfuck
code runs") that any future feature could break.

So the design rule is:

> Brainfuck's symbols belong to the tape, exclusively. The register axis gets
> its own symbols. The two axes meet only at explicit bridges.

## 3. The rejected design: focus overloading

The first draft kept one selector, `focus`, with five positions (`0` = tape,
`1..4` = `R0..R3`), and made `+ - . , [ ]` act on whatever `focus` selected.
`^ v` moved `focus` modulo 5.

It was rejected for four reasons.

### 3.1 Superset by invariant, not by grammar

`+` would mean "add to the focused unit". Correctness of embedded Brainfuck
depended on `focus == 0`, which is a runtime fact, not a syntactic one. Any
future feature that perturbs the selection — a call with a return value, a macro
expansion, a library fragment — silently changes the meaning of Brainfuck code
inside it. The bug is invisible in the source.

### 3.2 Existing opcodes become polymorphic

`add`, `out` and `jz` would each have to consult hidden state. Old `.bff` files
would still behave correctly (selection starts at 0), but the _definition_ of
the instruction changed. An instruction whose meaning drifts with hidden state
is a redefinition, not an extension.

### 3.3 Composability is lost

The practical value of a superset is that a Brainfuck fragment can be pasted
anywhere. Under focus overloading, `+++.` means different things depending on
where it is pasted.

### 3.4 Control flow and I/O are the worst cases

Overloading `+ -` is bad; overloading `. , [ ]` is worse. Those are the I/O
boundary and the control-flow structure. Making them depend on hidden state
means control flow depends on hidden state.

### 3.5 Consequences that disappeared with the redesign

- `--strict` existed only to police "`> <` while `focus != 0`". With `> <`
  unconditionally moving the head, there is no ambiguity to police, so the flag
  was dropped rather than implemented.
- "`@ * : !` are no-ops when `focus == 0`" disappeared. `rptr` is always in
  `0..=3`, so the bridges always have a valid target.
- "`[ ]` tests a different unit on entry and exit if the body changes focus"
  disappeared. Loops always test the tape.

## 4. The chosen design

Two axes, each complete on its own, joined by four bridges.

|              | horizontal (tape) | vertical (registers)           |
| ------------ | ----------------- | ------------------------------ |
| pointer      | `> <`             | `^ v`                          |
| arithmetic   | `+ -`             | `{ }`                          |
| I/O          | `. ,`             | none — store to the tape first |
| control flow | `[ ]`             | none — store to the tape first |

| Direction       | Value                   | Address           |
| --------------- | ----------------------- | ----------------- |
| tape → register | `@` `R[i] = tape[head]` | `:` `R[i] = head` |
| register → tape | `*` `tape[head] = R[i]` | `!` `head = R[i]` |

### 4.1 Not a grid

This is deliberately **not** a 2-D grid. There is no `(x, y)` coordinate, no
instruction that addresses a cell by two indices, and no notion of a "row" of
registers. The two axes are separate state machines that happen to live in the
same machine. `>` never touches `rptr`; `^` never touches `head`.

The distinction matters because a grid would imply that `head` and `rptr` form a
coordinate pair, which would make every instruction depend on both. Orthogonal
axes keep each instruction dependent on exactly one.

### 4.2 No implicit selection changes

`@ * : !` never move `rptr`. Selection changes only on `^` and `v`. There is no
"switch back after the operation" behaviour, because that would reintroduce
hidden state — the exact failure mode of §3.

### 4.3 Symbol choice

New symbols must be **punctuation**, never letters. Brainfuck ignores everything
that is not one of its eight commands, so a program with stray letters in it
currently treats them as comments. If `A` became an instruction, previously
inert text would start executing — a direct violation of the superset property.

`{ }` was chosen for register arithmetic because it reads as a matched pair and
is visually distinct from the tape's `+ -`. `^ v` reads as up/down, matching the
vertical axis. `@ * : !` were already unused punctuation.

`//` remains the comment marker. `;` is still ignored like any other unknown
character; it was considered as a second comment marker and dropped as
unnecessary.

## 5. Encoding

```
0x00 halt          0x05 jz   u32
0x01 add   i32     0x06 jnz  u32
0x02 move  i32     0x07 radd i32
0x03 out           0x08 up
0x04 in            0x09 down
                   0x0A load
                   0x0B store
                   0x0C addr
                   0x0D ind
```

### 5.1 Why `radd` carries an operand

`{` and `}` fold into one `radd i32`, exactly as `+ -` fold into `add i32`.
Without folding, 65 `{` would cost 65 bytes while 65 `+` costs 5 — a 13× density
gap between two axes of the same language. Folding is the only defensible
choice, and it costs one `has_operand` entry plus two match arms in `verify` and
`disassemble`.

The other six extension instructions are single bytes. That is the cheapest
possible encoding and it keeps `verify` simple.

### 5.2 Why `0x07`

`0x00`–`0x06` were the only opcodes ever emitted by a released compiler, so
`0x07` was free. Putting `radd` there keeps the extension block contiguous
instead of leaving a hole that would later need a comment explaining itself.

### 5.3 Why `ind` is not in the jump table

`!` computes its target at runtime from a register, so there is no static
target to record. Forcing it into the jump table would make `verify` reject
valid programs.

### 5.4 Why the container version did not change

The `.bff` layout is untouched: same 36-byte header, same fields, same CRC. What
changed is the instruction set, and that is already covered by the compiler
**major** version check. Bumping `FORMAT_VERSION` instead would have invalidated
every existing file for no benefit.

## 6. Addresses

`:` stores `head` into an 8-bit register, so the addressable window is
`0..=255`.

### 6.1 Overflow is a fault, not a truncation

`head & 0xFF` would silently turn address 300 into 44, and a later `!` would
jump somewhere plausible but wrong. Silent truncation of an address is the kind
of bug that surfaces far from its cause, so `:` faults with `AddressOverflow`
instead.

### 6.2 Faults are all the same kind of event

Brainfuck has no way to catch anything, so a fault always unwinds to the host.
There is no recoverable-versus-fatal split to make, and `AddressOverflow` gets
no special treatment: it is an `Error` variant on the same path as
`PointerUnderflow`.

The fault report carries the register file (`rptr`, `R0..R3`) as well as the
tape, because for an address fault the registers _are_ the evidence.

### 6.3 "Print a stack trace" means loop frames

The machine is stackless. There is no call stack to print. The closest analogue
is the chain of loop bodies containing the faulting pc, which is statically
computable from the bytecode:

```
  in loop 000a..0023
    in loop 0019..001e
```

`scan_loops` and `loop_frames_at` live in `bytecode.rs` so the runner, the
debugger and the fault report all agree on the answer.

### 6.4 `!` grows the tape

`!` uses the same growth rule as `>`, so it is not the one instruction that
cannot extend the tape. Since its source is 8-bit, `!` can never fault.

## 7. Rejected alternatives

| Alternative                             | Why not                                                    |
| --------------------------------------- | ---------------------------------------------------------- |
| Focus overloading (§3)                  | breaks the superset property                               |
| A 2-D grid of cells                     | makes every instruction depend on two coordinates          |
| Letters as instructions                 | turns previously ignored text into code                    |
| `up i8` / `down i8` with an operand     | `^ v` runs are short; a 1-byte encoding wins               |
| `( )` for register loops                | adds a second control-flow axis before the first is proven |
| `--strict` / `--lenient`                | the ambiguity it policed no longer exists                  |
| Truncating `:` to 8 bits                | silent address corruption                                  |
| Bumping `FORMAT_VERSION`                | invalidates old files for no gain                          |
| Auto-switching selection after a bridge | reintroduces hidden state                                  |

## 8. Known limits

These are accepted costs, not oversights.

1. **Addressable window is 256 cells.** `!` cannot reach past 255. `>` still
   can; only indirect addressing is bounded.
2. **`^` has no direct form.** R0 → R3 costs three instructions. A `select R2`
   form would need an operand and break the 1-byte encoding.
3. **Registers cannot drive a loop.** `[ ]` tests the tape, so a register
   counter must be stored, looped on, and loaded back — three extra
   instructions per loop entry and exit.
4. **`R3` is not a stack.** There is no push/pop and no auto-increment
   addressing mode, so a stack must be maintained by hand with `! @ *`. The
   convention "R3 = counter / stack pointer" is a convention, not a feature.

## 9. Compatibility

| Claim                                       | Status                                        |
| ------------------------------------------- | --------------------------------------------- |
| Every Brainfuck program runs unchanged      | yes — `+ - > < . , [ ]` never consult `rptr`  |
| Old `.bff` files still run                  | yes — `0x00`–`0x06` semantics unchanged       |
| Old `.bff` files load in a new build        | yes — same container layout                   |
| New `.bff` files load in an old build       | no — compiler major differs, rejected at load |
| A Brainfuck fragment can be pasted anywhere | yes — that is the point of §2                 |

## 10. Test coverage

The claims in §9 are enforced, not just asserted:

- `brainfuck_programs_are_unaffected_by_the_extension` runs the same program
  with and without `^ v` noise and compares output.
- `tape_and_register_arithmetic_never_merge` checks `{+` stays two
  instructions.
- `focus_family_flushes_around_other_families` checks `^+^` stays three.
- `addr_faults_when_the_head_exceeds_a_byte` checks the fault carries `rptr`
  and `regs`.
- `faults_record_the_loop_frames_they_sit_inside` checks the frame chain.
- `symbols_follow_the_sign_of_the_operand` checks `-d --symbols` renders `<`
  and `}` correctly.

## 11. Future work

Deliberately out of scope for 1.0.0:

- a `select R<n>` form with an operand, if `^` chains prove hot
- register-driven loops, if the store/loop/load dance proves hot
- a wider address space, which would need either a second address register or a
  16-bit mode
- an auto-increment addressing mode, which would make `R3` a real stack pointer

Each of these changes the instruction set and would need its own RFC.
