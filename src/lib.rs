//! bf++ — a superset of Brainfuck, the way C++ is a superset of C. Every
//! Brainfuck program runs unchanged; the extension adds four 8-bit registers
//! beside the tape, on a second axis that Brainfuck's own commands never touch.
//!
//! Source is compiled to a compact bytecode, then executed by a stackless
//! virtual machine.
//!
//! ```
//! use bfpp::{compile, Config, Vm};
//!
//! let code = compile("++++++++[>++++<-]>.").unwrap();
//! let mut vm = Vm::new(code, Config::default());
//! let mut out = Vec::new();
//! vm.run(&mut std::io::empty(), &mut out).unwrap();
//! assert_eq!(out, vec![0x20]);
//! ```
//!
//! Source may span any number of lines. `//` starts a comment that runs to the
//! end of the line; commands inside it are ignored, so brackets in a comment
//! never unbalance the program.

pub mod bytecode;
pub mod compiler;
pub mod debugger;
pub mod fault;
pub mod ffi;
pub mod format;
pub mod native;
pub mod tape;
pub mod vm;

pub use bytecode::{Opcode, decode_at, disassemble, loop_frames_at, scan_loops, verify};
pub use compiler::{Dialect, compile, compile_in, compile_with_spans, compile_with_spans_in};
pub use debugger::{Breakpoint, DebugInfo, Debugger};
pub use fault::Fault;
pub use format::{FormatError, Header, decode, encode};
pub use tape::Tape;
pub use vm::{Config, StepOutcome, Vm, run_source};

use std::fmt;
use std::io;

/// Everything that can go wrong while compiling or running a program.
#[derive(Debug)]
pub enum Error {
    /// A `[` at this byte offset was never closed.
    UnmatchedOpen(usize),
    /// A `]` at this byte offset has no matching `[`.
    UnmatchedClose(usize),
    /// The pointer moved left of cell 0.
    PointerUnderflow,
    /// `:` tried to store a tape address that does not fit in an 8-bit
    /// register. The addressable window is `0..=255`.
    AddressOverflow { head: usize },
    /// `%A` tried to store a tape address that does not fit in a register
    /// pair. The addressable window is `0..=65535`.
    AddressOverflowWide { head: usize },
    /// `max_steps` was reached before the program halted.
    StepLimitExceeded(u64),
    /// An instruction's operand runs past the end of the code.
    TruncatedInstruction(usize),
    /// The byte at this offset is not a known opcode.
    InvalidOpcode { offset: usize, byte: u8 },
    /// A jump points past the end of the code.
    BadJumpTarget { offset: usize, target: u32 },
    /// A `.bff` container failed to decode.
    Format(String),
    /// The program has not been started yet.
    NotRunning,
    /// The underlying reader or writer failed.
    Io(io::Error),
    /// A `%` at this byte offset is not followed by a selector.
    DanglingPrefix(usize),
    /// The byte after `%` is not a selector.
    BadSelector { offset: usize, selector: char },
    /// `%S` was given a call number the host does not implement.
    UnknownSyscall { number: u8 },
    /// A syscall block or buffer would run past the tape's maximum size.
    SyscallBlockOutOfRange { addr: usize },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::UnmatchedOpen(pos) => write!(f, "unmatched '[' at byte {pos}"),
            Error::UnmatchedClose(pos) => write!(f, "unmatched ']' at byte {pos}"),
            Error::PointerUnderflow => write!(f, "tape pointer moved left of cell 0"),
            Error::AddressOverflow { head } => {
                write!(f, "head {head:#06x} does not fit in an 8-bit register")
            }
            Error::AddressOverflowWide { head } => {
                write!(f, "head {head:#06x} does not fit in a 16-bit register pair")
            }
            Error::StepLimitExceeded(limit) => write!(f, "step limit of {limit} reached"),
            Error::TruncatedInstruction(offset) => {
                write!(f, "truncated instruction at byte {offset}")
            }
            Error::InvalidOpcode { offset, byte } => {
                write!(f, "invalid opcode 0x{byte:02x} at byte {offset}")
            }
            Error::BadJumpTarget { offset, target } => {
                write!(f, "jump target {target} out of range at byte {offset}")
            }
            Error::Format(msg) => write!(f, "{msg}"),
            Error::NotRunning => {
                write!(f, "the program is not running; call reset or run first")
            }
            Error::Io(e) => write!(f, "i/o error: {e}"),
            Error::DanglingPrefix(pos) => {
                write!(f, "'%' at byte {pos} is not followed by a selector")
            }
            Error::BadSelector { offset, selector } => {
                write!(f, "'%{selector}' at byte {offset} is not a selector")
            }
            Error::UnknownSyscall { number } => write!(f, "unknown syscall {number}"),
            Error::SyscallBlockOutOfRange { addr } => {
                write!(f, "syscall block at {addr:#06x} runs past the tape")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn run(src: &str, input: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut stdin = Cursor::new(input.to_vec());
        run_source(src, Config::default(), &mut stdin, &mut out).unwrap();
        out
    }

    #[test]
    fn end_to_end_hello() {
        let src = "++++++++[>++++[>++>+++>+++>+<<<<-]>+>+>->>+[<]<-]>>.>---.+++++++..+++.>>.<-.<.+++.------.--------.>>+.>++.";
        assert_eq!(run(src, b""), b"Hello World!\n");
    }

    #[test]
    fn multi_line_with_comments() {
        let src = "\
// print the letter A
// 8 * 8 + 1 = 65
++++++++
[>++++++++<-]
>+.
";
        assert_eq!(run(src, b""), b"A");
    }

    #[test]
    fn comments_may_contain_commands() {
        let src = "\
// [ ] . , > < + - all ignored here
+++.
";
        assert_eq!(run(src, b""), &[3]);
    }

    #[test]
    fn compiled_code_verifies() {
        let code = compile("+[>+<-].").unwrap();
        assert!(verify(&code).is_ok());
    }

    #[test]
    fn disassembly_is_human_readable() {
        let code = compile("+[>+<-].").unwrap();
        let text = disassemble(&code);
        assert!(text.contains("add 1"));
        assert!(text.contains("jz"));
        assert!(text.contains("jnz"));
        assert!(text.contains("out"));
        assert!(text.contains("halt"));
    }
}
