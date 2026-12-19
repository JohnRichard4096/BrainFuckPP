# Embedding

The debugger is a library first. `bfpp::Debugger` is the headless core: it
captures program output into an internal buffer instead of writing to the
terminal. The REPL and the C ABI both drive it.

This page is the guided tour. For every type, field and function, see
[api](api.md).

## Rust

```rust
use bfpp::{Config, Debugger};

fn main() -> Result<(), bfpp::Error> {
    // Accumulate 65 in R1, store it to the tape, print it.
    let src = format!("^{}*v.", "{".repeat(65));
    let mut dbg = Debugger::from_source(&src, Config::default())?;
    dbg.run()?;

    let info = dbg.info();
    assert_eq!(info.stdout, b"A");
    assert_eq!(info.regs, [0, 65, 0, 0]);
    assert_eq!(info.rptr, 0);
    Ok(())
}
```

### Core API

| Method                                   | Effect                                                  |
| ---------------------------------------- | ------------------------------------------------------- |
| `Debugger::from_source(src, config)`     | compile and build                                       |
| `Debugger::from_bytecode(bytes, config)` | load a `.bff`                                           |
| `reset()`                                | rewind, clear buffers and registers                     |
| `start()`                                | rewind, mark started, stop before the first instruction |
| `step()`                                 | one instruction                                         |
| `run()`                                  | restart and run                                         |
| `continue_exec()`                        | resume                                                  |
| `set_breakpoint(addr)`                   | returns the breakpoint id                               |
| `delete_breakpoint(id)`                  | remove one                                              |
| `clear_breakpoints()`                    | remove all                                              |
| `feed_input(bytes)`                      | queue `,` input                                         |
| `info()`                                 | snapshot, buffers copied                                |
| `stdout()` / `stderr()`                  | borrow the buffers                                      |
| `take_stdout()` / `take_stderr()`        | drain the buffers                                       |

`step()` returns `StepOutcome::Continue` or `StepOutcome::Halted`. `run()` is a
loop over it.

### Reading machine state

Both axes are exposed, because the extension makes the vertical one
load-bearing:

| Accessor                 | Meaning                                        |
| ------------------------ | ---------------------------------------------- |
| `pc()`                   | byte offset of the next instruction            |
| `ptr()` / `cell()`       | tape head and the value under it               |
| `tape()` / `tape_len()`  | the tape itself                                |
| `regs()`                 | `[u8; 4]`, the four registers                  |
| `rptr()`                 | selected register, `0..=3`                     |
| `focused()`              | the value the current instruction would act on |
| `steps()`                | instructions executed                          |
| `halted()` / `started()` | run state                                      |

`focused()` is the tape cell when the head is selected and the register value
otherwise — handy when you want "what would `{` or `+` touch right now" without
reimplementing the rule.

### Faults

`step()` and `run()` return `Result<_, Fault>`. A `Fault` carries the error plus
the machine state at the moment it happened: `pc`, `ptr`, `cell`, `steps`,
`rptr`, `regs`, a window of the tape around the pointer, and the loop frames
containing the pc. Its `Display` renders all of it:

```
head 0x012c does not fit in an 8-bit register
  at pc=0x0006  ptr=300  cell=0x00  steps=3
  rptr=R1  R0=00 R1=00 R2=00 R3=00
  tape[0x0128..0x0138] = 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00
              ^ ptr -> 0x00
```

Through the C ABI the same text comes back from `bfpp_last_error()`.

There is no recoverable-versus-fatal distinction: every fault unwinds to the
host, and the faulting instruction is not retired, so `pc` still points at it.

## C and other languages

`cargo build --release` produces `libbfpp.so` and `libbfpp.a`; the header is
`include/bfpp.h`.

Release archives ship the **shared** library only (`libbfpp.so`,
`libbfpp.dylib`, or `bfpp.dll` plus its import library). The static archive
bundles the whole Rust standard library and lands around 50 MB per target, so
static linking is a from-source build rather than a download.

```c
#include "bfpp.h"

BfppDebugger *dbg = bfpp_debugger_new((const uint8_t *)src, strlen(src), &err);
bfpp_debugger_run(dbg);
BfppDebugInfo info = bfpp_debugger_info(dbg);
fwrite(info.stdout_data, 1, info.stdout_len, stdout);
printf("rptr=R%u regs=%02x %02x %02x %02x\n",
       info.rptr, info.regs[0], info.regs[1], info.regs[2], info.regs[3]);
bfpp_debugger_free(dbg);
```

### Functions

| Function                                       | Effect                      |
| ---------------------------------------------- | --------------------------- |
| `bfpp_debugger_new(src, len, &err)`            | build from source           |
| `bfpp_debugger_from_bytecode(data, len, &err)` | build from a `.bff`         |
| `bfpp_debugger_free(dbg)`                      | release the handle          |
| `bfpp_debugger_reset(dbg)`                     | rewind, clear buffers       |
| `bfpp_debugger_step(dbg)`                      | one instruction             |
| `bfpp_debugger_run(dbg)`                       | restart and run             |
| `bfpp_debugger_continue(dbg)`                  | resume                      |
| `bfpp_debugger_set_breakpoint(dbg, addr)`      | set a breakpoint            |
| `bfpp_debugger_clear_breakpoints(dbg)`         | drop them all               |
| `bfpp_debugger_feed_input(dbg, data, len)`     | queue `,` input             |
| `bfpp_debugger_info(dbg)`                      | snapshot, buffers included  |
| `bfpp_last_error()`                            | last failure on this thread |
| `bfpp_string_free(s)`                          | free a returned string      |

### BfppDebugInfo

```c
typedef struct {
    uint32_t pc;
    uint32_t ptr;
    uint8_t  cell;
    uint64_t steps;
    uint32_t tape_len;
    uint8_t  rptr;        /* selected register, 0..=3 */
    uint8_t  regs[4];     /* the four orthogonal registers */
    uint8_t  halted;
    uint8_t  started;
    uint32_t breakpoint_count;
    const uint8_t *stdout_data;  size_t stdout_len;
    const uint8_t *stderr_data;  size_t stderr_len;
    const char    *error;
} BfppDebugInfo;
```

`stdout_data` and `stderr_data` borrow the debugger's internal buffers. They
stay valid until the next call that mutates the debugger, or until
`bfpp_debugger_free`. Copy what you need before then.

### Error handling

Every entry point is null-safe and returns `0` / `-1`. Failures land in
`bfpp_last_error()` (thread-local) and in the `error` field of the next
`bfpp_debugger_info`.

## Examples

- `examples/embed.rs` — Rust, direct
- `examples/embed_ffi.rs` — Rust, through the C ABI
- `examples/embed.c` — C

All three print `A` by accumulating in a register, so they exercise the
extension rather than plain Brainfuck.

Build the C example:

```sh
cargo build --release
cc examples/embed.c -Iinclude -Ltarget/release -lbfpp -o /tmp/embed
LD_LIBRARY_PATH=target/release /tmp/embed
```

## See also

- [api](api.md) — the full reference
- [bfppdbg](bfppdbg.md) — the REPL built on this core
- [format](format.md) — the bytecode the debugger walks
