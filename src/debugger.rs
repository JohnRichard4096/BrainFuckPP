//! A headless debugger core.
//!
//! Both the `bfppdbg` REPL and the C ABI in [`crate::ffi`] drive this type.
//! Nothing here touches the terminal: program output accumulates in `stdout`,
//! diagnostics accumulate in `stderr`, and the caller decides what to do with
//! them.

use std::io::Cursor;

use crate::Error;
use crate::bytecode;
use crate::fault::Fault;
use crate::format;
use crate::tape::Tape;
use crate::vm::{Config, StepOutcome, Vm};

/// A breakpoint set on a bytecode offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Breakpoint {
    pub id: u32,
    pub addr: usize,
    pub enabled: bool,
}

/// A snapshot of the debugger state, buffers included.
#[derive(Debug, Clone, Default)]
pub struct DebugInfo {
    pub pc: usize,
    pub ptr: usize,
    pub cell: u8,
    pub steps: u64,
    pub tape_len: usize,
    /// Selected register, `0..=3`.
    pub rptr: u8,
    /// The four orthogonal registers.
    pub regs: [u8; 4],
    pub halted: bool,
    pub started: bool,
    pub breakpoint_count: usize,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub error: Option<String>,
}

/// The debugger itself.
pub struct Debugger {
    vm: Vm,
    spans: Vec<usize>,
    source: Option<String>,
    breakpoints: Vec<Breakpoint>,
    next_id: u32,
    started: bool,
    temp_break: Option<usize>,
    loop_ranges: Vec<(usize, usize)>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    input: Vec<u8>,
    input_pos: usize,
    halted: bool,
    last_error: Option<String>,
}

impl Debugger {
    /// Build a debugger from source, keeping the spans needed by `list`.
    pub fn from_source(source: &str, config: Config) -> Result<Self, Error> {
        Self::from_source_in(source, crate::Dialect::Bfpp, config)
    }

    /// Build a debugger from source compiled in a specific dialect.
    pub fn from_source_in(
        source: &str,
        dialect: crate::Dialect,
        config: Config,
    ) -> Result<Self, Error> {
        let (code, spans) = crate::compile_with_spans_in(source, dialect)?;
        Ok(Self::new(code, spans, Some(source.to_string()), config))
    }

    /// Build a debugger from a `.bff` container. No source spans, so `list`
    /// has nothing to show.
    pub fn from_bytecode(bytes: &[u8], config: Config) -> Result<Self, Error> {
        let (_header, code) = format::decode(bytes).map_err(|e| Error::Format(e.to_string()))?;
        Ok(Self::new(code, Vec::new(), None, config))
    }

    pub fn new(code: Vec<u8>, spans: Vec<usize>, source: Option<String>, config: Config) -> Self {
        let vm = Vm::new(code, config);
        let loop_ranges = bytecode::scan_loops(vm.code());
        Debugger {
            vm,
            spans,
            source,
            breakpoints: Vec::new(),
            next_id: 1,
            started: false,
            temp_break: None,
            loop_ranges,
            stdout: Vec::new(),
            stderr: Vec::new(),
            input: Vec::new(),
            input_pos: 0,
            halted: false,
            last_error: None,
        }
    }

    // --- accessors -------------------------------------------------------

    pub fn code(&self) -> &[u8] {
        self.vm.code()
    }

    pub fn pc(&self) -> usize {
        self.vm.pc()
    }

    pub fn ptr(&self) -> usize {
        self.vm.tape().ptr()
    }

    pub fn cell(&self) -> u8 {
        self.vm.tape().get()
    }

    pub fn steps(&self) -> u64 {
        self.vm.steps()
    }

    pub fn tape_len(&self) -> usize {
        self.vm.tape().len()
    }

    pub fn tape(&self) -> &Tape {
        self.vm.tape()
    }

    /// The register file.
    pub fn regs(&self) -> [u8; 4] {
        self.vm.regs()
    }

    /// The selected register, `0..=3`.
    pub fn rptr(&self) -> u8 {
        self.vm.rptr()
    }

    /// The value the current instruction would act on.
    pub fn focused(&self) -> u8 {
        self.vm.focused()
    }

    pub fn halted(&self) -> bool {
        self.halted
    }

    pub fn started(&self) -> bool {
        self.started
    }

    pub fn breakpoints(&self) -> &[Breakpoint] {
        &self.breakpoints
    }

    pub fn breakpoint_count(&self) -> usize {
        self.breakpoints.len()
    }

    pub fn loop_ranges(&self) -> &[(usize, usize)] {
        &self.loop_ranges
    }

    pub fn spans(&self) -> &[usize] {
        &self.spans
    }

    pub fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    /// Program output captured so far.
    pub fn stdout(&self) -> &[u8] {
        &self.stdout
    }

    /// Diagnostics captured so far.
    pub fn stderr(&self) -> &[u8] {
        &self.stderr
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Take the captured output and leave the buffer empty.
    pub fn take_stdout(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.stdout)
    }

    /// Take the captured diagnostics and leave the buffer empty.
    pub fn take_stderr(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.stderr)
    }

    /// Snapshot everything, copying the buffers.
    pub fn info(&self) -> DebugInfo {
        DebugInfo {
            pc: self.pc(),
            ptr: self.ptr(),
            cell: self.cell(),
            steps: self.steps(),
            tape_len: self.tape_len(),
            rptr: self.rptr(),
            regs: self.regs(),
            halted: self.halted,
            started: self.started,
            breakpoint_count: self.breakpoints.len(),
            stdout: self.stdout.clone(),
            stderr: self.stderr.clone(),
            error: self.last_error.clone(),
        }
    }

    // --- input -----------------------------------------------------------

    /// Queue bytes for the program's `,` instructions.
    pub fn feed_input(&mut self, data: &[u8]) {
        self.input.extend_from_slice(data);
    }

    // --- execution -------------------------------------------------------

    /// Rewind to the start and drop all captured output.
    pub fn reset(&mut self) {
        self.vm.reset();
        self.started = false;
        self.halted = false;
        self.temp_break = None;
        self.stdout.clear();
        self.stderr.clear();
        self.input_pos = 0;
        self.last_error = None;
    }

    /// Execute one instruction, capturing any output.
    pub fn step(&mut self) -> Result<StepOutcome, Fault> {
        if !self.started {
            self.vm.reset();
            self.started = true;
            self.halted = false;
            self.stdout.clear();
            self.stderr.clear();
            self.input_pos = 0;
        }

        let mut cursor = Cursor::new(&self.input[self.input_pos..]);
        let outcome = self
            .vm
            .step(&mut cursor, &mut self.stdout)
            .inspect_err(|fault| {
                self.last_error = Some(fault.to_string());
            })?;
        self.input_pos += cursor.position() as usize;

        if outcome == StepOutcome::Halted {
            self.halted = true;
        }
        Ok(outcome)
    }

    /// Rewind and mark the program as started, stopping before the first
    /// instruction. `continue_exec` works from here.
    pub fn start(&mut self) {
        self.reset();
        self.started = true;
    }

    /// Restart and run to a breakpoint or the end.
    pub fn run(&mut self) -> Result<(), Fault> {
        self.reset();
        self.started = true;
        self.resume()
    }

    /// Resume from the current pc.
    pub fn continue_exec(&mut self) -> Result<(), Fault> {
        if !self.started {
            return Err(Fault::bare(crate::Error::NotRunning));
        }
        self.resume()
    }

    fn resume(&mut self) -> Result<(), Fault> {
        loop {
            if self.halted {
                return Ok(());
            }
            match self.step()? {
                StepOutcome::Halted => {
                    self.halted = true;
                    return Ok(());
                }
                StepOutcome::Continue => {}
            }

            let pc = self.vm.pc();

            if let Some(target) = self.temp_break
                && pc == target
            {
                self.temp_break = None;
                return Ok(());
            }

            if let Some(bp) = self.breakpoint_at(pc) {
                let msg = format!("Breakpoint {} at {:#06x}\n", bp.id, bp.addr);
                self.stderr.extend_from_slice(msg.as_bytes());
                return Ok(());
            }
        }
    }

    fn breakpoint_at(&self, addr: usize) -> Option<&Breakpoint> {
        self.breakpoints
            .iter()
            .find(|b| b.enabled && b.addr == addr)
    }

    // --- breakpoints -----------------------------------------------------

    pub fn set_breakpoint(&mut self, addr: usize) -> Result<u32, String> {
        if addr >= self.vm.code().len() {
            return Err(format!(
                "address {addr:#06x} is past the end of the code ({} bytes)",
                self.vm.code().len()
            ));
        }
        if let Some(existing) = self.breakpoints.iter().find(|b| b.addr == addr) {
            return Err(format!(
                "breakpoint {} is already set at {addr:#06x}",
                existing.id
            ));
        }
        let id = self.next_id;
        self.next_id += 1;
        self.breakpoints.push(Breakpoint {
            id,
            addr,
            enabled: true,
        });
        Ok(id)
    }

    pub fn delete_breakpoint(&mut self, id: u32) -> Result<(), String> {
        let before = self.breakpoints.len();
        self.breakpoints.retain(|b| b.id != id);
        if self.breakpoints.len() == before {
            return Err(format!("no breakpoint {id}"));
        }
        Ok(())
    }

    pub fn clear_breakpoints(&mut self) {
        self.breakpoints.clear();
    }

    /// Stop at `addr` once, without leaving a breakpoint behind. Used by `next`.
    pub fn set_temp_breakpoint(&mut self, addr: usize) {
        self.temp_break = Some(addr);
    }

    // --- source mapping --------------------------------------------------

    /// Source offset for the instruction starting at `pc`.
    pub fn span_at(&self, pc: usize) -> Option<usize> {
        let code = self.vm.code();
        let mut cur = 0usize;
        let mut idx = 0usize;
        while cur < code.len() {
            if cur == pc {
                return self.spans.get(idx).copied();
            }
            let (_, _, next) = decode_at(code, cur)?;
            cur = next;
            idx += 1;
        }
        None
    }
}

/// Decode the instruction at `pc`: opcode, optional operand, next pc.
///
/// Re-exported from [`crate::bytecode`] so the terminal front end and the
/// fault report share one decoder.
pub use crate::bytecode::decode_at;

#[cfg(test)]
mod tests {
    use super::*;

    fn dbg(src: &str) -> Debugger {
        Debugger::from_source(src, Config::default()).unwrap()
    }

    #[test]
    fn captures_program_output() {
        let mut d = dbg("+++.");
        d.run().unwrap();
        assert_eq!(d.stdout(), &[3]);
        assert!(d.halted());
    }

    #[test]
    fn step_captures_one_instruction_at_a_time() {
        let mut d = dbg("+++.");
        assert_eq!(d.step().unwrap(), StepOutcome::Continue);
        assert_eq!(d.cell(), 3);
        assert!(d.stdout().is_empty());
        assert_eq!(d.step().unwrap(), StepOutcome::Continue);
        assert_eq!(d.stdout(), &[3]);
    }

    #[test]
    fn breakpoint_stops_and_reports_on_stderr() {
        let mut d = dbg("+++.");
        d.set_breakpoint(5).unwrap();
        d.run().unwrap();
        assert_eq!(d.pc(), 5);
        assert!(String::from_utf8_lossy(d.stderr()).contains("Breakpoint 1"));
    }

    #[test]
    fn feed_input_drives_comma() {
        let mut d = dbg(",[.,]");
        d.feed_input(b"hi");
        d.run().unwrap();
        assert_eq!(d.stdout(), b"hi");
    }

    #[test]
    fn reset_clears_output_and_state() {
        let mut d = dbg("+++.");
        d.run().unwrap();
        assert!(!d.stdout().is_empty());
        d.reset();
        assert!(d.stdout().is_empty());
        assert_eq!(d.pc(), 0);
        assert!(!d.started());
    }

    #[test]
    fn take_stdout_drains_the_buffer() {
        let mut d = dbg("+++.");
        d.run().unwrap();
        let out = d.take_stdout();
        assert_eq!(out, &[3]);
        assert!(d.stdout().is_empty());
    }

    #[test]
    fn info_snapshots_everything() {
        let mut d = dbg("+++.");
        d.run().unwrap();
        let info = d.info();
        assert_eq!(info.stdout, vec![3]);
        assert!(info.halted);
        assert_eq!(info.steps, 3);
    }

    #[test]
    fn delete_breakpoint_reports_missing_ids() {
        let mut d = dbg("+++.");
        let id = d.set_breakpoint(5).unwrap();
        d.delete_breakpoint(id).unwrap();
        assert!(d.delete_breakpoint(id).is_err());
    }

    #[test]
    fn bytecode_loader_has_no_source() {
        let code = crate::compile("+++.").unwrap();
        let blob = crate::encode(&code);
        let d = Debugger::from_bytecode(&blob, Config::default()).unwrap();
        assert!(d.source().is_none());
        assert!(d.spans().is_empty());
    }
}
