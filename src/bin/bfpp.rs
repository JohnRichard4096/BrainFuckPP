//! Command-line front end for bf++.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::process::ExitCode;

use bfpp::{Config, Dialect, Vm, compile_in, disassemble, format};

const USAGE: &str = "\
bfpp — bf++ runner: compile or run Brainfuck

USAGE:
    bfpp [OPTIONS] <FILE>
    bfpp [OPTIONS] -e <CODE>

ARGS:
    <FILE>    Path to a .bf source file or a .bff bytecode file,
              or '-' to read from stdin

OPTIONS:
    -e, --eval <CODE>      Run CODE directly instead of reading a file
    -d, --disassemble      Print the compiled bytecode instead of running it
        --symbols          With -d, echo source symbols instead of mnemonics
    -n, --max-steps <N>    Abort after N executed instructions
    -s, --tape-size <N>    Initial number of cells [default: 30000]
        --no-eof-clear     Leave the cell untouched on input EOF
                           (default zeroes it)
        --compat           Brainfuck compatibility: drop every bf++ token,
                           so the program runs as plain Brainfuck
    -h, --help             Print this help
    -V, --version          Print version

SOURCE SYNTAX:
    + - < > [ ] . ,        the eight commands, all aimed at the tape
    { } ^ v                register arithmetic and register selection
    @ * : !                the four bridges between tape and registers
    %& %| %~ %^ %< %>      bitwise and / or / not / xor / shl / shr
    %S                     syscall: R0 picks the call, R2:R3 the block
    %I %A %L %W            wide addressing: indirect, address, load, store
    //                     comment to end of line, commands inside are ignored
    anything else          ignored, except a stray '%'

    Source may span any number of lines.

    Two orthogonal axes: the tape (head moved by > <) and four 8-bit registers
    (selection moved by ^ v). + - . , [ ] always act on the tape; { } act on the
    selected register. @ * : ! move values and addresses across, and never move
    the selection themselves.

    A '%' token is two characters and is never split: '%' with no selector after
    it is a compile error. Bitwise operations read the sibling register
    R[rptr ^ 1] and write R[rptr]; '%<' and '%>' take their count from the
    sibling and give zero at 8 or more.

NOTES:
    A file starting with the .bff magic is loaded as bytecode and checked
    against the current compiler version; anything else is compiled as source.
    The tape grows to the right on demand; moving left of cell 0 is an error.
    Cells are 8-bit and wrap around. ':' and '!' address 0..=255; the wide forms
    '%A' and '%I' address 0..=65535 through the register pair.

EXAMPLES:
    bfpp examples/hello.bf
    bfpp examples/multiline.bf
    bfpp -d examples/add.bf
    bfpp -d --symbols examples/add.bf
    bfpp -e '++++++++[>++++<-]>.' | xxd
    echo 'hello' | bfpp examples/echo.bf
    bfpp --max-steps 1000000 suspicious.bf
";

enum Cli {
    Help,
    Version,
    Run(Args),
}

enum Source {
    File(String),
    Inline(String),
    Stdin,
}

struct Args {
    source: Source,
    config: Config,
    disassemble: bool,
    symbols: bool,
    compat: bool,
}

fn main() -> ExitCode {
    match bfpp::native::embedded() {
        Ok(None) => run_cli(),
        Ok(Some(blob)) => match format::decode(&blob)
            .map_err(|e| e.to_string())
            .and_then(|(_, code)| execute(code, Config::default(), true))
        {
            Ok(status) => status,
            Err(err) => {
                eprintln!("bfpp: {err}");
                ExitCode::FAILURE
            }
        },
        Err(err) => {
            eprintln!("bfpp: cannot read embedded program: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run_cli() -> ExitCode {
    match parse_args(env::args().collect()) {
        Ok(Cli::Help) => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Cli::Version) => {
            println!("bfpp {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Cli::Run(args)) => match run(args) {
            Ok(code) => code,
            Err(msg) => {
                eprintln!("bfpp: {msg}");
                ExitCode::FAILURE
            }
        },
        Err(msg) => {
            eprintln!("bfpp: {msg}\n");
            eprint!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(argv: Vec<String>) -> Result<Cli, String> {
    let mut config = Config::default();
    let mut source: Option<Source> = None;
    let mut disassemble = false;
    let mut symbols = false;
    let mut compat = false;
    let mut positional_only = false;
    let mut it = argv.into_iter().skip(1);

    while let Some(arg) = it.next() {
        if positional_only {
            set_positional(&mut source, arg)?;
            continue;
        }

        match arg.as_str() {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(Cli::Help),
            "-V" | "--version" => return Ok(Cli::Version),
            "-d" | "--disassemble" => disassemble = true,
            "--symbols" => symbols = true,
            "-e" | "--eval" => {
                let code = it.next().ok_or("--eval needs a value")?;
                if source.is_some() {
                    return Err("give either a file or --eval, not both".into());
                }
                source = Some(Source::Inline(code));
            }
            "-n" | "--max-steps" => {
                let raw = it.next().ok_or("--max-steps needs a value")?;
                let n: u64 = raw.parse().map_err(|_| {
                    format!("--max-steps expects a non-negative integer, got {raw:?}")
                })?;
                config.max_steps = Some(n);
            }
            "-s" | "--tape-size" => {
                let raw = it.next().ok_or("--tape-size needs a value")?;
                let n: usize = raw
                    .parse()
                    .map_err(|_| format!("--tape-size expects a positive integer, got {raw:?}"))?;
                if n == 0 {
                    return Err("--tape-size must be at least 1".into());
                }
                config.tape_size = n;
            }
            "--no-eof-clear" => config.eof_clears_cell = false,
            "--compat" => compat = true,
            other if other.starts_with('-') && other != "-" => {
                return Err(format!("unknown option {other:?}"));
            }
            _ => set_positional(&mut source, arg)?,
        }
    }

    let source = source.ok_or("no input: pass a file or --eval <CODE>")?;
    Ok(Cli::Run(Args {
        source,
        config,
        disassemble,
        symbols,
        compat,
    }))
}

fn set_positional(slot: &mut Option<Source>, arg: String) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("unexpected extra argument {arg:?}"));
    }
    *slot = Some(if arg == "-" {
        Source::Stdin
    } else {
        Source::File(arg)
    });
    Ok(())
}

fn run(args: Args) -> Result<ExitCode, String> {
    let (bytes, program_stdin) = match &args.source {
        Source::Inline(code) => (code.as_bytes().to_vec(), true),
        Source::File(path) => {
            let bytes = fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
            (bytes, true)
        }
        Source::Stdin => {
            let mut buf = Vec::new();
            io::stdin()
                .read_to_end(&mut buf)
                .map_err(|e| format!("cannot read source from stdin: {e}"))?;
            (buf, false)
        }
    };

    let dialect = if args.compat {
        Dialect::Brainfuck
    } else {
        Dialect::Bfpp
    };
    if args.compat && bytes.starts_with(&format::MAGIC) {
        eprintln!("bfpp: note: --compat has no effect on a compiled .bff file");
    }
    let code = load_code(&bytes, dialect)?;

    if args.disassemble {
        if args.symbols {
            print!("{}", disassemble_symbols(&code));
        } else {
            print!("{}", disassemble(&code));
        }
        return Ok(ExitCode::SUCCESS);
    }

    execute(code, args.config, program_stdin)
}

fn execute(code: Vec<u8>, config: Config, program_stdin: bool) -> Result<ExitCode, String> {
    let mut vm = Vm::new(code, config);

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut output = io::BufWriter::new(stdout.lock());

    if program_stdin {
        let mut input = stdin.lock();
        vm.run(&mut input, &mut output).map_err(|e| e.to_string())?;
    } else {
        // The source consumed stdin, so the program itself gets no input.
        vm.run(&mut io::empty(), &mut output)
            .map_err(|e| e.to_string())?;
    }

    output.flush().map_err(|e| e.to_string())?;

    // `%S` number 0 hands the host a status; everything else is success.
    Ok(match vm.exit_code() {
        Some(status) => ExitCode::from(status),
        None => ExitCode::SUCCESS,
    })
}

/// Render the code with source symbols instead of mnemonics, one instruction
/// per line. `radd` picks `{` or `}` from the sign of its operand.
fn disassemble_symbols(code: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let mut pc = 0usize;
    while pc < code.len() {
        let start = pc;
        match bfpp::decode_at(code, pc) {
            Some((op, operand, next)) => {
                let text = op.symbol(operand).unwrap_or(op.name());
                let _ = writeln!(out, "{start:04x}  {text}");
                pc = next;
            }
            None => {
                let _ = writeln!(out, "{start:04x}  .byte 0x{:02x}", code[pc]);
                pc += 1;
            }
        }
    }
    out
}

/// Turn raw input into bytecode: either unwrap a `.bff` container or compile
/// the bytes as source.
fn load_code(bytes: &[u8], dialect: Dialect) -> Result<Vec<u8>, String> {
    if !bytes.starts_with(&format::MAGIC) {
        let text = String::from_utf8_lossy(bytes);
        return compile_in(&text, dialect).map_err(|e| e.to_string());
    }

    let (header, code) = format::decode(bytes).map_err(|e| e.to_string())?;

    let current = format::compiler_version();
    if header.compiler_version != current {
        let (a, b, c) = header.compiler_version;
        let (x, y, z) = current;
        eprintln!("bfpp: note: bytecode built by bf++ {a}.{b}.{c}, running bf++ {x}.{y}.{z}");
    }

    Ok(code)
}
