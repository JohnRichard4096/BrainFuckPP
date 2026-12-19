# API reference

Every public type, field and function in the `bfpp` crate, plus the C ABI. For
the guided tour, see [embedding](embedding.md).

## Crate layout

| Module           | Contents                                                     |
| ---------------- | ------------------------------------------------------------ |
| `bfpp::bytecode` | opcodes, encoding helpers, verifier, disassembler, loop scan |
| `bfpp::compiler` | source → bytecode                                            |
| `bfpp::vm`       | the machine, `Config`, `StepOutcome`                         |
| `bfpp::tape`     | the growable cell tape                                       |
| `bfpp::fault`    | `Fault`: error plus machine state                            |
| `bfpp::format`   | `.bff` header, encode, decode, CRC-32                        |
| `bfpp::debugger` | headless debugger core                                       |
| `bfpp::ffi`      | the C ABI                                                    |

Re-exported at the crate root:

```rust
pub use bytecode::{decode_at, disassemble, loop_frames_at, scan_loops, verify, Opcode};
pub use compiler::{Dialect, compile, compile_in, compile_with_spans, compile_with_spans_in};
pub use debugger::{Breakpoint, DebugInfo, Debugger};
pub use fault::Fault;
pub use format::{decode, encode, encode_with_version, FormatError, Header};
pub use tape::Tape;
pub use vm::{run_source, run_source_in, Config, StepOutcome, Vm};
```

## `bfpp::Error`

Everything that can go wrong while compiling or running.

```rust
pub enum Error {
    UnmatchedOpen(usize),
    UnmatchedClose(usize),
    PointerUnderflow,
    AddressOverflow { head: usize },
    AddressOverflowWide { head: usize },
    StepLimitExceeded(u64),
    TruncatedInstruction(usize),
    InvalidOpcode { offset: usize, byte: u8 },
    BadJumpTarget { offset: usize, target: u32 },
    Format(String),
    NotRunning,
    Io(io::Error),
    DanglingPrefix(usize),
    BadSelector { offset: usize, selector: char },
    UnknownSyscall { number: u8 },
    SyscallBlockOutOfRange { addr: usize },
}
```

| Variant                            | Raised when                                               |
| ---------------------------------- | --------------------------------------------------------- |
| `UnmatchedOpen(pos)`               | a `[` at source byte `pos` was never closed               |
| `UnmatchedClose(pos)`              | a `]` at source byte `pos` has no matching `[`            |
| `PointerUnderflow`                 | `<` on cell 0                                             |
| `AddressOverflow { head }`         | `:` with `head > 255`; the address does not fit in 8 bits |
| `AddressOverflowWide { head }`     | `%A` with `head > 65535`; a pair holds only 16 bits       |
| `StepLimitExceeded(limit)`         | `Config::max_steps` reached                               |
| `TruncatedInstruction(offset)`     | an operand runs past the end of the code                  |
| `InvalidOpcode { offset, byte }`   | the byte is not a known opcode                            |
| `BadJumpTarget { offset, target }` | a jump points past the end of the code                    |
| `Format(msg)`                      | a `.bff` container failed to decode                       |
| `NotRunning`                       | the debugger was asked to continue before `start`         |
| `Io(e)`                            | the reader or writer failed                               |
| `DanglingPrefix(pos)`              | a `%` at source byte `pos` has no selector after it       |
| `BadSelector { offset, selector }` | the byte after `%` is not one of `& \| ~ ^ < > S I A L W` |
| `UnknownSyscall { number }`        | `%S` with a call number the host does not implement       |
| `SyscallBlockOutOfRange { addr }`  | a syscall block or buffer would pass cell 65535           |

`Error` implements `Display`, `std::error::Error`, and `From<io::Error>`.

## `bfpp::bytecode`

### `Opcode`

```rust
#[repr(u8)]
pub enum Opcode {
    Halt = 0x00, Add = 0x01, Move = 0x02, Out = 0x03,
    In = 0x04, Jz = 0x05, Jnz = 0x06,
    Radd = 0x07, Up = 0x08, Down = 0x09,
    Load = 0x0A, Store = 0x0B, Addr = 0x0C, Ind = 0x0D,
    And = 0x0E, Or = 0x0F, Not = 0x10, Xor = 0x11,
    Shl = 0x12, Shr = 0x13, Syscall = 0x14,
    Indw = 0x15, Addrw = 0x16, Loadw = 0x17, Storew = 0x18,
}
```

| Method                                          | Returns                                     |
| ----------------------------------------------- | ------------------------------------------- |
| `from_byte(byte) -> Option<Self>`               | decode, or `None`                           |
| `has_operand(self) -> bool`                     | true for `Add`, `Move`, `Jz`, `Jnz`, `Radd` |
| `size(self) -> usize`                           | 5 with an operand, 1 without                |
| `name(self) -> &'static str`                    | mnemonic, e.g. `"radd"`                     |
| `symbol(self, operand) -> Option<&'static str>` | source symbol, `None` for `halt`            |

`symbol` picks between the two spellings of a signed opcode: `+`/`-`, `>`/`<`,
`{`/`}`. The `%` tokens are single symbols, so `%&` comes back whole rather than
as `%` plus `&`.

### Constants

| Constant             | Value |
| -------------------- | ----- |
| `OPERAND_SIZE`       | 4     |
| `OPERAND_INSTR_SIZE` | 5     |

### Functions

| Function                                                      | Effect                                        |
| ------------------------------------------------------------- | --------------------------------------------- |
| `emit(code, op, operand) -> usize`                            | append an instruction, return its offset      |
| `patch(code, operand_pos, value)`                             | overwrite an operand in place                 |
| `read_u32(code, pos) -> Option<u32>`                          | little-endian read                            |
| `read_i32(code, pos) -> Option<i32>`                          | little-endian read, signed                    |
| `verify(code) -> Result<(), Error>`                           | reject what the VM could not run              |
| `decode_at(code, pc) -> Option<(Opcode, Option<u32>, usize)>` | opcode, operand, next pc                      |
| `scan_loops(code) -> Vec<(usize, usize)>`                     | every loop body, `[jz+5, jnz)`, address order |
| `loop_frames_at(code, pc) -> Vec<(usize, usize)>`             | loop bodies containing `pc`, outermost first  |
| `disassemble(code) -> String`                                 | mnemonic listing, one instruction per line    |

`verify` checks opcode validity, operand truncation, and jump targets. It does
not check `ind`, which has no static target.

## `bfpp::compiler`

```rust
pub fn compile(source: &str) -> Result<Vec<u8>, Error>;
pub fn compile_in(source: &str, dialect: Dialect) -> Result<Vec<u8>, Error>;
pub fn compile_with_spans(source: &str) -> Result<(Vec<u8>, Vec<usize>), Error>;
pub fn compile_with_spans_in(
    source: &str,
    dialect: Dialect,
) -> Result<(Vec<u8>, Vec<usize>), Error>;
```

`compile_with_spans` also returns, for every emitted instruction, the byte
offset in the source it came from. The debugger uses it for `list`. The two
vectors are parallel: `spans[n]` is the source offset of the `n`-th instruction
in `code`.

### `Dialect`

```rust
pub enum Dialect {
    Bfpp,       // default: all twenty-eight symbols
    Brainfuck,  // plain Brainfuck: extension tokens are dropped
}
```

In `Brainfuck`, every extension token is consumed and dropped, so the bytecode
uses only opcodes `0x00`–`0x06`. A `%` token is dropped whole, and `//` still
swallows its line — comments are lexical, not semantic. A stray `%` is noise
rather than an error in this dialect.

## `bfpp::vm`

### `Config`

```rust
pub struct Config {
    pub tape_size: usize,        // default 30_000
    pub max_steps: Option<u64>,  // default None
    pub eof_clears_cell: bool,   // default true
}
```

`Config` implements `Default` and `Clone`.

### `StepOutcome`

```rust
pub enum StepOutcome { Continue, Halted }
```

### `Vm`

| Method                          | Effect                                             |
| ------------------------------- | -------------------------------------------------- |
| `new(code, config)`             | build a machine                                    |
| `step(&mut input, &mut output)` | execute one instruction                            |
| `run(&mut input, &mut output)`  | execute until halt                                 |
| `reset()`                       | pc 0, fresh tape, zeroed registers, input re-armed |
| `pc()`                          | next instruction offset                            |
| `code()`                        | the bytecode                                       |
| `tape()`                        | the tape                                           |
| `regs() -> [u8; 4]`             | the four registers                                 |
| `rptr() -> u8`                  | selected register, `0..=3`                         |
| `focused() -> u8`               | value the current instruction would act on         |
| `steps()`                       | instructions executed                              |
| `config()`                      | the configuration in use                           |
| `exit_code() -> Option<u8>`     | status handed over by `%S` number 0, if any        |

`REGISTER_COUNT` is `4`, `MAX_TAPE` is `65536`, and `SYSCALL_BLOCK_SIZE` is `8`.

### `run_source`

```rust
pub fn run_source<R: Read, W: Write>(
    source: &str,
    config: Config,
    input: &mut R,
    output: &mut W,
) -> Result<u64, Fault>;
```

Compile and run in one call, returning the step count.

```rust
pub fn run_source_in<R: Read, W: Write>(
    source: &str,
    dialect: Dialect,
    config: Config,
    input: &mut R,
    output: &mut W,
) -> Result<u64, Fault>;
```

`run_source_in` is the same with an explicit dialect.

## `bfpp::tape`

| Method                                 | Effect                                                       |
| -------------------------------------- | ------------------------------------------------------------ |
| `new(size)`                            | allocate at least one cell                                   |
| `get()` / `set(v)`                     | read / write the current cell                                |
| `add(delta)`                           | add, wrapping at 8 bits                                      |
| `move_ptr(delta) -> Result<(), Error>` | relative move, growing right; `PointerUnderflow` on the left |
| `jump_to(target)`                      | absolute move, growing right; used by `ind`                  |
| `ptr()`                                | head index                                                   |
| `len()` / `is_empty()`                 | allocation size                                              |
| `cells()`                              | read-only view of the whole tape                             |

## `bfpp::fault`

```rust
pub struct Fault {
    pub error: Error,
    pub pc: usize,
    pub ptr: usize,
    pub cell: u8,
    pub steps: u64,
    pub rptr: u8,
    pub regs: [u8; 4],
    pub tape_start: usize,
    pub tape_window: Vec<u8>,
    pub frames: Vec<(usize, usize)>,
}
```

| Method                                        | Effect                                 |
| --------------------------------------------- | -------------------------------------- |
| `capture(error, pc, tape, regs, rptr, steps)` | snapshot the machine                   |
| `with_code(code)`                             | attach the loop frames containing `pc` |
| `bare(error)`                                 | a fault with no machine state          |
| `register_name()`                             | `"R0"` … `"R3"`                        |

`Display` renders the error, the pc/ptr/cell/steps line, the register file, the
tape window with a `^` marker, and any loop frames.

## `bfpp::format`

| Item                                                      | Value / effect                                   |
| --------------------------------------------------------- | ------------------------------------------------ |
| `MAGIC`                                                   | `b"BFC\0"`                                       |
| `FORMAT_VERSION`                                          | `2`                                              |
| `COMPILER_NAME`                                           | `"bf++"`                                         |
| `NAME_FIELD`                                              | `16`                                             |
| `HEADER_SIZE`                                             | `36`                                             |
| `compiler_version()`                                      | `(major, minor, patch)` from `CARGO_PKG_VERSION` |
| `crc32(data)`                                             | CRC-32                                           |
| `encode(code) -> Vec<u8>`                                 | bytecode → `.bff`, claiming `FORMAT_VERSION`     |
| `encode_with_version(code, version) -> Vec<u8>`           | the same, claiming a specific format version     |
| `decode(bytes) -> Result<(Header, Vec<u8>), FormatError>` | `.bff` → header and bytecode                     |

`encode_with_version` is only for lowering the claim, and only when the
bytecode really is a subset of that version's instruction set. `bfppc --compat`
uses it to write `1`, since a Brainfuck-dialect program emits nothing past
`0x06`.

### `Header`

```rust
pub struct Header {
    pub format_version: u16,
    pub compiler_name: String,
    pub compiler_version: (u16, u16, u16),
    pub code_len: u32,
    pub code_crc: u32,
}
```

### `FormatError`

| Variant                                    | Meaning                           |
| ------------------------------------------ | --------------------------------- |
| `TooShort(len)`                            | fewer bytes than a header         |
| `BadMagic([u8; 4])`                        | first four bytes are not `BFC\0`  |
| `UnsupportedFormat { found, supported }`   | newer container format            |
| `ForeignCompiler(String)`                  | header names a different compiler |
| `IncompatibleCompiler { found, expected }` | compiler major differs            |
| `LengthMismatch { declared, actual }`      | declared length ≠ file size       |
| `ChecksumMismatch { declared, computed }`  | CRC-32 mismatch                   |

## `bfpp::debugger`

### `Debugger`

| Method                                             | Effect                                                  |
| -------------------------------------------------- | ------------------------------------------------------- |
| `from_source(src, config)`                         | compile with spans, build                               |
| `from_source_in(src, dialect, config)`             | the same, in a specific dialect                         |
| `from_bytecode(bytes, config)`                     | decode a `.bff`, build                                  |
| `new(code, spans, source, config)`                 | build from parts                                        |
| `reset()`                                          | rewind, clear buffers and registers                     |
| `start()`                                          | rewind, mark started, stop before the first instruction |
| `step()`                                           | one instruction                                         |
| `run()`                                            | restart and run to a breakpoint or exit                 |
| `continue_exec()`                                  | resume                                                  |
| `set_breakpoint(addr) -> Result<u32, String>`      | returns the id                                          |
| `delete_breakpoint(id) -> Result<(), String>`      | remove one                                              |
| `clear_breakpoints()`                              | remove all                                              |
| `set_temp_breakpoint(addr)`                        | one-shot stop, used by `next`                           |
| `feed_input(bytes)`                                | queue `,` input                                         |
| `info() -> DebugInfo`                              | snapshot, buffers copied                                |
| `span_at(pc) -> Option<usize>`                     | source offset for an instruction                        |
| `code()` / `pc()` / `ptr()` / `cell()` / `steps()` | machine state                                           |
| `tape()` / `tape_len()`                            | the tape                                                |
| `regs()` / `rptr()` / `focused()`                  | the register axis                                       |
| `halted()` / `started()`                           | run state                                               |
| `breakpoints()` / `breakpoint_count()`             | breakpoint list                                         |
| `loop_ranges()`                                    | loop bodies, address order                              |
| `spans()` / `source()`                             | debug info                                              |
| `stdout()` / `stderr()`                            | borrow the buffers                                      |
| `take_stdout()` / `take_stderr()`                  | drain the buffers                                       |
| `last_error()`                                     | last fault text                                         |

### `DebugInfo`

```rust
pub struct DebugInfo {
    pub pc: usize,
    pub ptr: usize,
    pub cell: u8,
    pub steps: u64,
    pub tape_len: usize,
    pub rptr: u8,
    pub regs: [u8; 4],
    pub halted: bool,
    pub started: bool,
    pub breakpoint_count: usize,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub error: Option<String>,
}
```

`DebugInfo` implements `Default` and `Clone`. The buffers are copies, so the
snapshot stays valid after the debugger moves on.

### `Breakpoint`

```rust
pub struct Breakpoint {
    pub id: u32,
    pub addr: usize,
    pub enabled: bool,
}
```

## C ABI

Header: `include/bfpp.h`. Link against `libbfpp.so` or `libbfpp.a`.

### `BfppDebugInfo`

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
    const uint8_t *stdout_data;
    size_t   stdout_len;
    const uint8_t *stderr_data;
    size_t   stderr_len;
    const char *error;
} BfppDebugInfo;
```

`stdout_data` and `stderr_data` borrow the debugger's internal buffers. They
stay valid until the next call that mutates the debugger, or until
`bfpp_debugger_free`. Copy what you need before then.

### Functions

| Function                                       | Returns                      |
| ---------------------------------------------- | ---------------------------- |
| `bfpp_debugger_new(src, len, &err)`            | handle, or `NULL`            |
| `bfpp_debugger_from_bytecode(data, len, &err)` | handle, or `NULL`            |
| `bfpp_debugger_free(dbg)`                      | —                            |
| `bfpp_debugger_reset(dbg)`                     | `0` / `-1`                   |
| `bfpp_debugger_step(dbg)`                      | `0` / `-1`                   |
| `bfpp_debugger_run(dbg)`                       | `0` / `-1`                   |
| `bfpp_debugger_continue(dbg)`                  | `0` / `-1`                   |
| `bfpp_debugger_set_breakpoint(dbg, addr)`      | `0` / `-1`                   |
| `bfpp_debugger_clear_breakpoints(dbg)`         | `0` / `-1`                   |
| `bfpp_debugger_feed_input(dbg, data, len)`     | `0` / `-1`                   |
| `bfpp_debugger_info(dbg)`                      | `BfppDebugInfo` by value     |
| `bfpp_last_error()`                            | `const char *`, thread-local |
| `bfpp_string_free(text)`                       | —                            |
| `bfpp_cstr_to_string(text)`                    | freshly allocated copy       |

Every entry point is null-safe: a null handle is an error, never a crash.
Failures land in `bfpp_last_error()` and in the `error` field of the next
`bfpp_debugger_info`.

## See also

- [embedding](embedding.md) — the same API, by example
- [format](format.md) — the bytecode these types describe
- [CHANGELOG](../CHANGELOG.md) — why the extension looks like this
