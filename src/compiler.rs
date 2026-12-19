//! Source to bytecode.
//!
//! The compiler walks the source once, folds runs of one command family into a
//! single instruction, and resolves loop targets by backpatching. Line comments
//! start with `//` and run to the end of the line; everything in them is
//! ignored, including characters that would otherwise be commands.
//!
//! Two axes, two symbol sets. `+ - > < . , [ ]` only ever touch the tape, and
//! `{ } ^ v` only ever touch the register file, so a Brainfuck fragment keeps
//! its meaning no matter where it is pasted. The four bridge instructions
//! `@ * : !` are the only place the axes meet.
//!
//! `%` introduces a two-character token: the prefix plus one selector. `%&`
//! is one command, not `%` followed by `&`, so the unit of independence is the
//! token rather than the character. A `%` with no selector after it is a
//! compile error — the first character in the language that can fail to
//! compile instead of being ignored.
//!
//! [`Dialect::Brainfuck`] turns the extension off: every extension token is
//! consumed and dropped, so the program runs as plain Brainfuck. Comments are
//! lexical rather than semantic, so `//` still swallows its line in both
//! dialects.

use crate::Error;
use crate::bytecode::{self, Opcode};

/// Which commands the compiler recognises.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dialect {
    /// bf++: Brainfuck plus the register, bitwise, syscall and wide-address
    /// extensions.
    #[default]
    Bfpp,
    /// Plain Brainfuck. Every extension token is consumed and dropped, so the
    /// result uses only opcodes `0x00`–`0x06`.
    Brainfuck,
}

/// Whether a byte starts a bf++ extension token.
fn is_extension(byte: u8) -> bool {
    matches!(
        byte,
        b'{' | b'}' | b'^' | b'v' | b'@' | b'*' | b':' | b'!' | b'%'
    )
}

/// Compile Brainfuck source into bytecode.
///
/// ```
/// let code = bfpp::compile("+++.").unwrap();
/// assert_eq!(code.len(), 7); // add 3 (5 bytes), out (1), halt (1)
/// ```
pub fn compile(source: &str) -> Result<Vec<u8>, Error> {
    compile_in(source, Dialect::Bfpp)
}

/// Compile in a specific dialect.
///
/// ```
/// use bfpp::compiler::{compile_in, Dialect};
///
/// // The extension is dropped, so this is just `+++.`
/// let plain = compile_in("+++{^@*:!v%&%S.", Dialect::Brainfuck).unwrap();
/// assert_eq!(plain, compile_in("+++.", Dialect::Brainfuck).unwrap());
/// ```
pub fn compile_in(source: &str, dialect: Dialect) -> Result<Vec<u8>, Error> {
    compile_with_spans_in(source, dialect).map(|(code, _)| code)
}

/// Compile and also return, for every instruction, the byte offset in the
/// source it came from. The debugger uses this for source listings.
///
/// ```
/// let (code, spans) = bfpp::compile_with_spans("+.").unwrap();
/// assert_eq!(spans.len(), 3); // add, out, halt
/// assert_eq!(spans[0], 0);
/// assert_eq!(spans[1], 1);
/// ```
pub fn compile_with_spans(source: &str) -> Result<(Vec<u8>, Vec<usize>), Error> {
    compile_with_spans_in(source, Dialect::Bfpp)
}

/// Compile in a specific dialect, keeping the source spans.
pub fn compile_with_spans_in(
    source: &str,
    dialect: Dialect,
) -> Result<(Vec<u8>, Vec<usize>), Error> {
    Compiler::new(dialect).run(source)
}

/// Which unit a run of commands is aimed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// `+ -`: the tape cell under the head.
    Add,
    /// `> <`: the head itself.
    Move,
    /// `{ }`: the selected register.
    Radd,
    /// `^ v`: the register selection.
    Focus,
}

/// A run of same-family commands waiting to be folded into one instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    None,
    Run { family: Family, delta: i64 },
}

struct LoopFrame {
    /// Offset of the `jz` operand, so it can be patched at the closing bracket.
    operand_pos: usize,
    /// Byte offset in the source, for error messages.
    source_offset: usize,
}

struct Compiler {
    dialect: Dialect,
    code: Vec<u8>,
    loops: Vec<LoopFrame>,
    pending: Pending,
    /// Source offset of the first command in the pending run.
    pending_offset: usize,
    /// Source offset for each emitted instruction, parallel to `code`.
    spans: Vec<usize>,
    /// The last bitwise instruction emitted, with the offset it starts at, so
    /// the next one can fold against it. Cleared by any other emission.
    last_bitwise: Option<(Opcode, usize)>,
}

impl Compiler {
    fn new(dialect: Dialect) -> Self {
        Compiler {
            dialect,
            code: Vec::new(),
            loops: Vec::new(),
            pending: Pending::None,
            pending_offset: 0,
            spans: Vec::new(),
            last_bitwise: None,
        }
    }

    fn run(mut self, source: &str) -> Result<(Vec<u8>, Vec<usize>), Error> {
        let bytes = source.as_bytes();
        let mut i = 0usize;

        while i < bytes.len() {
            let byte = bytes[i];

            // `//` swallows the rest of the line, commands included.
            if byte == b'/' && bytes.get(i + 1) == Some(&b'/') {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }

            // In Brainfuck mode an extension token is consumed and dropped, so
            // the program runs as if the extension did not exist. `%` carries a
            // selector, and both halves go together: dropping only the prefix
            // would turn `%<` into a move.
            if self.dialect == Dialect::Brainfuck && is_extension(byte) {
                i += if byte == b'%' && i + 1 < bytes.len() {
                    2
                } else {
                    1
                };
                continue;
            }

            match byte {
                b'+' => self.accumulate(Family::Add, 1, i),
                b'-' => self.accumulate(Family::Add, -1, i),
                b'>' => self.accumulate(Family::Move, 1, i),
                b'<' => self.accumulate(Family::Move, -1, i),
                b'{' => self.accumulate(Family::Radd, 1, i),
                b'}' => self.accumulate(Family::Radd, -1, i),
                b'^' => self.accumulate(Family::Focus, 1, i),
                b'v' => self.accumulate(Family::Focus, -1, i),
                b'.' => {
                    self.flush();
                    self.emit(Opcode::Out, None, i);
                }
                b',' => {
                    self.flush();
                    self.emit(Opcode::In, None, i);
                }
                b'@' => {
                    self.flush();
                    self.emit(Opcode::Load, None, i);
                }
                b'*' => {
                    self.flush();
                    self.emit(Opcode::Store, None, i);
                }
                b':' => {
                    self.flush();
                    self.emit(Opcode::Addr, None, i);
                }
                b'!' => {
                    self.flush();
                    self.emit(Opcode::Ind, None, i);
                }
                b'[' => {
                    self.flush();
                    let start = self.emit(Opcode::Jz, Some(0), i);
                    self.loops.push(LoopFrame {
                        operand_pos: start + 1,
                        source_offset: i,
                    });
                }
                b']' => {
                    self.flush();
                    let frame = self.loops.pop().ok_or(Error::UnmatchedClose(i))?;
                    // Loop back to the instruction right after the `jz`.
                    let body = (frame.operand_pos + bytecode::OPERAND_SIZE) as u32;
                    self.emit(Opcode::Jnz, Some(body), i);
                    // The `jz` skips past the `jnz` when the cell is zero.
                    let exit = self.code.len() as u32;
                    bytecode::patch(&mut self.code, frame.operand_pos, exit);
                }
                b'%' => {
                    let selector = bytes.get(i + 1).copied().ok_or(Error::DanglingPrefix(i))?;
                    let op = match selector {
                        b'&' => Opcode::And,
                        b'|' => Opcode::Or,
                        b'~' => Opcode::Not,
                        b'^' => Opcode::Xor,
                        b'<' => Opcode::Shl,
                        b'>' => Opcode::Shr,
                        b'S' => Opcode::Syscall,
                        b'I' => Opcode::Indw,
                        b'A' => Opcode::Addrw,
                        b'L' => Opcode::Loadw,
                        b'W' => Opcode::Storew,
                        other => {
                            return Err(Error::BadSelector {
                                offset: i,
                                selector: other as char,
                            });
                        }
                    };
                    self.emit_bitwise(op, i);
                    // The selector is part of the same token.
                    i += 1;
                }
                _ => {}
            }

            i += 1;
        }

        self.flush();

        if let Some(frame) = self.loops.pop() {
            return Err(Error::UnmatchedOpen(frame.source_offset));
        }

        let tail = source.len().saturating_sub(1);
        self.emit(Opcode::Halt, None, tail);
        Ok((self.code, self.spans))
    }

    /// Emit an instruction and remember where in the source it came from.
    ///
    /// Any emission ends a bitwise fold run, which is what stops `%&^%&` from
    /// collapsing: the `^` in the middle targets a different register.
    fn emit(&mut self, op: Opcode, operand: Option<u32>, source_offset: usize) -> usize {
        self.last_bitwise = None;
        self.emit_raw(op, operand, source_offset)
    }

    fn emit_raw(&mut self, op: Opcode, operand: Option<u32>, source_offset: usize) -> usize {
        let start = bytecode::emit(&mut self.code, op, operand);
        self.spans.push(source_offset);
        start
    }

    /// Emit a bitwise instruction, folding it against the previous one when the
    /// algebra allows.
    ///
    /// `%^` and `%~` are self-inverse, so two of them cancel and both bytes
    /// disappear. `%&` and `%|` are idempotent, so the second one is dropped.
    /// Shifts obey no such law and always emit.
    fn emit_bitwise(&mut self, op: Opcode, source_offset: usize) {
        self.flush();
        if let Some((last_op, start)) = self.last_bitwise
            && last_op == op
        {
            match op {
                Opcode::Xor | Opcode::Not => {
                    self.code.truncate(start);
                    self.spans.pop();
                    self.last_bitwise = None;
                    return;
                }
                Opcode::And | Opcode::Or => return,
                _ => {}
            }
        }
        let start = self.emit_raw(op, None, source_offset);
        self.last_bitwise = Some((op, start));
    }

    /// Fold a command into the pending run, flushing first when the family
    /// changes. Keeping families apart is what preserves the order of `>+<`,
    /// and what stops `{+` from being read as "add two to one unit".
    fn accumulate(&mut self, family: Family, delta: i64, source_offset: usize) {
        if let Pending::Run {
            family: pending_family,
            delta: pending_delta,
        } = &mut self.pending
            && *pending_family == family
        {
            *pending_delta += delta;
            return;
        }

        self.flush();
        self.pending = Pending::Run { family, delta };
        self.pending_offset = source_offset;
    }

    fn flush(&mut self) {
        let offset = self.pending_offset;
        let Pending::Run { family, delta } = std::mem::replace(&mut self.pending, Pending::None)
        else {
            return;
        };

        match family {
            Family::Add if delta != 0 => {
                self.emit(Opcode::Add, Some(delta as i32 as u32), offset);
            }
            Family::Move if delta != 0 => {
                self.emit(Opcode::Move, Some(delta as i32 as u32), offset);
            }
            Family::Radd if delta != 0 => {
                self.emit(Opcode::Radd, Some(delta as i32 as u32), offset);
            }
            Family::Focus => {
                // Four steps are the identity, so a run folds to at most three
                // single-byte instructions — `^^^^` disappears entirely. The
                // sign decides the direction, so `vv` stays two `down`s rather
                // than becoming six `up`s.
                let forward = delta.rem_euclid(4);
                let (op, steps) = if delta < 0 {
                    (Opcode::Down, (4 - forward) % 4)
                } else {
                    (Opcode::Up, forward)
                };
                for _ in 0..steps {
                    self.emit(op, None, offset);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ops(source: &str) -> Vec<u8> {
        compile(source).unwrap()
    }

    #[test]
    fn folds_runs_into_one_instruction() {
        // 300 pluses become a single add, then halt.
        let code = ops(&"+".repeat(300));
        assert_eq!(code.len(), 6);
        assert_eq!(bytecode::read_i32(&code, 1), Some(300));
    }

    #[test]
    fn opposite_runs_cancel_out() {
        // +- nets to nothing, so only halt remains.
        assert_eq!(ops("+-").len(), 1);
        assert_eq!(ops("><").len(), 1);
    }

    #[test]
    fn command_families_are_not_merged_across_each_other() {
        // >+< must stay move 1, add 1, move -1.
        let code = ops(">+<");
        assert_eq!(code.len(), 16);
        assert_eq!(code[0], Opcode::Move as u8);
        assert_eq!(bytecode::read_i32(&code, 1), Some(1));
        assert_eq!(code[5], Opcode::Add as u8);
        assert_eq!(bytecode::read_i32(&code, 6), Some(1));
        assert_eq!(code[10], Opcode::Move as u8);
        assert_eq!(bytecode::read_i32(&code, 11), Some(-1));
        assert_eq!(code[15], Opcode::Halt as u8);
    }

    #[test]
    fn line_comments_are_skipped_entirely() {
        let source = "\
// +++ this whole line is ignored [ ] . ,
+++   // trailing comment with > < + -
.";
        let code = ops(source);
        assert_eq!(bytecode::read_i32(&code, 1), Some(3));
        assert_eq!(code[5], Opcode::Out as u8);
    }

    #[test]
    fn comment_at_end_of_file_without_newline() {
        let code = ops("+// no newline at the end");
        assert_eq!(bytecode::read_i32(&code, 1), Some(1));
    }

    #[test]
    fn multi_line_source_compiles_as_one_stream() {
        let code = ops("+++\n[>+++<-]\n>.");
        assert!(bytecode::verify(&code).is_ok());
    }

    #[test]
    fn loops_get_resolved_targets() {
        let code = ops("+[>+<-]");
        assert!(bytecode::verify(&code).is_ok());
        // jz sits right after the leading add.
        assert_eq!(code[5], Opcode::Jz as u8);
        let exit = bytecode::read_u32(&code, 6).unwrap() as usize;
        assert_eq!(exit, code.len() - 1); // points at halt
    }

    #[test]
    fn unbalanced_brackets_report_source_offsets() {
        assert!(matches!(compile("["), Err(Error::UnmatchedOpen(0))));
        assert!(matches!(compile("]"), Err(Error::UnmatchedClose(0))));
        assert!(matches!(compile("+[>+"), Err(Error::UnmatchedOpen(1))));
        // A bracket inside a comment must not count.
        assert!(compile("// [\n+").is_ok());
    }

    #[test]
    fn spans_track_folded_runs() {
        let (code, spans) = compile_with_spans("+++>.").unwrap();
        // add 3, move 1, out, halt
        assert_eq!(spans.len(), 4);
        assert_eq!(spans[0], 0); // first '+'
        assert_eq!(spans[1], 3); // the '>'
        assert_eq!(spans[2], 4); // the '.'
        assert!(bytecode::verify(&code).is_ok());
    }

    #[test]
    fn spans_skip_comments() {
        let (_, spans) = compile_with_spans("// ignore me\n+.").unwrap();
        assert_eq!(spans[0], 13); // the '+' after the newline
    }

    #[test]
    fn register_arithmetic_folds_like_tape_arithmetic() {
        let code = ops(&"{".repeat(65));
        assert_eq!(code.len(), 6); // radd 65, halt
        assert_eq!(code[0], Opcode::Radd as u8);
        assert_eq!(bytecode::read_i32(&code, 1), Some(65));
        assert_eq!(ops("{}").len(), 1); // nets to nothing
    }

    #[test]
    fn tape_and_register_arithmetic_never_merge() {
        // `{+` is two different units, so it must stay two instructions.
        let code = ops("{+");
        assert_eq!(code[0], Opcode::Radd as u8);
        assert_eq!(code[5], Opcode::Add as u8);
        assert_eq!(code.len(), 11);
    }

    #[test]
    fn focus_runs_fold_modulo_four() {
        // Four steps are the identity.
        assert_eq!(ops("^^^^").len(), 1);
        assert_eq!(ops("^v").len(), 1);
        // Three steps forward is one step back.
        let code = ops("^^^");
        assert_eq!(code.len(), 4); // up, up, up, halt
        assert!(code[..3].iter().all(|&b| b == Opcode::Up as u8));
        // Five steps forward is one step forward.
        let code = ops("^^^^^");
        assert_eq!(code.len(), 2);
        assert_eq!(code[0], Opcode::Up as u8);
        // A single step back stays one `down`, never three `up`s.
        let code = ops("v");
        assert_eq!(code.len(), 2);
        assert_eq!(code[0], Opcode::Down as u8);
        // Two steps back stay two `down`s.
        let code = ops("vv");
        assert_eq!(code.len(), 3);
        assert!(code[..2].iter().all(|&b| b == Opcode::Down as u8));
        // Three steps back stays three `down`s: same net effect as one `up`,
        // but the fold keeps the direction the source wrote.
        let code = ops("vvv");
        assert_eq!(code.len(), 4);
        assert!(code[..3].iter().all(|&b| b == Opcode::Down as u8));
    }

    #[test]
    fn focus_family_flushes_around_other_families() {
        // `^+^` must not collapse into a single focus move.
        let code = ops("^+^");
        assert_eq!(code[0], Opcode::Up as u8);
        assert_eq!(code[1], Opcode::Add as u8);
        assert_eq!(code[6], Opcode::Up as u8);
        assert_eq!(code.len(), 8);
    }

    #[test]
    fn bridge_instructions_are_emitted_verbatim() {
        let code = ops("@*:!");
        assert_eq!(
            &code[..4],
            &[
                Opcode::Load as u8,
                Opcode::Store as u8,
                Opcode::Addr as u8,
                Opcode::Ind as u8,
            ]
        );
        assert_eq!(code.len(), 5);
    }

    #[test]
    fn brainfuck_fragments_compile_identically_under_any_focus() {
        // The superset promise: `+++.` is the same bytecode wherever it sits.
        let plain = ops("+++.");
        let nested = ops("^{+++.*v}+++.");
        let tail = &nested[nested.len() - plain.len()..];
        assert_eq!(tail, &plain[..]);
    }
    #[test]
    fn prefix_tokens_compile_to_single_bytes() {
        let code = ops("%&%|%~%^%<%>%S%I%A%L%W");
        assert_eq!(
            &code[..11],
            &[
                Opcode::And as u8,
                Opcode::Or as u8,
                Opcode::Not as u8,
                Opcode::Xor as u8,
                Opcode::Shl as u8,
                Opcode::Shr as u8,
                Opcode::Syscall as u8,
                Opcode::Indw as u8,
                Opcode::Addrw as u8,
                Opcode::Loadw as u8,
                Opcode::Storew as u8,
            ]
        );
        assert_eq!(code.len(), 12);
    }

    #[test]
    fn bitwise_folding_follows_the_algebra() {
        // Self-inverse: two of them are the identity, so only halt remains.
        assert_eq!(ops("%^%^").len(), 1);
        assert_eq!(ops("%~%~").len(), 1);
        // Idempotent: the second one is dropped.
        assert_eq!(ops("%&%&").len(), 2);
        assert_eq!(ops("%|%|").len(), 2);
        // Shifts obey no law.
        assert_eq!(ops("%<%<").len(), 3);
        assert_eq!(ops("%>%>").len(), 3);
    }

    #[test]
    fn bitwise_folding_respects_focus_changes() {
        // The `^` in the middle retargets the second `%&`, so they cannot merge.
        let code = ops("%&^%&");
        assert_eq!(code.len(), 4);
        assert_eq!(code[0], Opcode::And as u8);
        assert_eq!(code[1], Opcode::Up as u8);
        assert_eq!(code[2], Opcode::And as u8);
    }

    #[test]
    fn a_run_that_folds_away_does_not_block_folding() {
        // `^^^^` compiles to nothing, so the two `%&` are still adjacent.
        assert_eq!(ops("%&^^^^%&").len(), 2);
        // `+-` nets to nothing for the same reason.
        assert_eq!(ops("%^+-%^").len(), 1);
    }

    #[test]
    fn dangling_prefix_is_a_compile_error() {
        assert!(matches!(compile("%"), Err(Error::DanglingPrefix(0))));
        assert!(matches!(compile("+%"), Err(Error::DanglingPrefix(1))));
        assert!(matches!(
            compile("%%"),
            Err(Error::BadSelector {
                offset: 0,
                selector: '%'
            })
        ));
        assert!(matches!(
            compile("%x"),
            Err(Error::BadSelector {
                offset: 0,
                selector: 'x'
            })
        ));
    }

    #[test]
    fn prefix_inside_a_comment_is_ignored() {
        // A comment swallows the line, so a stray `%` there is not an error.
        assert_eq!(ops("// %& %S %\n+"), ops("+"));
    }

    #[test]
    fn brainfuck_programs_are_unaffected_by_the_new_opcodes() {
        // The superset promise: register noise around a program changes nothing.
        let plain = ops("++++++++[>++++<-]>.");
        let noisy = ops("^^vv++++++++[>++++<-]^^vv>.");
        assert_eq!(plain, noisy);
    }
    fn opcodes(code: &[u8]) -> Vec<Opcode> {
        let mut out = Vec::new();
        let mut pc = 0;
        while pc < code.len() {
            let (op, _, next) = bytecode::decode_at(code, pc).expect("decode");
            out.push(op);
            pc = next;
        }
        out
    }

    #[test]
    fn brainfuck_dialect_drops_every_extension_token() {
        let noisy = "+++{^@*:!v%&%S.";
        let plain = "+++.";
        assert_eq!(
            compile_in(noisy, Dialect::Brainfuck).unwrap(),
            compile_in(plain, Dialect::Brainfuck).unwrap()
        );
        // The same source means something else in the bf++ dialect.
        assert_ne!(
            compile_in(noisy, Dialect::Brainfuck).unwrap(),
            compile_in(noisy, Dialect::Bfpp).unwrap()
        );
    }

    #[test]
    fn brainfuck_dialect_drops_the_whole_percent_token() {
        // `%<` is one token, so both halves go. Dropping only the prefix would
        // leave a `<` and move the head back.
        let code = compile_in(">+%<.", Dialect::Brainfuck).unwrap();
        assert_eq!(
            opcodes(&code),
            vec![Opcode::Move, Opcode::Add, Opcode::Out, Opcode::Halt]
        );
        assert_eq!(bytecode::read_i32(&code, 1), Some(1));
    }

    #[test]
    fn brainfuck_dialect_keeps_comments() {
        // Comments are lexical, not semantic: `//` still swallows its line.
        assert_eq!(
            compile_in("+++// +++\n.", Dialect::Brainfuck).unwrap(),
            compile_in("+++.", Dialect::Brainfuck).unwrap()
        );
    }

    #[test]
    fn brainfuck_dialect_tolerates_a_dangling_prefix() {
        // A stray `%` is a bf++ error, but in Brainfuck mode it is just noise.
        assert!(compile_in("+++%", Dialect::Brainfuck).is_ok());
        assert!(matches!(
            compile_in("+++%", Dialect::Bfpp),
            Err(Error::DanglingPrefix(3))
        ));
    }

    #[test]
    fn brainfuck_dialect_emits_only_primitive_opcodes() {
        let source = "+++{^@*:!v%&%|%~%^%<%>%S%I%A%L%W[>+<-]>.";
        let code = compile_in(source, Dialect::Brainfuck).unwrap();
        for op in opcodes(&code) {
            assert!(
                (op as u8) <= Opcode::Jnz as u8,
                "{op:?} is not a Brainfuck primitive"
            );
        }
    }
}
