//! The examples are the specification by example: between them they must use
//! every symbol the language has, and each one must produce the output its
//! comment claims.
//!
//! `examples/` holds bf++ programs. `examples/bf/` holds original Brainfuck,
//! written so that it runs on any implementation — the comments there contain
//! no command characters, so even a compiler without comment syntax sees a
//! no-op line.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use bfpp::{Config, Dialect, Vm, compile, compile_in};

/// Every symbol the source language defines: the seventeen single characters
/// and the eleven `%` tokens.
const SYMBOLS: &[&str] = &[
    "+", "-", ">", "<", ".", ",", "[", "]", "{", "}", "^", "v", "@", "*", ":", "!", "%&", "%|",
    "%~", "%^", "%<", "%>", "%S", "%I", "%A", "%L", "%W",
];

/// The eight commands original Brainfuck has.
const ORIGINAL: &[&str] = &["+", "-", ">", "<", ".", ",", "[", "]"];

fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples")
}

fn bf_files_in(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "bf"))
        .collect();
    files.sort();
    files
}

/// bf++ examples, at the top of `examples/`.
fn example_files() -> Vec<PathBuf> {
    bf_files_in(&examples_dir())
}

/// Original Brainfuck examples, in `examples/bf/`.
fn bf_example_files() -> Vec<PathBuf> {
    bf_files_in(&examples_dir().join("bf"))
}

/// Split source into tokens, dropping comments. `%` plus its selector is one
/// token, which is the whole point of the prefix.
fn tokens(source: &str) -> Vec<String> {
    let bytes = source.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes[i] == b'%'
            && let Some(&selector) = bytes.get(i + 1)
        {
            out.push(format!("%{}", selector as char));
            i += 2;
            continue;
        }
        let ch = bytes[i] as char;
        if !ch.is_whitespace() {
            out.push(ch.to_string());
        }
        i += 1;
    }
    out
}

#[test]
fn every_symbol_appears_in_some_example() {
    let mut seen: Vec<String> = Vec::new();
    for path in example_files() {
        let source = std::fs::read_to_string(&path).expect("read example");
        for token in tokens(&source) {
            if !seen.contains(&token) {
                seen.push(token);
            }
        }
    }

    let missing: Vec<&str> = SYMBOLS
        .iter()
        .copied()
        .filter(|symbol| !seen.iter().any(|s| s == symbol))
        .collect();
    assert!(missing.is_empty(), "no example uses {missing:?}");

    let unknown: Vec<&String> = seen
        .iter()
        .filter(|token| !SYMBOLS.contains(&token.as_str()))
        .collect();
    assert!(
        unknown.is_empty(),
        "examples contain non-symbols {unknown:?}"
    );
}

#[test]
fn pure_brainfuck_examples_use_only_the_eight_original_commands() {
    for path in bf_example_files() {
        let source = std::fs::read_to_string(&path).expect("read example");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        for token in tokens(&source) {
            assert!(
                ORIGINAL.contains(&token.as_str()),
                "{name} uses {token}, which is not original Brainfuck"
            );
        }
    }
}

#[test]
fn pure_brainfuck_examples_compile_the_same_in_both_dialects() {
    // The point of the dialect switch is that it changes nothing for a program
    // that never used the extension.
    for path in bf_example_files() {
        let source = std::fs::read_to_string(&path).expect("read example");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let as_bfpp = compile_in(&source, Dialect::Bfpp).unwrap_or_else(|e| panic!("{name}: {e}"));
        let as_bf =
            compile_in(&source, Dialect::Brainfuck).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(as_bfpp, as_bf, "{name} is not dialect-neutral");
    }
}

/// Run one example and return its output and exit status.
fn run_file(path: &Path, input: &[u8]) -> (Vec<u8>, Option<u8>) {
    let name = path.display();
    let source = std::fs::read_to_string(path).expect("read example");
    let code = compile(&source).unwrap_or_else(|e| panic!("{name}: {e}"));

    let mut vm = Vm::new(code, Config::default());
    let mut out = Vec::new();
    let mut stdin = Cursor::new(input.to_vec());
    vm.run(&mut stdin, &mut out)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    (out, vm.exit_code())
}

fn run_example(name: &str, input: &[u8]) -> (Vec<u8>, Option<u8>) {
    run_file(&examples_dir().join(name), input)
}

fn run_bf_example(name: &str, input: &[u8]) -> (Vec<u8>, Option<u8>) {
    run_file(&examples_dir().join("bf").join(name), input)
}

#[test]
fn examples_produce_the_output_their_comments_claim() {
    let cases: &[(&str, &[u8], &[u8])] = &[
        ("hello.bf", b"", b"Hello World!\n"),
        ("multiline.bf", b"", b"Hello World!\n"),
        ("add.bf", b"34", b"7"),
        ("echo.bf", b"abc", b"abc"),
        ("registers.bf", b"", b"A"),
        ("indirect.bf", b"", &[0x03]),
        ("decrement.bf", b"", b"321"),
        ("bitwise.bf", b"", &[0x08, 0x0e, 0x06, 0xf3]),
        ("shift.bf", b"", &[0x10, 0x10, 0x00]),
        ("wide.bf", b"", &[0x34, 0x2c]),
    ];

    for (name, input, expected) in cases {
        let (out, status) = run_example(name, input);
        assert_eq!(out, *expected, "{name} printed the wrong bytes");
        assert_eq!(status, None, "{name} should halt, not exit");
    }
}

#[test]
fn pure_brainfuck_examples_produce_the_output_their_comments_claim() {
    let cases: &[(&str, &[u8], &[u8])] = &[
        ("hello.bf", b"", b"Hello World!\n"),
        ("cat.bf", b"abc", b"abc"),
        ("reverse.bf", b"abc", b"cba"),
    ];

    for (name, input, expected) in cases {
        let (out, status) = run_bf_example(name, input);
        assert_eq!(out, *expected, "{name} printed the wrong bytes");
        assert_eq!(status, None, "{name} should halt, not exit");
    }
}

#[test]
fn the_syscall_example_writes_then_exits() {
    let (out, status) = run_example("syscall.bf", b"");
    assert_eq!(out, b"hi\n");
    assert_eq!(status, Some(0));
}

#[test]
fn every_example_is_listed_in_the_output_table() {
    // A new example that nobody runs is a claim nobody checks.
    let listed: Vec<String> = [
        "hello.bf",
        "multiline.bf",
        "add.bf",
        "echo.bf",
        "registers.bf",
        "indirect.bf",
        "decrement.bf",
        "bitwise.bf",
        "shift.bf",
        "wide.bf",
        "syscall.bf",
        "bf/hello.bf",
        "bf/cat.bf",
        "bf/reverse.bf",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    let mut found: Vec<String> = example_files()
        .iter()
        .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    found.extend(
        bf_example_files()
            .iter()
            .map(|p| format!("bf/{}", p.file_name().unwrap().to_string_lossy())),
    );

    for name in &found {
        assert!(listed.contains(name), "{name} has no expected output");
    }
}
