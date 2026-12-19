//! Runtime faults with machine state attached.
//!
//! Brainfuck has no way to catch anything, so a fault always unwinds to the
//! host. There is no "recoverable" versus "fatal" split to make: every fault is
//! the same kind of event, and this type is what the host sees — the error,
//! where it happened, what the machine looked like, and which loop frames it
//! was nested inside.

use std::fmt;

use crate::tape::Tape;
use crate::Error;

/// A runtime fault plus the machine state at the moment it happened.
#[derive(Debug)]
pub struct Fault {
    /// What went wrong.
    pub error: Error,
    /// Byte offset of the instruction that faulted.
    pub pc: usize,
    /// Tape pointer at the fault.
    pub ptr: usize,
    /// Value under the pointer at the fault.
    pub cell: u8,
    /// Instructions executed before the fault.
    pub steps: u64,
    /// Selected register at the fault, `0..=3`.
    pub rptr: u8,
    /// The four registers at the fault.
    pub regs: [u8; 4],
    /// First tape index covered by `tape_window`.
    pub tape_start: usize,
    /// A slice of the tape around the pointer.
    pub tape_window: Vec<u8>,
    /// Loop bodies containing `pc`, outermost first.
    pub frames: Vec<(usize, usize)>,
}

impl Fault {
    /// Capture the machine state alongside `error`.
    pub fn capture(
        error: Error,
        pc: usize,
        tape: &Tape,
        regs: [u8; 4],
        rptr: u8,
        steps: u64,
    ) -> Self {
        let ptr = tape.ptr();
        let start = ptr.saturating_sub(4);
        let end = (ptr + 12).min(tape.len());
        Fault {
            error,
            pc,
            ptr,
            cell: tape.get(),
            steps,
            rptr,
            regs,
            tape_start: start,
            tape_window: tape.cells()[start..end].to_vec(),
            frames: Vec::new(),
        }
    }

    /// Attach the loop frames containing `pc`.
    ///
    /// The VM calls this because it is the only layer holding the code; the
    /// fault itself stays a plain snapshot.
    pub fn with_code(mut self, code: &[u8]) -> Self {
        self.frames = crate::bytecode::loop_frames_at(code, self.pc);
        self
    }

    /// A fault with no machine state, for errors raised before a VM exists.
    pub fn bare(error: Error) -> Self {
        Fault {
            error,
            pc: 0,
            ptr: 0,
            cell: 0,
            steps: 0,
            rptr: 0,
            regs: [0; 4],
            tape_start: 0,
            tape_window: Vec::new(),
            frames: Vec::new(),
        }
    }

    /// Name of the selected register, e.g. `R2`.
    pub fn register_name(&self) -> String {
        format!("R{}", self.rptr)
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}", self.error)?;
        writeln!(
            f,
            "  at pc={:#06x}  ptr={}  cell={:#04x}  steps={}",
            self.pc, self.ptr, self.cell, self.steps
        )?;
        writeln!(
            f,
            "  rptr={}  R0={:02x} R1={:02x} R2={:02x} R3={:02x}",
            self.register_name(),
            self.regs[0],
            self.regs[1],
            self.regs[2],
            self.regs[3]
        )?;
        if !self.tape_window.is_empty() {
            let hex = self
                .tape_window
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ");
            writeln!(
                f,
                "  tape[{:#06x}..{:#06x}] = {}",
                self.tape_start,
                self.tape_start + self.tape_window.len(),
                hex
            )?;
            let offset = self.ptr.saturating_sub(self.tape_start);
            if offset < self.tape_window.len() {
                let pad = " ".repeat(offset * 3);
                writeln!(f, "  {pad}^ ptr -> {:#04x}", self.cell)?;
            }
        }
        // A stackless machine has no call stack; the loop nesting chain is the
        // honest equivalent, so print it as the backtrace.
        for (depth, (start, end)) in self.frames.iter().enumerate() {
            let pad = " ".repeat(2 + depth * 2);
            writeln!(f, "{pad}in loop {start:04x}..{end:04x}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Fault {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_records_pointer_and_window() {
        let mut tape = Tape::new(32);
        tape.move_ptr(6).unwrap();
        tape.set(0x2a);

        let fault = Fault::capture(Error::PointerUnderflow, 0x10, &tape, [1, 2, 3, 4], 2, 7);
        assert_eq!(fault.pc, 0x10);
        assert_eq!(fault.ptr, 6);
        assert_eq!(fault.cell, 0x2a);
        assert_eq!(fault.steps, 7);
        assert_eq!(fault.rptr, 2);
        assert_eq!(fault.regs, [1, 2, 3, 4]);
        assert_eq!(fault.tape_start, 2);
        assert_eq!(fault.tape_window.len(), 16);
        assert_eq!(fault.tape_window[4], 0x2a);
    }

    #[test]
    fn display_shows_pc_and_tape() {
        let mut tape = Tape::new(16);
        tape.set(0x41);
        let fault = Fault::capture(Error::PointerUnderflow, 0x0005, &tape, [0; 4], 0, 3);
        let text = fault.to_string();
        assert!(text.contains("pc=0x0005"), "{text}");
        assert!(text.contains("ptr=0"), "{text}");
        assert!(text.contains("cell=0x41"), "{text}");
        assert!(text.contains("tape["), "{text}");
        assert!(text.contains("^ ptr"), "{text}");
    }

    #[test]
    fn display_shows_the_register_file() {
        let tape = Tape::new(4);
        let fault = Fault::capture(Error::PointerUnderflow, 0, &tape, [0x11, 0x22, 0, 0], 1, 1);
        let text = fault.to_string();
        assert!(text.contains("rptr=R1"), "{text}");
        assert!(text.contains("R0=11 R1=22 R2=00 R3=00"), "{text}");
    }

    #[test]
    fn display_prints_the_loop_chain_as_a_backtrace() {
        let code = crate::compile("+[>+[<-]<-]").unwrap();
        let ranges = crate::bytecode::scan_loops(&code);
        let fault = Fault::capture(
            Error::PointerUnderflow,
            ranges[1].0,
            &Tape::new(4),
            [0; 4],
            0,
            1,
        )
        .with_code(&code);
        let text = fault.to_string();
        assert_eq!(fault.frames.len(), 2);
        assert!(text.contains("in loop"), "{text}");
        assert!(text.contains(&format!("{:04x}", ranges[0].0)), "{text}");
    }

    #[test]
    fn bare_has_no_window() {
        let fault = Fault::bare(Error::UnmatchedOpen(3));
        assert!(fault.tape_window.is_empty());
        assert_eq!(fault.pc, 0);
        assert_eq!(fault.regs, [0; 4]);
        assert!(fault.frames.is_empty());
    }
}
