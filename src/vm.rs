//! The bytecode virtual machine.
//!
//! Two orthogonal state axes: a tape with a movable head, and four 8-bit
//! registers with a movable selector. `> <` and `+ - . , [ ]` only ever touch
//! the tape; `^ v` and `{ }` only ever touch the register file. The four bridge
//! instructions `@ * : !` are the only place the two axes meet, and they never
//! move the selector — focus changes only on `^` and `v`.

use std::io::{self, Read, Write};

use crate::Error;
use crate::bytecode::{self, Opcode};
use crate::fault::Fault;
use crate::tape::Tape;

/// How many orthogonal registers the machine has.
pub const REGISTER_COUNT: u8 = 4;

/// Largest tape the machine will grow to. A 16-bit address cannot reach past
/// it, so growing further would only hide bugs.
pub const MAX_TAPE: usize = 1 << 16;

/// Bytes a syscall argument block occupies: status, then three 16-bit args.
pub const SYSCALL_BLOCK_SIZE: usize = 8;

/// Tunables for a run.
#[derive(Debug, Clone)]
pub struct Config {
    /// Initial number of cells. The tape grows on demand to the right.
    pub tape_size: usize,
    /// Hard cap on executed instructions. `None` means "run until it stops".
    pub max_steps: Option<u64>,
    /// On EOF, zero the current cell (the common convention) instead of
    /// leaving it untouched.
    pub eof_clears_cell: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            tape_size: 30_000,
            max_steps: None,
            eof_clears_cell: true,
        }
    }
}

/// What happened when a single instruction was executed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
    /// The instruction ran and more remain.
    Continue,
    /// The program halted: a `halt` opcode, or the pc ran off the end.
    Halted,
}

/// A machine instance bound to one chunk of bytecode.
pub struct Vm {
    code: Vec<u8>,
    tape: Tape,
    pc: usize,
    steps: u64,
    config: Config,
    eof: bool,
    /// The four orthogonal registers, `R0..R3`.
    regs: [u8; 4],
    /// Which register `{ } @ * : !` act on.
    rptr: u8,
    /// Status handed to `%S` number 0, once the program has exited.
    exit_code: Option<u8>,
}

impl Vm {
    pub fn new(code: Vec<u8>, config: Config) -> Self {
        let tape = Tape::new(config.tape_size);
        Vm {
            code,
            tape,
            pc: 0,
            steps: 0,
            config,
            eof: false,
            regs: [0; 4],
            rptr: 0,
            exit_code: None,
        }
    }

    /// Instructions executed so far.
    pub fn steps(&self) -> u64 {
        self.steps
    }

    /// The tape, for inspection after a run.
    pub fn tape(&self) -> &Tape {
        &self.tape
    }

    /// The register file.
    pub fn regs(&self) -> [u8; 4] {
        self.regs
    }

    /// The selected register, `0..=3`.
    pub fn rptr(&self) -> u8 {
        self.rptr
    }

    /// The status the program passed to `%S` number 0, if it exited that way.
    pub fn exit_code(&self) -> Option<u8> {
        self.exit_code
    }

    /// The even-aligned register pair selected by `rptr`, little-endian.
    ///
    /// The pair is keyed on the even base, so `%I` and `%A` mean the same thing
    /// whether `rptr` is 0 or 1, 2 or 3.
    fn pair(&self) -> u16 {
        let base = (self.rptr & !1) as usize;
        u16::from_le_bytes([self.regs[base], self.regs[base | 1]])
    }

    fn set_pair(&mut self, value: u16) {
        let base = (self.rptr & !1) as usize;
        let bytes = value.to_le_bytes();
        self.regs[base] = bytes[0];
        self.regs[base | 1] = bytes[1];
    }

    /// The value the current instruction would act on: the tape cell when the
    /// head is selected, the register otherwise.
    pub fn focused(&self) -> u8 {
        self.regs[self.rptr as usize]
    }

    /// Program counter, i.e. the byte offset of the next instruction.
    pub fn pc(&self) -> usize {
        self.pc
    }

    /// The bytecode being executed.
    pub fn code(&self) -> &[u8] {
        &self.code
    }

    /// The configuration this machine was built with.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Rewind to the start: fresh tape, pc 0, no steps, input re-armed.
    pub fn reset(&mut self) {
        self.pc = 0;
        self.steps = 0;
        self.eof = false;
        self.tape = Tape::new(self.config.tape_size);
        self.regs = [0; 4];
        self.rptr = 0;
        self.exit_code = None;
    }

    /// Execute exactly one instruction.
    ///
    /// Output is flushed after every `.` so interactive programs behave
    /// sensibly when the writer is a terminal.
    pub fn step<R: Read, W: Write>(
        &mut self,
        input: &mut R,
        output: &mut W,
    ) -> Result<StepOutcome, Fault> {
        if let Some(limit) = self.config.max_steps
            && self.steps >= limit
        {
            return Err(self.fault(Error::StepLimitExceeded(limit)));
        }
        self.steps += 1;

        let byte = match self.code.get(self.pc) {
            Some(&b) => b,
            // Falling off the end is a normal halt.
            None => return Ok(StepOutcome::Halted),
        };
        let op = Opcode::from_byte(byte).ok_or_else(|| {
            self.fault(Error::InvalidOpcode {
                offset: self.pc,
                byte,
            })
        })?;

        match op {
            Opcode::Halt => return Ok(StepOutcome::Halted),

            Opcode::Add => {
                let delta = self.operand_i32()?;
                self.tape.add(delta);
                self.pc += bytecode::OPERAND_INSTR_SIZE;
            }

            Opcode::Move => {
                let delta = self.operand_i32()?;
                if let Err(e) = self.tape.move_ptr(delta as isize) {
                    return Err(self.fault(e));
                }
                self.pc += bytecode::OPERAND_INSTR_SIZE;
            }

            Opcode::Out => {
                if let Err(e) = output.write_all(&[self.tape.get()]) {
                    return Err(self.fault(Error::Io(e)));
                }
                if let Err(e) = output.flush() {
                    return Err(self.fault(Error::Io(e)));
                }
                self.pc += 1;
            }

            Opcode::In => {
                let byte = if self.eof {
                    None
                } else {
                    match read_one(input) {
                        Ok(Some(b)) => Some(b),
                        Ok(None) => {
                            self.eof = true;
                            None
                        }
                        Err(e) => return Err(self.fault(Error::Io(e))),
                    }
                };
                match byte {
                    Some(b) => self.tape.set(b),
                    None if self.config.eof_clears_cell => self.tape.set(0),
                    None => {}
                }
                self.pc += 1;
            }

            Opcode::Jz => {
                let target = self.operand_u32()? as usize;
                self.check_target(target)?;
                if self.tape.get() == 0 {
                    self.pc = target;
                } else {
                    self.pc += bytecode::OPERAND_INSTR_SIZE;
                }
            }

            Opcode::Jnz => {
                let target = self.operand_u32()? as usize;
                self.check_target(target)?;
                if self.tape.get() != 0 {
                    self.pc = target;
                } else {
                    self.pc += bytecode::OPERAND_INSTR_SIZE;
                }
            }

            Opcode::Radd => {
                let delta = self.operand_i32()?;
                let slot = &mut self.regs[self.rptr as usize];
                *slot = slot.wrapping_add(delta as u8);
                self.pc += bytecode::OPERAND_INSTR_SIZE;
            }

            Opcode::Up => {
                self.rptr = (self.rptr + 1) % REGISTER_COUNT;
                self.pc += 1;
            }

            Opcode::Down => {
                self.rptr = (self.rptr + REGISTER_COUNT - 1) % REGISTER_COUNT;
                self.pc += 1;
            }

            Opcode::Load => {
                self.regs[self.rptr as usize] = self.tape.get();
                self.pc += 1;
            }

            Opcode::Store => {
                self.tape.set(self.regs[self.rptr as usize]);
                self.pc += 1;
            }

            Opcode::Addr => {
                let head = self.tape.ptr();
                if head > u8::MAX as usize {
                    return Err(self.fault(Error::AddressOverflow { head }));
                }
                self.regs[self.rptr as usize] = head as u8;
                self.pc += 1;
            }

            Opcode::Ind => {
                let target = self.regs[self.rptr as usize] as usize;
                self.tape.jump_to(target);
                self.pc += 1;
            }

            Opcode::And => {
                let sibling = self.regs[(self.rptr ^ 1) as usize];
                self.regs[self.rptr as usize] &= sibling;
                self.pc += 1;
            }

            Opcode::Or => {
                let sibling = self.regs[(self.rptr ^ 1) as usize];
                self.regs[self.rptr as usize] |= sibling;
                self.pc += 1;
            }

            Opcode::Xor => {
                let sibling = self.regs[(self.rptr ^ 1) as usize];
                self.regs[self.rptr as usize] ^= sibling;
                self.pc += 1;
            }

            Opcode::Not => {
                self.regs[self.rptr as usize] = !self.regs[self.rptr as usize];
                self.pc += 1;
            }

            Opcode::Shl => {
                let count = self.regs[(self.rptr ^ 1) as usize];
                let value = self.regs[self.rptr as usize];
                // A count of 8 or more shifts every bit out. Wrapping modulo 8
                // would make `shl 8` the identity, which is not a shift.
                self.regs[self.rptr as usize] = if count >= 8 { 0 } else { value << count };
                self.pc += 1;
            }

            Opcode::Shr => {
                let count = self.regs[(self.rptr ^ 1) as usize];
                let value = self.regs[self.rptr as usize];
                self.regs[self.rptr as usize] = if count >= 8 { 0 } else { value >> count };
                self.pc += 1;
            }

            Opcode::Indw => {
                let target = self.pair() as usize;
                self.tape.jump_to(target);
                self.pc += 1;
            }

            Opcode::Addrw => {
                let head = self.tape.ptr();
                if head > u16::MAX as usize {
                    return Err(self.fault(Error::AddressOverflowWide { head }));
                }
                self.set_pair(head as u16);
                self.pc += 1;
            }

            Opcode::Loadw => {
                let head = self.tape.ptr();
                self.tape.ensure(head + 2);
                let low = self.tape.read_at(head);
                let high = self.tape.read_at(head + 1);
                self.set_pair(u16::from_le_bytes([low, high]));
                self.pc += 1;
            }

            Opcode::Storew => {
                let head = self.tape.ptr();
                let bytes = self.pair().to_le_bytes();
                self.tape.write_at(head, bytes[0]);
                self.tape.write_at(head + 1, bytes[1]);
                self.pc += 1;
            }

            Opcode::Syscall => return self.syscall(input, output),
        }

        Ok(StepOutcome::Continue)
    }

    /// Execute until the program halts.
    pub fn run<R: Read, W: Write>(&mut self, input: &mut R, output: &mut W) -> Result<(), Fault> {
        while self.step(input, output)? == StepOutcome::Continue {}
        if let Err(e) = output.flush() {
            return Err(self.fault(Error::Io(e)));
        }
        Ok(())
    }

    /// Snapshot a fault, attaching the loop frames the pc sits inside.
    fn fault(&self, error: Error) -> Fault {
        Fault::capture(error, self.pc, &self.tape, self.regs, self.rptr, self.steps)
            .with_code(&self.code)
    }

    /// Run one `%S` trap. `R0` picks the call, `R2:R3` addresses the block.
    ///
    /// The block is eight bytes: a 16-bit status at `+0`, then three 16-bit
    /// arguments at `+2`, `+4`, `+6`. The trap does not consult `rptr`, the way
    /// a hardware trap uses fixed registers.
    fn syscall<R: Read, W: Write>(
        &mut self,
        input: &mut R,
        output: &mut W,
    ) -> Result<StepOutcome, Fault> {
        let number = self.regs[0];
        let block = u16::from_le_bytes([self.regs[2], self.regs[3]]) as usize;

        if block + SYSCALL_BLOCK_SIZE > MAX_TAPE {
            return Err(self.fault(Error::SyscallBlockOutOfRange { addr: block }));
        }
        self.tape.ensure(block + SYSCALL_BLOCK_SIZE);

        let arg0 =
            self.tape.read_at(block + 2) as usize | ((self.tape.read_at(block + 3) as usize) << 8);
        let arg1 =
            self.tape.read_at(block + 4) as usize | ((self.tape.read_at(block + 5) as usize) << 8);

        let status: u16 = match number {
            // exit: arg0 is the status, and the machine stops here.
            0 => {
                self.exit_code = Some(arg0 as u8);
                return Ok(StepOutcome::Halted);
            }
            // read: arg0 is the buffer, arg1 the length. Status is bytes read.
            1 => {
                if arg0 + arg1 > MAX_TAPE {
                    return Err(self.fault(Error::SyscallBlockOutOfRange { addr: arg0 }));
                }
                let mut read = 0usize;
                while read < arg1 {
                    match read_one(input) {
                        Ok(Some(byte)) => {
                            self.tape.write_at(arg0 + read, byte);
                            read += 1;
                        }
                        Ok(None) => {
                            self.eof = true;
                            break;
                        }
                        Err(e) => return Err(self.fault(Error::Io(e))),
                    }
                }
                read as u16
            }
            // write: arg0 is the buffer, arg1 the length. Status is bytes sent.
            2 => {
                if arg0 + arg1 > MAX_TAPE {
                    return Err(self.fault(Error::SyscallBlockOutOfRange { addr: arg0 }));
                }
                for offset in 0..arg1 {
                    let byte = self.tape.read_at(arg0 + offset);
                    if let Err(e) = output.write_all(&[byte]) {
                        return Err(self.fault(Error::Io(e)));
                    }
                }
                if let Err(e) = output.flush() {
                    return Err(self.fault(Error::Io(e)));
                }
                arg1 as u16
            }
            // brk: arg0 is the new break. Status is the previous tape length.
            3 => {
                if arg0 > MAX_TAPE {
                    return Err(self.fault(Error::SyscallBlockOutOfRange { addr: arg0 }));
                }
                let previous = self.tape.len();
                self.tape.ensure(arg0);
                previous as u16
            }
            other => return Err(self.fault(Error::UnknownSyscall { number: other })),
        };

        let bytes = status.to_le_bytes();
        self.tape.write_at(block, bytes[0]);
        self.tape.write_at(block + 1, bytes[1]);
        self.pc += 1;
        Ok(StepOutcome::Continue)
    }

    fn operand_u32(&self) -> Result<u32, Fault> {
        bytecode::read_u32(&self.code, self.pc + 1)
            .ok_or_else(|| self.fault(Error::TruncatedInstruction(self.pc)))
    }

    fn operand_i32(&self) -> Result<i32, Fault> {
        bytecode::read_i32(&self.code, self.pc + 1)
            .ok_or_else(|| self.fault(Error::TruncatedInstruction(self.pc)))
    }

    fn check_target(&self, target: usize) -> Result<(), Fault> {
        if target > self.code.len() {
            return Err(self.fault(Error::BadJumpTarget {
                offset: self.pc,
                target: target as u32,
            }));
        }
        Ok(())
    }
}

/// Read a single byte, treating a zero-length read as EOF.
fn read_one<R: Read>(input: &mut R) -> io::Result<Option<u8>> {
    let mut buf = [0u8; 1];
    loop {
        match input.read(&mut buf) {
            Ok(0) => return Ok(None),
            Ok(_) => return Ok(Some(buf[0])),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

/// Compile and run in one call, returning the step count.
pub fn run_source<R: Read, W: Write>(
    source: &str,
    config: Config,
    input: &mut R,
    output: &mut W,
) -> Result<u64, Fault> {
    run_source_in(source, crate::Dialect::Bfpp, config, input, output)
}

/// Compile in a specific dialect, then run.
pub fn run_source_in<R: Read, W: Write>(
    source: &str,
    dialect: crate::Dialect,
    config: Config,
    input: &mut R,
    output: &mut W,
) -> Result<u64, Fault> {
    let code = crate::compile_in(source, dialect).map_err(Fault::bare)?;
    let mut vm = Vm::new(code, config);
    vm.run(input, output)?;
    Ok(vm.steps())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn run(src: &str, input: &[u8]) -> (Vec<u8>, u64) {
        let code = crate::compile(src).unwrap();
        let mut vm = Vm::new(code, Config::default());
        let mut out = Vec::new();
        let mut stdin = Cursor::new(input.to_vec());
        vm.run(&mut stdin, &mut out).unwrap();
        (out, vm.steps())
    }

    fn run_vm(src: &str, input: &[u8]) -> (Vm, Vec<u8>) {
        let code = crate::compile(src).unwrap();
        let mut vm = Vm::new(code, Config::default());
        let mut out = Vec::new();
        let mut stdin = Cursor::new(input.to_vec());
        vm.run(&mut stdin, &mut out).unwrap();
        (vm, out)
    }

    fn regs_of(src: &str) -> [u8; 4] {
        run_vm(src, b"").0.regs()
    }

    /// Load `R0..R3` with the given values, leaving `rptr` on `R3`.
    fn load_regs(values: [usize; 4]) -> String {
        let mut src = String::new();
        for (i, value) in values.iter().enumerate() {
            if i > 0 {
                src.push('^');
            }
            src.push_str(&"{".repeat(*value));
        }
        src
    }

    #[test]
    fn hello_world() {
        let src = "++++++++[>++++[>++>+++>+++>+<<<<-]>+>+>->>+[<]<-]>>.>---.+++++++..+++.>>.<-.<.+++.------.--------.>>+.>++.";
        let (out, _) = run(src, b"");
        assert_eq!(out, b"Hello World!\n");
    }

    #[test]
    fn echo_until_eof() {
        let (out, _) = run(",[.,]", b"abc");
        assert_eq!(out, b"abc");
    }

    #[test]
    fn nested_loops_terminate() {
        let (out, _) = run("+++[>++++<-]>.", b"");
        assert_eq!(out, &[12]);
    }

    #[test]
    fn folded_runs_keep_wrapping_semantics() {
        let (out, _) = run(&format!("{}.", "+".repeat(256)), b"");
        assert_eq!(out, &[0]);
        let (out, _) = run(&format!("{}.", "-"), b"");
        assert_eq!(out, &[255]);
    }

    #[test]
    fn move_then_add_targets_the_right_cell() {
        // >+<. must print cell 0, which is still zero.
        let (out, _) = run(">+<.", b"");
        assert_eq!(out, &[0]);
        let (out, _) = run(">+.", b"");
        assert_eq!(out, &[1]);
        let (out, _) = run(">+>.", b"");
        assert_eq!(out, &[0]);
    }

    #[test]
    fn comments_do_not_execute() {
        let src = "\
// ++++++++ this line must not run
+++
// [ ] . , > <
.";
        let (out, _) = run(src, b"");
        assert_eq!(out, &[3]);
    }

    #[test]
    fn multi_line_program_runs() {
        let src = "++++++++\n[>++++\n<-]\n>.";
        let (out, _) = run(src, b"");
        assert_eq!(out, &[32]);
    }

    #[test]
    fn step_advances_one_instruction_at_a_time() {
        let code = crate::compile("+++.").unwrap();
        let mut vm = Vm::new(code, Config::default());
        let mut out = Vec::new();
        let mut stdin = Cursor::new(Vec::new());

        // add 3
        assert_eq!(
            vm.step(&mut stdin, &mut out).unwrap(),
            StepOutcome::Continue
        );
        assert_eq!(vm.tape().get(), 3);
        assert_eq!(vm.pc(), 5);

        // out
        assert_eq!(
            vm.step(&mut stdin, &mut out).unwrap(),
            StepOutcome::Continue
        );
        assert_eq!(out, &[3]);

        // halt
        assert_eq!(vm.step(&mut stdin, &mut out).unwrap(), StepOutcome::Halted);
    }

    #[test]
    fn reset_rewinds_everything() {
        let code = crate::compile("+++.").unwrap();
        let mut vm = Vm::new(code, Config::default());
        let mut out = Vec::new();
        let mut stdin = Cursor::new(Vec::new());
        vm.run(&mut stdin, &mut out).unwrap();
        assert_eq!(vm.tape().get(), 3);
        assert!(vm.steps() > 0);

        vm.reset();
        assert_eq!(vm.pc(), 0);
        assert_eq!(vm.steps(), 0);
        assert_eq!(vm.tape().get(), 0);
    }

    #[test]
    fn step_limit_stops_infinite_loops() {
        let code = crate::compile("+[]").unwrap();
        let mut vm = Vm::new(
            code,
            Config {
                max_steps: Some(100),
                ..Config::default()
            },
        );
        let err = vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap_err();
        assert!(matches!(err.error, Error::StepLimitExceeded(100)));
    }

    #[test]
    fn pointer_underflow_is_an_error() {
        let code = crate::compile("<").unwrap();
        let mut vm = Vm::new(code, Config::default());
        let err = vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap_err();
        assert!(matches!(err.error, Error::PointerUnderflow));
    }

    #[test]
    fn eof_can_leave_cell_untouched() {
        let code = crate::compile("+,,").unwrap();
        let mut vm = Vm::new(
            code,
            Config {
                eof_clears_cell: false,
                ..Config::default()
            },
        );
        let mut stdin = Cursor::new(b"Z".to_vec());
        vm.run(&mut stdin, &mut Vec::new()).unwrap();
        assert_eq!(vm.tape().get(), b'Z');
    }

    #[test]
    fn eof_clears_cell_by_default() {
        let code = crate::compile("+,,").unwrap();
        let mut vm = Vm::new(code, Config::default());
        let mut stdin = Cursor::new(b"Z".to_vec());
        vm.run(&mut stdin, &mut Vec::new()).unwrap();
        assert_eq!(vm.tape().get(), 0);
    }

    #[test]
    fn corrupt_bytecode_is_rejected_at_runtime() {
        let mut vm = Vm::new(vec![0xff], Config::default());
        let err = vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap_err();
        assert!(matches!(
            err.error,
            Error::InvalidOpcode {
                offset: 0,
                byte: 0xff
            }
        ));

        let mut vm = Vm::new(vec![Opcode::Add as u8, 1, 0], Config::default());
        let err = vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap_err();
        assert!(matches!(err.error, Error::TruncatedInstruction(0)));
    }

    #[test]
    fn jumping_past_the_end_is_rejected() {
        let mut code = Vec::new();
        bytecode::emit(&mut code, Opcode::Jz, Some(999));
        let mut vm = Vm::new(code, Config::default());
        let err = vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap_err();
        assert!(matches!(err.error, Error::BadJumpTarget { .. }));
    }

    #[test]
    fn a_jump_to_the_end_halts_cleanly() {
        let mut code = Vec::new();
        let start = bytecode::emit(&mut code, Opcode::Jz, Some(0));
        bytecode::patch(&mut code, start + 1, 5);
        let mut vm = Vm::new(code, Config::default());
        vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap();
    }

    // --- register extension ----------------------------------------------

    #[test]
    fn registers_start_zeroed_and_selected_at_r0() {
        let vm = Vm::new(crate::compile("").unwrap(), Config::default());
        assert_eq!(vm.regs(), [0; 4]);
        assert_eq!(vm.rptr(), 0);
        assert_eq!(vm.focused(), 0);
    }

    #[test]
    fn focus_wraps_around_four_registers() {
        let mut vm = Vm::new(crate::compile("^^^^").unwrap(), Config::default());
        let mut out = Vec::new();
        vm.run(&mut std::io::empty(), &mut out).unwrap();
        assert_eq!(vm.rptr(), 0);

        let mut vm = Vm::new(crate::compile("^^^").unwrap(), Config::default());
        vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap();
        assert_eq!(vm.rptr(), 3);

        let mut vm = Vm::new(crate::compile("v").unwrap(), Config::default());
        vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap();
        assert_eq!(vm.rptr(), 3);
    }

    #[test]
    fn tape_commands_ignore_the_selection() {
        // With R2 selected, `+` still hits the tape and `{` hits R2.
        let (out, _) = run("^^+{^.", b"");
        assert_eq!(out, &[1]);
    }

    #[test]
    fn print_a_through_a_register() {
        // ^ {65} * v .  -> accumulate in R0, store, print.
        let src = format!("^{}*v.", "{".repeat(65));
        let (out, _) = run(&src, b"");
        assert_eq!(out, b"A");
    }

    #[test]
    fn register_arithmetic_wraps_at_eight_bits() {
        let (out, _) = run(&format!("{}*v.", "{".repeat(256)), b"");
        assert_eq!(out, &[0]);
        let (out, _) = run("}*v.", b"");
        assert_eq!(out, &[255]);
    }

    #[test]
    fn load_and_store_move_values_across_the_axes() {
        // tape[0] = 7, R1 = tape[0], tape[1] = R1, print tape[1].
        let (out, _) = run("+++++++^@>*v.", b"");
        assert_eq!(out, &[7]);
    }

    #[test]
    fn addr_saves_the_head_and_ind_jumps_to_it() {
        // R0 = head (0), move to 5, save 5 into R0, go home, jump back via R0.
        let (out, _) = run("^:>>>>>^!+.", b"");
        assert_eq!(out, &[1]);
    }

    #[test]
    fn indirect_read_through_a_register() {
        // tape[3] = 9, R0 = 3, jump, R1 = tape[3], store R1 at 0, print.
        let (out, _) = run(">>>+++^:<<<!^@*v.", b"");
        assert_eq!(out, &[3]);
    }

    #[test]
    fn ind_grows_the_tape_like_a_forward_move() {
        // R0 = 200, jump there, write, come back, print cell 0.
        let src = format!("^{}!+<v.", "{".repeat(200));
        let (out, _) = run(&src, b"");
        assert_eq!(out, &[0]);
    }

    #[test]
    fn addr_faults_when_the_head_exceeds_a_byte() {
        let src = format!("{}^:", ">".repeat(300));
        let mut vm = Vm::new(crate::compile(&src).unwrap(), Config::default());
        let err = vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap_err();
        assert!(matches!(err.error, Error::AddressOverflow { head: 300 }));
        // The fault carries the register file, not just the tape.
        assert_eq!(err.ptr, 300);
        assert_eq!(err.rptr, 1, "^ selected R1 before the fault");
    }

    #[test]
    fn faults_record_the_loop_frames_they_sit_inside() {
        let mut vm = Vm::new(crate::compile("+[<]").unwrap(), Config::default());
        let err = vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap_err();
        assert!(matches!(err.error, Error::PointerUnderflow));
        assert_eq!(err.frames.len(), 1, "one loop body contains the fault");
        let text = err.to_string();
        assert!(text.contains("R0="), "{text}");
        assert!(text.contains("in loop"), "{text}");
    }

    #[test]
    fn reset_clears_the_register_file() {
        let mut vm = Vm::new(crate::compile("^{^^").unwrap(), Config::default());
        vm.run(&mut std::io::empty(), &mut Vec::new()).unwrap();
        assert_ne!(vm.regs(), [0; 4]);
        vm.reset();
        assert_eq!(vm.regs(), [0; 4]);
        assert_eq!(vm.rptr(), 0);
    }
    #[test]
    fn sibling_is_the_other_half_of_the_pair() {
        // R0=12, R1=10, R2=15, R3=3, then xor each register with its sibling,
        // walking back down from rptr=3.
        let mut src = load_regs([12, 10, 15, 3]);
        src.push_str("%^v%^v%^v%^");
        assert_eq!(regs_of(&src), [10, 6, 3, 12]);
    }

    #[test]
    fn shift_count_at_or_above_eight_yields_zero() {
        // 129 = 0b1000_0001; shifting left by one drops the top bit.
        // `load_regs` leaves rptr on R3, so one `^` returns to R0.
        let mut src = load_regs([129, 1, 0, 0]);
        src.push_str("^%<");
        assert_eq!(regs_of(&src)[0], 2);

        // A count of 8 shifts every bit out instead of wrapping to a no-op.
        let mut src = load_regs([129, 8, 0, 0]);
        src.push_str("^%<");
        assert_eq!(regs_of(&src)[0], 0);

        let mut src = load_regs([129, 8, 0, 0]);
        src.push_str("^%>");
        assert_eq!(regs_of(&src)[0], 0);

        // A count of one still shifts normally.
        let mut src = load_regs([129, 1, 0, 0]);
        src.push_str("^%>");
        assert_eq!(regs_of(&src)[0], 64);
    }

    #[test]
    fn wide_address_reaches_past_255() {
        // R0:R1 = 300 = 0x012C, then %I jumps there.
        let mut src = load_regs([0x2C, 0x01, 0, 0]);
        src.push_str("vv%I+");
        let (vm, _) = run_vm(&src, b"");
        assert_eq!(vm.tape().ptr(), 300);
        assert_eq!(vm.tape().read_at(300), 1);
    }

    #[test]
    fn loadw_and_storew_round_trip() {
        // R0:R1 = 0x1234 goes to tape[0..2], then comes back.
        // `load_regs` leaves rptr on R3; one `^` puts it on R0, whose even base
        // makes the pair R0:R1.
        let mut src = load_regs([0x34, 0x12, 0, 0]);
        src.push_str("^%W");
        // Wipe both halves of the pair, then read the word back.
        src.push_str(&"}".repeat(0x34));
        src.push('^');
        src.push_str(&"}".repeat(0x12));
        src.push('v');
        src.push_str("%L");
        assert_eq!(regs_of(&src), [0x34, 0x12, 0, 0]);
    }

    #[test]
    fn syscall_write_emits_the_block() {
        // "hi" at tape[16..18]; block at 0 with arg0=16, arg1=2; R0=2.
        let mut src = ">".repeat(16);
        src.push_str(&"+".repeat(b'h' as usize));
        src.push('>');
        src.push_str(&"+".repeat(b'i' as usize));
        src.push_str(&"<".repeat(17));
        src.push_str(">>");
        src.push_str(&"+".repeat(16));
        src.push_str(">>++");
        src.push_str(&"{".repeat(2));
        src.push_str("%S");
        let (vm, out) = run_vm(&src, b"");
        assert_eq!(out, b"hi");
        // The status lands in the block.
        assert_eq!(vm.tape().read_at(0), 2);
    }

    #[test]
    fn syscall_read_fills_the_block() {
        // Block at 0: arg0 = 8 (buffer), arg1 = 3 (length); R0 = 1.
        let mut src = ">>".to_string();
        src.push_str(&"+".repeat(8));
        src.push_str(">>+++");
        src.push('{');
        src.push_str("%S");
        let (vm, out) = run_vm(&src, b"xyz");
        assert!(out.is_empty());
        assert_eq!(vm.tape().read_at(8), b'x');
        assert_eq!(vm.tape().read_at(10), b'z');
        assert_eq!(vm.tape().read_at(0), 3);
    }

    #[test]
    fn exit_syscall_records_the_status() {
        // tape[2] = 3, R0 = 0 -> exit with status 3.
        let mut src = ">>+++".to_string();
        src.push_str("%S");
        let (vm, out) = run_vm(&src, b"");
        assert!(out.is_empty());
        assert_eq!(vm.exit_code(), Some(3));
    }

    #[test]
    fn unknown_syscall_faults_with_the_number() {
        let src = format!("{}%S", "{".repeat(9));
        let code = crate::compile(&src).unwrap();
        let mut vm = Vm::new(code, Config::default());
        let mut stdin = Cursor::new(Vec::new());
        let err = vm.run(&mut stdin, &mut Vec::new()).unwrap_err();
        assert!(matches!(err.error, Error::UnknownSyscall { number: 9 }));
    }

    #[test]
    fn brk_returns_the_previous_tape_length() {
        // Block at 0: arg0 = 40000 = 0x9C40, so tape[2] = 0x40, tape[3] = 0x9C.
        // R0 = 3 selects brk.
        let mut src = ">>".to_string();
        src.push_str(&"+".repeat(0x40));
        src.push('>');
        src.push_str(&"+".repeat(0x9C));
        src.push_str("<<<");
        src.push_str(&"{".repeat(3));
        src.push_str("%S");
        let (vm, _) = run_vm(&src, b"");
        // The default tape is 30000 cells, so that is the previous length.
        assert_eq!(vm.tape().len(), 40000);
        assert_eq!(vm.tape().read_at(0) as usize, 30000 & 0xFF);
        assert_eq!(vm.tape().read_at(1) as usize, 30000 >> 8);
    }
}
