//! bfppc — bf++ compiler: Brainfuck source to `.bff`.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use bfpp::{Dialect, compile_in, format};

const USAGE: &str = "\
bfppc — bf++ compiler: Brainfuck source to .bff

USAGE:
    bfppc <INPUT.bf> [OUTPUT.bff]

ARGS:
    <INPUT.bf>      Source file, or '-' to read from stdin
    [OUTPUT.bff]    Output path [default: the input path with a .bff
                    extension; stdout when the input is '-']

OPTIONS:
    -o, --output <FILE>   Output path, same as the positional form
    -q, --quiet           Do not print the summary line
        --compat          Brainfuck compatibility: drop every bf++ token, so
                          the bytecode uses only opcodes 0x00-0x06
    -h, --help            Print this help
    -V, --version         Print version

FILE FORMAT:
    magic b\"BFC\\0\", container version, compiler name and version,
    bytecode length, CRC-32, then the bytecode itself.

EXAMPLES:
    bfppc examples/hello.bf
    bfppc examples/hello.bf out.bff
    bfppc - < examples/hello.bf > hello.bff
    bfpp hello.bff
";

enum Cli {
    Help,
    Version,
    Run(Args),
}

struct Args {
    input: String,
    output: Option<String>,
    quiet: bool,
    compat: bool,
}

fn main() -> ExitCode {
    match parse_args(env::args().collect()) {
        Ok(Cli::Help) => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Cli::Version) => {
            println!("bfppc {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Cli::Run(args)) => match run(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(msg) => {
                eprintln!("bfppc: {msg}");
                ExitCode::FAILURE
            }
        },
        Err(msg) => {
            eprintln!("bfppc: {msg}\n");
            eprint!("{USAGE}");
            ExitCode::FAILURE
        }
    }
}

fn parse_args(argv: Vec<String>) -> Result<Cli, String> {
    let mut input: Option<String> = None;
    let mut output: Option<String> = None;
    let mut quiet = false;
    let mut compat = false;
    let mut positional_only = false;
    let mut it = argv.into_iter().skip(1);

    while let Some(arg) = it.next() {
        if positional_only {
            push_positional(&mut input, &mut output, arg)?;
            continue;
        }

        match arg.as_str() {
            "--" => positional_only = true,
            "-h" | "--help" => return Ok(Cli::Help),
            "-V" | "--version" => return Ok(Cli::Version),
            "-q" | "--quiet" => quiet = true,
            "--compat" => compat = true,
            "-o" | "--output" => {
                let value = it.next().ok_or("--output needs a value")?;
                if output.is_some() {
                    return Err("output given twice".into());
                }
                output = Some(value);
            }
            other if other.starts_with('-') && other != "-" => {
                return Err(format!("unknown option {other:?}"));
            }
            _ => push_positional(&mut input, &mut output, arg)?,
        }
    }

    let input = input.ok_or("no input: pass a source file")?;
    Ok(Cli::Run(Args {
        input,
        output,
        quiet,
        compat,
    }))
}

fn push_positional(
    input: &mut Option<String>,
    output: &mut Option<String>,
    arg: String,
) -> Result<(), String> {
    if input.is_none() {
        *input = Some(arg);
        Ok(())
    } else if output.is_none() {
        *output = Some(arg);
        Ok(())
    } else {
        Err(format!("unexpected extra argument {arg:?}"))
    }
}

fn run(args: Args) -> Result<(), String> {
    let source = if args.input == "-" {
        let mut buf = Vec::new();
        io::stdin()
            .read_to_end(&mut buf)
            .map_err(|e| format!("cannot read source from stdin: {e}"))?;
        String::from_utf8_lossy(&buf).into_owned()
    } else {
        let bytes =
            fs::read(&args.input).map_err(|e| format!("cannot read {}: {e}", args.input))?;
        String::from_utf8_lossy(&bytes).into_owned()
    };

    let dialect = if args.compat {
        Dialect::Brainfuck
    } else {
        Dialect::Bfpp
    };
    let code = compile_in(&source, dialect).map_err(|e| e.to_string())?;
    // A Brainfuck-dialect program uses nothing beyond 0x00-0x06, so the file is
    // honestly a format-1 container and any 1.x runner can read it.
    let version = if args.compat {
        1
    } else {
        format::FORMAT_VERSION
    };
    let blob = format::encode_with_version(&code, version);

    let output = args.output.unwrap_or_else(|| {
        if args.input == "-" {
            "-".to_string()
        } else {
            Path::new(&args.input)
                .with_extension("bff")
                .to_string_lossy()
                .into_owned()
        }
    });

    if output == "-" {
        let stdout = io::stdout();
        let mut handle = stdout.lock();
        handle
            .write_all(&blob)
            .map_err(|e| format!("cannot write to stdout: {e}"))?;
        handle.flush().map_err(|e| e.to_string())?;
    } else {
        fs::write(&output, &blob).map_err(|e| format!("cannot write {output}: {e}"))?;
        if !args.quiet {
            let (major, minor, patch) = format::compiler_version();
            eprintln!(
                "bfppc: {output}: {} bytes of bytecode, {} bytes total, bf++ {major}.{minor}.{patch}",
                code.len(),
                blob.len()
            );
        }
    }

    Ok(())
}
