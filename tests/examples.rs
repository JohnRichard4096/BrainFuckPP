//! The examples are the specification by example: between them they must use
//! every symbol the language has, and each one must produce the output its
//! comment claims.

use std::io::Cursor;
use std::path::PathBuf;

use bfpp::{Config, Vm, compile};

/// Every symbol the source language defines: the seventeen single characters
/// and the eleven `%` tokens.
const SYMBOLS: &[&str] = &[
    "+", "-", ">", "<", ".", ",", "[", "]", "{", "}", "^", "v", "@", "*", ":", "!", "%&", "%|",
    "%~", "%^", "%<", "%>", "%S", "%I", "%A", "%L", "%W",
];

fn examples_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples")
}

fn example_files() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(examples_dir())
        .expect("examples directory")
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.extension().is_some_and(|ext| ext == "bf"))
        .collect();
    files.sort();
    files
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

/// Run one example and return its output and exit status.
fn run_example(name: &str, input: &[u8]) -> (Vec<u8>, Option<u8>) {
    let path = examples_dir().join(name);
    let source = std::fs::read_to_string(&path).expect("read example");
    let code = compile(&source).unwrap_or_else(|e| panic!("{name}: {e}"));

    let mut vm = Vm::new(code, Config::default());
    let mut out = Vec::new();
    let mut stdin = Cursor::new(input.to_vec());
    vm.run(&mut stdin, &mut out)
        .unwrap_or_else(|e| panic!("{name}: {e}"));
    (out, vm.exit_code())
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
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();

    for path in example_files() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(listed.contains(&name), "{name} has no expected output");
    }
}
