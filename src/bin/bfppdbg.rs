//! bfppdbg — an interactive debugger for bf++ bytecode.
//!
//! Command set and feel follow GDB; the disassembly listing follows pwndbg
//! (address, raw bytes, mnemonic, and a `►` marker on the current instruction).
//!
//! The heavy lifting lives in [`bfpp::debugger::Debugger`]; this binary is just
//! the terminal front end.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::process::ExitCode;

use bfpp::bytecode::{Opcode, loop_frames_at};
use bfpp::debugger::{Debugger, decode_at};
use bfpp::vm::StepOutcome;
use bfpp::{Config, Dialect, format};

use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;

const USAGE: &str = "\
bfppdbg — bf++ debugger

USAGE:
    bfppdbg [--compat] <FILE.bf|FILE.bff>

Loads source (compiled with debug info) or a .bff container and drops into a
REPL. Type 'help' inside for the command list.

OPTIONS:
    --compat    Brainfuck compatibility: drop every bf++ token before running
";

const HELP: &str = "\
COMMANDS
  run, r                     restart and run until a breakpoint or exit
  start                      restart and stop before the first instruction
  step, s, si                execute one instruction
  next, n                    execute one instruction, stepping over a loop
  continue, c                resume until a breakpoint or exit
  break, b [ADDR]            set a breakpoint (default: current pc)
  delete, d ID               remove a breakpoint
  info, i <what>             breakpoints | registers | loops
                             (registers shows rptr and R0..R3)
  disassemble, disas [ADDR]  show 16 instructions from ADDR (default: pc)
  x [ADDR] [COUNT]           dump tape cells (default: ptr, 16)
  print, p [ADDR]            show one cell (default: current)
  backtrace, bt              show the loop frames containing pc
  list, l                    show source around the current instruction
  help, h, ?                 this text
  quit, q                    leave

ADDRESSES
  Hex, with or without a 0x prefix. The disassembler prints hex offsets.

NOTES
  The program reads its input from the same terminal, so a ',' instruction
  will wait for you to type a line.
";

struct Repl {
    dbg: Debugger,
}

impl Repl {
    fn repl(&mut self) {
        let mut rl = match DefaultEditor::new() {
            Ok(rl) => rl,
            Err(e) => {
                eprintln!("bfppdbg: cannot start line editor: {e}");
                return;
            }
        };
        let history = ".bfppdbg_history";
        let _ = rl.load_history(history);

        loop {
            match rl.readline("(bfppdbg) ") {
                Ok(line) => {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let _ = rl.add_history_entry(line);
                    if !self.execute(line) {
                        break;
                    }
                }
                Err(ReadlineError::Interrupted) => println!("^C"),
                Err(ReadlineError::Eof) => break,
                Err(e) => {
                    eprintln!("bfppdbg: {e}");
                    break;
                }
            }
        }

        let _ = rl.save_history(history);
    }

    /// Run one command line. Returns false when the user wants to quit.
    fn execute(&mut self, line: &str) -> bool {
        let parts: Vec<&str> = line.split_whitespace().collect();
        let cmd = parts[0];
        let args = &parts[1..];

        let result = match cmd {
            "run" | "r" => self.cmd_run(),
            "start" => self.cmd_start(),
            "step" | "s" | "si" | "stepi" => self.cmd_step(),
            "next" | "n" => self.cmd_next(),
            "continue" | "c" => self.cmd_continue(),
            "break" | "b" => self.cmd_break(args),
            "delete" | "d" => self.cmd_delete(args),
            "info" | "i" => self.cmd_info(args),
            "disassemble" | "disas" => self.cmd_disassemble(args),
            "x" => self.cmd_examine(args),
            "print" | "p" => self.cmd_print(args),
            "backtrace" | "bt" => self.cmd_backtrace(),
            "list" | "l" => self.cmd_list(),
            "help" | "h" | "?" => {
                println!("{HELP}");
                Ok(())
            }
            "quit" | "q" | "exit" => return false,
            other => Err(format!("unknown command {other:?}; try 'help'")),
        };

        if let Err(msg) = result {
            eprintln!("{msg}");
        }
        self.flush();
        true
    }

    /// Push captured program output and diagnostics to the terminal.
    fn flush(&mut self) {
        let out = self.dbg.take_stdout();
        if !out.is_empty() {
            let stdout = io::stdout();
            let mut handle = stdout.lock();
            let _ = handle.write_all(&out);
            let _ = handle.flush();
        }
        let err = self.dbg.take_stderr();
        if !err.is_empty() {
            let stderr = io::stderr();
            let mut handle = stderr.lock();
            let _ = handle.write_all(&err);
        }
    }

    // --- execution -------------------------------------------------------

    fn cmd_run(&mut self) -> Result<(), String> {
        println!(
            "Starting program: {} bytes of bytecode",
            self.dbg.code().len()
        );
        self.dbg.run().map_err(|f| f.to_string())?;
        self.flush();
        if self.dbg.halted() {
            println!("\n[program exited]");
        } else {
            self.print_current();
        }
        Ok(())
    }

    fn cmd_start(&mut self) -> Result<(), String> {
        self.dbg.start();
        println!("Temporary breakpoint at 0x0000");
        self.print_current();
        Ok(())
    }

    fn cmd_step(&mut self) -> Result<(), String> {
        let outcome = self.dbg.step().map_err(|f| f.to_string())?;
        self.flush();
        match outcome {
            StepOutcome::Halted => println!("\n[program exited]"),
            StepOutcome::Continue => self.print_current(),
        }
        Ok(())
    }

    fn cmd_next(&mut self) -> Result<(), String> {
        let pc = self.dbg.pc();
        // At a loop head, run to the loop exit instead of walking the body.
        if let Some((Opcode::Jz, Some(target), _)) = decode_at(self.dbg.code(), pc) {
            self.dbg.set_temp_breakpoint(target as usize);
            self.dbg.continue_exec().map_err(|f| f.to_string())?;
            self.flush();
            self.print_current();
            return Ok(());
        }
        self.cmd_step()
    }

    fn cmd_continue(&mut self) -> Result<(), String> {
        self.dbg.continue_exec().map_err(|f| f.to_string())?;
        self.flush();
        if self.dbg.halted() {
            println!("\n[program exited]");
        } else {
            self.print_current();
        }
        Ok(())
    }

    // --- breakpoints -----------------------------------------------------

    fn cmd_break(&mut self, args: &[&str]) -> Result<(), String> {
        let addr = match args.first() {
            Some(text) => parse_addr(text)?,
            None => self.dbg.pc(),
        };
        let id = self.dbg.set_breakpoint(addr)?;
        println!("Breakpoint {id} at {addr:#06x}");
        Ok(())
    }

    fn cmd_delete(&mut self, args: &[&str]) -> Result<(), String> {
        let id: u32 = args
            .first()
            .ok_or("delete needs a breakpoint number")?
            .parse()
            .map_err(|_| "breakpoint number must be an integer")?;
        self.dbg.delete_breakpoint(id)?;
        println!("Deleted breakpoint {id}");
        Ok(())
    }

    fn cmd_info(&self, args: &[&str]) -> Result<(), String> {
        match args.first().copied() {
            Some("breakpoints") | Some("b") => {
                self.print_breakpoints();
                Ok(())
            }
            Some("registers") | Some("r") => {
                self.print_registers();
                Ok(())
            }
            Some("loops") => {
                self.print_loops();
                Ok(())
            }
            _ => Err("usage: info <breakpoints|registers|loops>".into()),
        }
    }

    // --- inspection ------------------------------------------------------

    fn cmd_disassemble(&self, args: &[&str]) -> Result<(), String> {
        let start = match args.first() {
            Some(text) => parse_addr(text)?,
            None => self.dbg.pc(),
        };
        if start >= self.dbg.code().len() {
            return Err(format!("address {start:#06x} is past the end of the code"));
        }
        self.print_disassembly(start, 16);
        Ok(())
    }

    fn cmd_examine(&self, args: &[&str]) -> Result<(), String> {
        let addr = match args.first() {
            Some(text) => parse_addr(text)?,
            None => self.dbg.ptr(),
        };
        let count: usize = match args.get(1) {
            Some(text) => text.parse().map_err(|_| "count must be an integer")?,
            None => 16,
        };
        let cells = self.dbg.tape().cells();
        if addr >= cells.len() {
            return Err(format!(
                "address {addr} is past the end of the tape ({} cells)",
                cells.len()
            ));
        }
        let end = (addr + count).min(cells.len());
        let mut start = addr;
        while start < end {
            let stop = (start + 16).min(end);
            let hex = cells[start..stop]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ");
            let ascii: String = cells[start..stop]
                .iter()
                .map(|&b| {
                    if (0x20..0x7f).contains(&b) {
                        b as char
                    } else {
                        '.'
                    }
                })
                .collect();
            println!("{start:04x}  {hex:<48}  {ascii}");
            start = stop;
        }
        Ok(())
    }

    fn cmd_print(&self, args: &[&str]) -> Result<(), String> {
        let addr = match args.first() {
            Some(text) => parse_addr(text)?,
            None => self.dbg.ptr(),
        };
        let cells = self.dbg.tape().cells();
        let value = *cells
            .get(addr)
            .ok_or_else(|| format!("address {addr} is past the end of the tape"))?;
        let ch = if (0x20..0x7f).contains(&value) {
            (value as char).to_string()
        } else {
            ".".to_string()
        };
        println!("cell[{addr}] = {value} ({value:#04x}, {ch:?})");
        Ok(())
    }

    fn cmd_backtrace(&self) -> Result<(), String> {
        let pc = self.dbg.pc();
        let frames = loop_frames_at(self.dbg.code(), pc);
        if frames.is_empty() {
            println!("No loop frames; at top level.");
            return Ok(());
        }
        for (depth, (start, end)) in frames.iter().enumerate() {
            println!("#{depth}  loop {start:04x}..{end:04x}");
        }
        Ok(())
    }

    fn cmd_list(&self) -> Result<(), String> {
        let Some(source) = self.dbg.source() else {
            return Err("no source available (loaded from .bff); try 'disas'".into());
        };
        let offset = self
            .dbg
            .span_at(self.dbg.pc())
            .ok_or("no source mapping for this pc")?;
        let lines: Vec<&str> = source.lines().collect();
        if lines.is_empty() {
            return Ok(());
        }
        let line_no = source[..offset.min(source.len())].matches('\n').count();
        let start = line_no.saturating_sub(2);
        let end = (line_no + 3).min(lines.len());
        for (i, line) in lines[start..end].iter().enumerate() {
            let n = start + i + 1;
            let marker = if start + i == line_no { ">" } else { " " };
            println!("{marker}{n:4}  {line}");
        }
        Ok(())
    }

    // --- rendering -------------------------------------------------------

    fn print_current(&self) {
        let pc = self.dbg.pc();
        match decode_at(self.dbg.code(), pc) {
            Some((op, operand, next)) => {
                let bytes = &self.dbg.code()[pc..next];
                let hex = bytes
                    .iter()
                    .map(|b| format!("{b:02x}"))
                    .collect::<Vec<_>>()
                    .join(" ");
                println!("► {pc:04x}  {hex:<14}  {}", format_instruction(op, operand));
            }
            None => println!("► {pc:04x}  <end of code>"),
        }
        println!(
            "  ptr={} cell={} steps={}",
            self.dbg.ptr(),
            self.dbg.cell(),
            self.dbg.steps()
        );
        println!(
            "  rptr={}  R0={:02x} R1={:02x} R2={:02x} R3={:02x}",
            self.dbg.rptr(),
            self.dbg.regs()[0],
            self.dbg.regs()[1],
            self.dbg.regs()[2],
            self.dbg.regs()[3]
        );
    }

    fn print_disassembly(&self, start: usize, count: usize) {
        let code = self.dbg.code();
        let mut pc = start;
        let mut shown = 0;
        while pc < code.len() && shown < count {
            let marker = if pc == self.dbg.pc() { "►" } else { " " };
            match decode_at(code, pc) {
                Some((op, operand, next)) => {
                    let hex = code[pc..next]
                        .iter()
                        .map(|b| format!("{b:02x}"))
                        .collect::<Vec<_>>()
                        .join(" ");
                    println!(
                        "{marker} {pc:04x}  {hex:<14}  {}",
                        format_instruction(op, operand)
                    );
                    pc = next;
                }
                None => {
                    println!(
                        "{marker} {pc:04x}  {:<14}  .byte {:#04x}",
                        format!("{:02x}", code[pc]),
                        code[pc]
                    );
                    pc += 1;
                }
            }
            shown += 1;
        }
    }

    fn print_registers(&self) {
        println!("pc      {:#06x}", self.dbg.pc());
        println!("ptr     {}", self.dbg.ptr());
        println!("cell    {:#04x} ({})", self.dbg.cell(), self.dbg.cell());
        println!("steps   {}", self.dbg.steps());
        println!("tape    {} cells", self.dbg.tape_len());
        println!("code    {} bytes", self.dbg.code().len());
        let regs = self.dbg.regs();
        for (i, value) in regs.iter().enumerate() {
            let mark = if i as u8 == self.dbg.rptr() {
                "►"
            } else {
                " "
            };
            println!("{mark}R{i}     {value:#04x} ({value})");
        }
    }

    fn print_breakpoints(&self) {
        let bps = self.dbg.breakpoints();
        if bps.is_empty() {
            println!("No breakpoints.");
            return;
        }
        println!("{:<4} {:<10} Enabled", "Num", "Address");
        for bp in bps {
            println!(
                "{:<4} {:#08x}   {}",
                bp.id,
                bp.addr,
                if bp.enabled { "y" } else { "n" }
            );
        }
    }

    fn print_loops(&self) {
        let loops = self.dbg.loop_ranges();
        if loops.is_empty() {
            println!("No loops.");
            return;
        }
        for (i, (start, end)) in loops.iter().enumerate() {
            println!("{i:<4} {start:04x}..{end:04x}");
        }
    }
}

fn format_instruction(op: Opcode, operand: Option<u32>) -> String {
    match (op, operand) {
        (Opcode::Add, Some(value)) => format!("add {}", value as i32),
        (Opcode::Move, Some(value)) => format!("move {}", value as i32),
        (Opcode::Radd, Some(value)) => format!("radd {}", value as i32),
        (Opcode::Jz, Some(value)) => format!("jz {value:04x}"),
        (Opcode::Jnz, Some(value)) => format!("jnz {value:04x}"),
        _ => op.name().to_string(),
    }
}

fn parse_addr(text: &str) -> Result<usize, String> {
    let trimmed = text.trim();
    let digits = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    usize::from_str_radix(digits, 16)
        .map_err(|_| format!("invalid address {text:?} (hex expected)"))
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("bfppdbg {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }

    let compat = args.iter().any(|a| a == "--compat");
    let Some(path) = args.iter().find(|a| a.as_str() != "--compat") else {
        eprintln!("bfppdbg: no input file\n");
        eprint!("{USAGE}");
        return ExitCode::FAILURE;
    };

    match run(path, compat) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("bfppdbg: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(path: &str, compat: bool) -> Result<(), String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;

    let dialect = if compat {
        Dialect::Brainfuck
    } else {
        Dialect::Bfpp
    };

    let dbg = if bytes.starts_with(&format::MAGIC) {
        if compat {
            eprintln!("bfppdbg: note: --compat has no effect on a compiled .bff file");
        }
        Debugger::from_bytecode(&bytes, Config::default()).map_err(|e| e.to_string())?
    } else {
        let text = String::from_utf8_lossy(&bytes);
        Debugger::from_source_in(&text, dialect, Config::default()).map_err(|e| e.to_string())?
    };

    let mut repl = Repl { dbg };
    println!("bfppdbg — bf++ debugger. Type 'help' for commands.");
    repl.repl();
    Ok(())
}
