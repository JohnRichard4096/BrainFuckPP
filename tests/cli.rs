//! End-to-end checks against the compiled `bfpp` binary.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn bfpp() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bfpp"))
}

fn bfppc() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bfppc"))
}

fn bfppdbg() -> Command {
    Command::new(env!("CARGO_BIN_EXE_bfppdbg"))
}

/// Drive bfppdbg with a script and return everything it printed.
fn run_bfppdbg(file: &str, script: &str) -> String {
    let mut child = bfppdbg()
        .arg(example(file))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(script.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    text
}

/// A per-process temp path, so parallel test runs do not collide.
fn temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("bfpp-test-{}-{name}", std::process::id()))
}

fn example(name: &str) -> String {
    format!("{}/examples/{name}", env!("CARGO_MANIFEST_DIR"))
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn standalone_source_uses_program_stdin_and_ignores_runner_flags() {
    let src = temp_file("native.bf");
    let exe = src.with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::write(&src, ",%S.").unwrap();
    let pack = bfppc()
        .args(["--native", "--compat", "-q"])
        .arg(&src)
        .output()
        .unwrap();
    assert!(pack.status.success(), "{pack:?}");
    assert!(pack.stderr.is_empty());
    std::fs::remove_file(src).unwrap();
    let mut child = Command::new(&exe)
        .arg("--help")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"Z").unwrap();
    let out = child.wait_with_output().unwrap();
    std::fs::remove_file(exe).unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"Z");
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn standalone_bff_preserves_exit_code_and_checks_corruption() {
    let input = temp_file("exit.bff");
    let exe = input.with_extension(std::env::consts::EXE_EXTENSION);
    let blob = bfpp::format::encode(&bfpp::compile(">>+++%S").unwrap());
    std::fs::write(&input, &blob).unwrap();
    let pack = bfppc()
        .args(["--native", "--runtime", env!("CARGO_BIN_EXE_bfpp")])
        .arg(&input)
        .arg("-o")
        .arg(&exe)
        .output()
        .unwrap();
    assert!(pack.status.success(), "{pack:?}");
    std::fs::remove_file(input).unwrap();
    assert_eq!(Command::new(&exe).output().unwrap().status.code(), Some(3));
    let mut bytes = std::fs::read(&exe).unwrap();
    let end = bytes.len() - 16;
    assert_eq!(&bytes[end - blob.len()..end], blob);
    bytes[end - 1] ^= 1;
    std::fs::write(&exe, &bytes).unwrap();
    assert!(!Command::new(&exe).output().unwrap().status.success());
    bytes[end..end + 8].fill(0xff);
    std::fs::write(&exe, &bytes).unwrap();
    let out = Command::new(&exe).arg("--help").output().unwrap();
    std::fs::remove_file(exe).unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid embedded"));
}

#[test]
fn native_rejects_invalid_bff_and_never_overwrites_files() {
    let bad = temp_file("broken.bff");
    let output = temp_file("existing");
    std::fs::write(&bad, b"not bytecode").unwrap();
    let result = bfppc()
        .arg("--native")
        .arg(&bad)
        .arg(&output)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!output.exists());
    let result = bfppc()
        .arg("--native")
        .arg(example("hello.bf"))
        .arg(&bad)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert_eq!(std::fs::read(&bad).unwrap(), b"not bytecode");
    std::fs::remove_file(bad).unwrap();
}

#[test]
fn hello_world_from_file() {
    let out = bfpp().arg(example("hello.bf")).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Hello World!\n");
}

#[test]
fn multi_line_file_with_comments() {
    let out = bfpp().arg(example("multiline.bf")).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "Hello World!\n");
}

#[test]
fn comments_in_a_file_are_ignored() {
    // add.bf opens with several // lines full of command characters.
    let mut child = bfpp()
        .arg(example("add.bf"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"34").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"7");
}

#[test]
fn eval_pipes_stdin_into_the_program() {
    let mut child = bfpp()
        .args(["-e", ",[.,]"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"ping").unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"ping");
}

#[test]
fn eval_accepts_multi_line_source() {
    let src = "// set 8, multiply by 4\n++++++++\n[>++++<-]\n>.";
    let out = bfpp().args(["-e", src]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b" ");
}

#[test]
fn source_can_come_from_stdin() {
    let mut child = bfpp()
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"++++++++[>++++<-]>.")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b" ");
}

#[test]
fn disassemble_prints_bytecode_without_running() {
    let out = bfpp().args(["-d", "-e", "+[>+<-]."]).output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("add 1"), "{text}");
    assert!(text.contains("jz"), "{text}");
    assert!(text.contains("jnz"), "{text}");
    assert!(text.contains("out"), "{text}");
    assert!(text.contains("halt"), "{text}");
}

#[test]
fn unbalanced_brackets_exit_nonzero() {
    let out = bfpp().args(["-e", "+[>+"]).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unmatched '['"));
}

#[test]
fn brackets_inside_comments_do_not_count() {
    let out = bfpp().args(["-e", "// [ ] [\n+++."]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, &[3]);
}

#[test]
fn missing_input_is_a_usage_error() {
    let out = bfpp().output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no input"));
}

#[test]
fn step_limit_is_enforced() {
    let out = bfpp().args(["-e", "+[]", "-n", "50"]).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("step limit"));
}

#[test]
fn bfppc_round_trips_through_a_bff_file() {
    let bff = temp_file("hello.bff");
    let _ = std::fs::remove_file(&bff);

    let compiled = bfppc().arg(example("hello.bf")).arg(&bff).output().unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    assert!(bff.exists());

    let ran = bfpp().arg(&bff).output().unwrap();
    assert!(ran.status.success());
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "Hello World!\n");

    let _ = std::fs::remove_file(&bff);
}

#[test]
fn bfppc_defaults_to_a_bff_extension() {
    let src = temp_file("default.bf");
    std::fs::copy(example("hello.bf"), &src).unwrap();
    let expected = src.with_extension("bff");
    let _ = std::fs::remove_file(&expected);

    let out = bfppc().arg(&src).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(expected.exists());

    let ran = bfpp().arg(&expected).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&ran.stdout), "Hello World!\n");

    let _ = std::fs::remove_file(&src);
    let _ = std::fs::remove_file(&expected);
}

#[test]
fn bfppc_can_write_to_stdout() {
    let mut child = bfppc()
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"++++++++[>++++<-]>.")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(&out.stdout[0..4], b"BFC\x00");

    // The blob should run straight through bfpp as well.
    let bff = temp_file("stdout.bff");
    std::fs::write(&bff, &out.stdout).unwrap();
    let ran = bfpp().arg(&bff).output().unwrap();
    assert_eq!(ran.stdout, b" ");
    let _ = std::fs::remove_file(&bff);
}

#[test]
fn bfppc_does_not_write_a_file_when_compilation_fails() {
    let bad = temp_file("bad.bf");
    let bff = temp_file("bad.bff");
    std::fs::write(&bad, b"+[>+").unwrap();
    let _ = std::fs::remove_file(&bff);

    let out = bfppc().arg(&bad).arg(&bff).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unmatched"));
    assert!(!bff.exists());

    let _ = std::fs::remove_file(&bad);
}

#[test]
fn bf_rejects_a_truncated_bff() {
    let bff = temp_file("truncated.bff");
    std::fs::write(&bff, b"BFC\x00\x01\x00junk").unwrap();

    let out = bfpp().arg(&bff).output().unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("shorter than"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let _ = std::fs::remove_file(&bff);
}

#[test]
fn bf_rejects_a_bff_with_a_broken_checksum() {
    let bff = temp_file("checksum.bff");
    let mut blob = bfpp::encode(&bfpp::compile("+++.").unwrap());
    let last = blob.len() - 1;
    blob[last] ^= 0xff;
    std::fs::write(&bff, &blob).unwrap();

    let out = bfpp().arg(&bff).output().unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("checksum"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let _ = std::fs::remove_file(&bff);
}

#[test]
fn bf_rejects_a_bff_from_a_foreign_compiler() {
    let bff = temp_file("foreign.bff");
    let mut blob = bfpp::encode(&bfpp::compile("+++.").unwrap());
    blob[6..22].fill(0);
    blob[6..10].copy_from_slice(b"evil");
    std::fs::write(&bff, &blob).unwrap();

    let out = bfpp().arg(&bff).output().unwrap();
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("compiled by"),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let _ = std::fs::remove_file(&bff);
}

#[test]
fn disassemble_works_on_a_bff_file() {
    let bff = temp_file("disasm.bff");
    let out = bfppc()
        .args(["-q"])
        .arg(example("hello.bf"))
        .arg(&bff)
        .output()
        .unwrap();
    assert!(out.status.success());

    let listing = bfpp().args(["-d"]).arg(&bff).output().unwrap();
    assert!(listing.status.success());
    assert!(String::from_utf8_lossy(&listing.stdout).contains("halt"));

    let _ = std::fs::remove_file(&bff);
}

#[test]
fn bfppdbg_disassembles_with_a_pc_marker() {
    let text = run_bfppdbg("hello.bf", "start\ndisas\nquit\n");
    assert!(text.contains("► 0000"), "{text}");
    assert!(text.contains("add 8"), "{text}");
    assert!(text.contains("jz 0096"), "{text}");
}

#[test]
fn bfppdbg_breaks_and_continues() {
    let text = run_bfppdbg("hello.bf", "start\nb 5\nc\ninfo registers\nquit\n");
    assert!(text.contains("Breakpoint 1 at 0x0005"), "{text}");
    assert!(text.contains("pc      0x0005"), "{text}");
}

#[test]
fn bfppdbg_next_steps_over_a_loop() {
    let text = run_bfppdbg("hello.bf", "start\nb 5\nc\nnext\ninfo registers\nquit\n");
    // After stepping over the loop the pc lands on its exit.
    assert!(text.contains("pc      0x0096"), "{text}");
}

#[test]
fn bfppdbg_runs_to_completion() {
    let text = run_bfppdbg("hello.bf", "run\nquit\n");
    assert!(text.contains("Hello World!"), "{text}");
    assert!(text.contains("[program exited]"), "{text}");
}

#[test]
fn bfppdbg_lists_source_for_bf_files() {
    let text = run_bfppdbg("multiline.bf", "start\nlist\nquit\n");
    assert!(text.contains("++++++++[>++++"), "{text}");
}

#[test]
fn bfppdbg_reports_unknown_commands_and_bad_addresses() {
    let text = run_bfppdbg("hello.bf", "bogus\nb zz\nd 9\nquit\n");
    assert!(text.contains("unknown command"), "{text}");
    assert!(text.contains("invalid address"), "{text}");
    assert!(text.contains("no breakpoint 9"), "{text}");
}

#[test]
fn bfppdbg_backtrace_shows_loop_frames() {
    let text = run_bfppdbg("hello.bf", "start\nstep\nstep\nbt\nquit\n");
    assert!(text.contains("loop 000a"), "{text}");
}

#[test]
fn c_header_is_shipped_and_complete() {
    let header = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("include/bfpp.h");
    let text = std::fs::read_to_string(&header).expect("include/bfpp.h");
    for needle in [
        "bfpp_debugger_new",
        "bfpp_debugger_from_bytecode",
        "bfpp_debugger_info",
        "bfpp_debugger_feed_input",
        "bfpp_last_error",
        "BfppDebugInfo",
        "stdout_data",
        "stderr_data",
    ] {
        assert!(text.contains(needle), "header is missing {needle}");
    }
}

// --- register extension ---------------------------------------------------

#[test]
fn registers_print_a_without_touching_the_tape_until_store() {
    let src = format!("^{}*v.", "{".repeat(65));
    let out = bfpp().arg("-e").arg(&src).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"A");
}

#[test]
fn indirect_addressing_reads_through_a_register() {
    // tape[3] = 3, R1 = 3, jump back to 3, R2 = tape[3], store, print.
    let out = bfpp().arg("-e").arg(">>>+++^:<<<!^@*v.").output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, &[3]);
}

#[test]
fn brainfuck_programs_are_unaffected_by_the_extension() {
    // The same source must behave identically whether or not the extension
    // exists: `+ - > < . , [ ]` never look at the register selection.
    let plain = bfpp().arg("-e").arg("+++[>++++<-]>.").output().unwrap();
    let noisy = bfpp().arg("-e").arg("+++[>++++<-]^v>.").output().unwrap();
    assert!(plain.status.success());
    assert!(noisy.status.success());
    assert_eq!(plain.stdout, noisy.stdout);
}

#[test]
fn addr_overflow_is_a_fault_with_a_register_dump() {
    let src = format!("{}^:", ">".repeat(300));
    let out = bfpp().arg("-e").arg(&src).output().unwrap();
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(text.contains("does not fit in an 8-bit register"), "{text}");
    assert!(text.contains("rptr=R1"), "{text}");
    assert!(text.contains("R0="), "{text}");
}

#[test]
fn disassemble_can_echo_source_symbols() {
    let out = bfpp()
        .arg("-d")
        .arg("--symbols")
        .arg("-e")
        .arg("^+++*v.")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("^"), "{text}");
    assert!(text.contains("v"), "{text}");
    assert!(text.contains("*"), "{text}");
    assert!(text.contains("halt"), "{text}");
}

#[test]
fn bfppdbg_shows_the_register_file() {
    let text = run_bfppdbg("hello.bf", "start\nstep\ninfo registers\nquit\n");
    assert!(text.contains("R0"), "{text}");
    assert!(text.contains("R3"), "{text}");
    assert!(text.contains("rptr"), "{text}");
}

#[test]
fn bitwise_tokens_compile_and_run() {
    // 12 & 10 = 8, entirely on the register axis.
    let out = bfpp()
        .arg("-e")
        .arg("{{{{{{{{{{{{^{{{{{{{{{{v%&*.")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, vec![8]);
}

#[test]
fn wide_addressing_reaches_past_a_byte() {
    // R0:R1 = 300, jump there, bump the cell, print it.
    let mut src = "{".repeat(44);
    src.push_str("^{v%I+.");
    let out = bfpp().arg("-e").arg(&src).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, vec![1]);
}

#[test]
fn syscall_exit_becomes_the_process_status() {
    let out = bfpp().arg("-e").arg(">>+++%S").output().unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert!(out.stdout.is_empty());
}

#[test]
fn syscall_write_emits_a_buffer() {
    // "hi" at tape[16..18]; block at 0 with arg0 = 16, arg1 = 2; R0 = 2.
    let mut program = ">".repeat(16);
    program.push_str(&"+".repeat(b'h' as usize));
    program.push('>');
    program.push_str(&"+".repeat(b'i' as usize));
    program.push_str(&"<".repeat(17));
    program.push_str(">>");
    program.push_str(&"+".repeat(16));
    program.push_str(">>++");
    program.push_str(&"{".repeat(2));
    program.push_str("%S");

    let out = bfpp().arg("-e").arg(&program).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"hi");
}

#[test]
fn a_stray_prefix_is_a_compile_error() {
    let out = bfpp().arg("-e").arg("%").output().unwrap();
    assert!(!out.status.success());
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(text.contains("selector"), "{text}");
}

#[test]
fn compat_mode_runs_a_bfpp_program_as_plain_brainfuck() {
    // In bf++ this exits silently; in compat mode the extension is dropped and
    // the remaining `+++.` prints 3.
    let out = bfpp()
        .arg("--compat")
        .arg("-e")
        .arg("+++{^@*:!v%&%S.")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, vec![3]);
}

#[test]
fn compat_mode_compiles_to_primitive_opcodes_only() {
    let bff = temp_file("compat.bff");
    let out = bfppc()
        .arg("--compat")
        .arg(example("registers.bf"))
        .arg("-o")
        .arg(&bff)
        .output()
        .unwrap();
    assert!(out.status.success());

    // The register program collapses to just `out` and `halt`.
    let listing = bfpp().arg("-d").arg(&bff).output().unwrap();
    let text = String::from_utf8_lossy(&listing.stdout);
    assert!(text.contains("out"), "{text}");
    assert!(text.contains("halt"), "{text}");
    assert!(!text.contains("radd"), "{text}");
    assert!(!text.contains("store"), "{text}");
    let _ = std::fs::remove_file(&bff);
}

#[test]
fn compat_mode_is_ignored_for_a_compiled_file() {
    let bff = temp_file("compat-note.bff");
    let built = bfppc()
        .arg(example("hello.bf"))
        .arg("-o")
        .arg(&bff)
        .output()
        .unwrap();
    assert!(built.status.success());

    let out = bfpp().arg("--compat").arg(&bff).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"Hello World!\n");
    let note = String::from_utf8_lossy(&out.stderr);
    assert!(note.contains("no effect"), "{note}");
    let _ = std::fs::remove_file(&bff);
}

#[test]
fn compat_mode_writes_a_format_1_container() {
    // A Brainfuck-dialect program uses nothing past 0x06, so the file is
    // honestly a format-1 container and any 1.x runner can read it.
    let compat = temp_file("compat-v1.bff");
    let full = temp_file("compat-v2.bff");

    assert!(
        bfppc()
            .arg("--compat")
            .arg(example("registers.bf"))
            .arg("-o")
            .arg(&compat)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(
        bfppc()
            .arg(example("registers.bf"))
            .arg("-o")
            .arg(&full)
            .output()
            .unwrap()
            .status
            .success()
    );

    let version = |path: &PathBuf| {
        let blob = std::fs::read(path).unwrap();
        u16::from_le_bytes([blob[4], blob[5]])
    };
    assert_eq!(version(&compat), 1);
    assert_eq!(version(&full), 2);

    // And the lower version still runs.
    let out = bfpp().arg(&compat).output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, vec![0]);

    let _ = std::fs::remove_file(&compat);
    let _ = std::fs::remove_file(&full);
}
