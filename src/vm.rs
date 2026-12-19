//! The bytecode virtual machine.
//!
//! Two orthogonal state axes: a tape with a movable head, and four 8-bit
//! registers with a movable selector. `> <` and `+ - . , [ ]` only ever touch
//! the tape; `^ v` and `{ }` only ever touch the register file. The four bridge
//! instructions `@ * : !` are the only place the two axes meet, and they never
//! move the selector — focus changes only on `^` and `v`.

use std::io::{self, Read, Write};

use crate::bytecode::{self, Opcode};
use crate::fault::Fault;
use crate::tape::Tape;
use crate::Error;

/// How many orthogonal registers the machine has.
pub const REGISTER_COUNT: u8 = 4;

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
        if let Some(limit) = self.config.max_steps {
            if self.steps >= limit {
                return Err(self.fault(Error::StepLimitExceeded(limit)));
            }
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
    let code = crate::compile(source).map_err(Fault::bare)?;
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
        let (out, _) = run(&format!("{}.", "-".repeat(1)), b"");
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
}
