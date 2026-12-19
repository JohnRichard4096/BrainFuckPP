//! Bytecode format for the Brainfuck compiler.
//!
//! Every instruction is one opcode byte, optionally followed by a
//! little-endian 32-bit operand. Jump targets are absolute byte offsets into
//! the code vector, so the VM never rescans for a matching bracket.
//!
//! `0x00`–`0x06` are the Brainfuck primitives. `0x07`–`0x0D` are the bf++
//! register extension: `radd` carries an operand, the other six are single
//! bytes. `0x0E`–`0x18` are the second extension — bitwise operations, the
//! syscall trap, and wide addressing — all single bytes. No extension ever
//! redefines a primitive, so bytecode produced by an older bf++ still means
//! exactly what it meant before.

use std::fmt::Write as _;

/// Size of an instruction operand in bytes.
pub const OPERAND_SIZE: usize = 4;

/// Size of an instruction that carries an operand.
pub const OPERAND_INSTR_SIZE: usize = 1 + OPERAND_SIZE;

/// The instruction set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Opcode {
    /// Stop execution.
    Halt = 0x00,
    /// Add a signed delta to the current tape cell.
    Add = 0x01,
    /// Move the tape pointer by a signed delta.
    Move = 0x02,
    /// Write the current tape cell to the output.
    Out = 0x03,
    /// Read one byte into the current tape cell.
    In = 0x04,
    /// Jump to the operand when the current tape cell is zero.
    Jz = 0x05,
    /// Jump to the operand when the current tape cell is non-zero.
    Jnz = 0x06,
    /// Add a signed delta to the selected register.
    Radd = 0x07,
    /// Select the next register: `rptr = (rptr + 1) % 4`.
    Up = 0x08,
    /// Select the previous register: `rptr = (rptr + 3) % 4`.
    Down = 0x09,
    /// `R[rptr] = tape[head]`.
    Load = 0x0A,
    /// `tape[head] = R[rptr]`.
    Store = 0x0B,
    /// `R[rptr] = head`, faulting when the address does not fit in 8 bits.
    Addr = 0x0C,
    /// `head = R[rptr]`, growing the tape when needed.
    Ind = 0x0D,
    /// `R[rptr] &= R[rptr ^ 1]`.
    And = 0x0E,
    /// `R[rptr] |= R[rptr ^ 1]`.
    Or = 0x0F,
    /// `R[rptr] = !R[rptr]`, i.e. `255 - R[rptr]`.
    Not = 0x10,
    /// `R[rptr] ^= R[rptr ^ 1]`.
    Xor = 0x11,
    /// `R[rptr] <<= R[rptr ^ 1]`, saturating to zero at a count of 8 or more.
    Shl = 0x12,
    /// `R[rptr] >>= R[rptr ^ 1]`, saturating to zero at a count of 8 or more.
    Shr = 0x13,
    /// Trap into the host: `R0` picks the call, `R2:R3` addresses the block.
    Syscall = 0x14,
    /// `head = pair`, growing the tape when needed.
    Indw = 0x15,
    /// `pair = head`, faulting past `0xFFFF`.
    Addrw = 0x16,
    /// `pair = tape[head..head + 2]`, little-endian.
    Loadw = 0x17,
    /// `tape[head..head + 2] = pair`, little-endian.
    Storew = 0x18,
}

impl Opcode {
    /// Decode an opcode byte, or `None` if it is not part of the set.
    pub fn from_byte(byte: u8) -> Option<Self> {
        Some(match byte {
            0x00 => Opcode::Halt,
            0x01 => Opcode::Add,
            0x02 => Opcode::Move,
            0x03 => Opcode::Out,
            0x04 => Opcode::In,
            0x05 => Opcode::Jz,
            0x06 => Opcode::Jnz,
            0x07 => Opcode::Radd,
            0x08 => Opcode::Up,
            0x09 => Opcode::Down,
            0x0A => Opcode::Load,
            0x0B => Opcode::Store,
            0x0C => Opcode::Addr,
            0x0D => Opcode::Ind,
            0x0E => Opcode::And,
            0x0F => Opcode::Or,
            0x10 => Opcode::Not,
            0x11 => Opcode::Xor,
            0x12 => Opcode::Shl,
            0x13 => Opcode::Shr,
            0x14 => Opcode::Syscall,
            0x15 => Opcode::Indw,
            0x16 => Opcode::Addrw,
            0x17 => Opcode::Loadw,
            0x18 => Opcode::Storew,
            _ => return None,
        })
    }

    /// Whether this instruction is followed by a 4-byte operand.
    pub fn has_operand(self) -> bool {
        matches!(
            self,
            Opcode::Add | Opcode::Move | Opcode::Jz | Opcode::Jnz | Opcode::Radd
        )
    }

    /// Encoded length in bytes.
    pub fn size(self) -> usize {
        if self.has_operand() {
            OPERAND_INSTR_SIZE
        } else {
            1
        }
    }

    /// Mnemonic used by the disassembler.
    pub fn name(self) -> &'static str {
        match self {
            Opcode::Halt => "halt",
            Opcode::Add => "add",
            Opcode::Move => "move",
            Opcode::Out => "out",
            Opcode::In => "in",
            Opcode::Jz => "jz",
            Opcode::Jnz => "jnz",
            Opcode::Radd => "radd",
            Opcode::Up => "up",
            Opcode::Down => "down",
            Opcode::Load => "load",
            Opcode::Store => "store",
            Opcode::Addr => "addr",
            Opcode::Ind => "ind",
            Opcode::And => "and",
            Opcode::Or => "or",
            Opcode::Not => "not",
            Opcode::Xor => "xor",
            Opcode::Shl => "shl",
            Opcode::Shr => "shr",
            Opcode::Syscall => "syscall",
            Opcode::Indw => "indw",
            Opcode::Addrw => "addrw",
            Opcode::Loadw => "loadw",
            Opcode::Storew => "storew",
        }
    }

    /// Source symbol that compiles to this instruction, when there is one.
    ///
    /// Three opcodes have two spellings each — `+ -`, `> <` and `{ }` — so the
    /// sign of the operand decides. The jump opcodes are spelled `[` / `]`.
    pub fn symbol(self, operand: Option<u32>) -> Option<&'static str> {
        let negative = matches!(operand, Some(value) if (value as i32) < 0);
        Some(match self {
            Opcode::Halt => return None,
            Opcode::Add => {
                if negative {
                    "-"
                } else {
                    "+"
                }
            }
            Opcode::Move => {
                if negative {
                    "<"
                } else {
                    ">"
                }
            }
            Opcode::Out => ".",
            Opcode::In => ",",
            Opcode::Jz => "[",
            Opcode::Jnz => "]",
            Opcode::Radd => {
                if negative {
                    "}"
                } else {
                    "{"
                }
            }
            Opcode::Up => "^",
            Opcode::Down => "v",
            Opcode::Load => "@",
            Opcode::Store => "*",
            Opcode::Addr => ":",
            Opcode::Ind => "!",
            Opcode::And => "%&",
            Opcode::Or => "%|",
            Opcode::Not => "%~",
            Opcode::Xor => "%^",
            Opcode::Shl => "%<",
            Opcode::Shr => "%>",
            Opcode::Syscall => "%S",
            Opcode::Indw => "%I",
            Opcode::Addrw => "%A",
            Opcode::Loadw => "%L",
            Opcode::Storew => "%W",
        })
    }
}

/// Append an instruction and return the offset it starts at.
pub fn emit(code: &mut Vec<u8>, op: Opcode, operand: Option<u32>) -> usize {
    let start = code.len();
    code.push(op as u8);
    if let Some(value) = operand {
        code.extend_from_slice(&value.to_le_bytes());
    }
    start
}

/// Overwrite the operand of an already emitted instruction.
pub fn patch(code: &mut [u8], operand_pos: usize, value: u32) {
    code[operand_pos..operand_pos + OPERAND_SIZE].copy_from_slice(&value.to_le_bytes());
}

/// Read a little-endian `u32` operand, or `None` if the slice is too short.
pub fn read_u32(code: &[u8], pos: usize) -> Option<u32> {
    let bytes = code.get(pos..pos + OPERAND_SIZE)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Read a little-endian `i32` operand, or `None` if the slice is too short.
pub fn read_i32(code: &[u8], pos: usize) -> Option<i32> {
    read_u32(code, pos).map(|value| value as i32)
}

/// Walk the code and reject anything the VM could not execute safely.
pub fn verify(code: &[u8]) -> Result<(), crate::Error> {
    let mut pc = 0usize;
    while pc < code.len() {
        let byte = code[pc];
        let op = Opcode::from_byte(byte).ok_or(crate::Error::InvalidOpcode { offset: pc, byte })?;

        if op.has_operand() {
            if pc + OPERAND_INSTR_SIZE > code.len() {
                return Err(crate::Error::TruncatedInstruction(pc));
            }
            if matches!(op, Opcode::Jz | Opcode::Jnz) {
                let target = read_u32(code, pc + 1).expect("checked above");
                if target as usize > code.len() {
                    return Err(crate::Error::BadJumpTarget { offset: pc, target });
                }
            }
            pc += OPERAND_INSTR_SIZE;
        } else {
            pc += 1;
        }
    }
    Ok(())
}

/// Decode the instruction at `pc`: opcode, optional operand, next pc.
pub fn decode_at(code: &[u8], pc: usize) -> Option<(Opcode, Option<u32>, usize)> {
    let byte = *code.get(pc)?;
    let op = Opcode::from_byte(byte)?;
    if op.has_operand() {
        let operand = read_u32(code, pc + 1)?;
        Some((op, Some(operand), pc + OPERAND_INSTR_SIZE))
    } else {
        Some((op, None, pc + 1))
    }
}

/// Collect the body range of every loop: `[jz+5, jnz)`.
///
/// Ranges come out in address order, which is also outer-before-inner order,
/// because a loop's `jz` always precedes the `jz` of anything it contains.
pub fn scan_loops(code: &[u8]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut pc = 0usize;
    while pc < code.len() {
        let Some((op, operand, next)) = decode_at(code, pc) else {
            break;
        };
        if op == Opcode::Jz
            && let Some(exit) = operand
        {
            let exit = exit as usize;
            if exit >= OPERAND_INSTR_SIZE {
                ranges.push((pc + OPERAND_INSTR_SIZE, exit - OPERAND_INSTR_SIZE));
            }
        }
        pc = next;
    }
    ranges
}

/// Every loop body containing `pc`, outermost first.
///
/// This is the closest thing a stackless machine has to a backtrace: the chain
/// of loop frames the faulting instruction sits inside.
pub fn loop_frames_at(code: &[u8], pc: usize) -> Vec<(usize, usize)> {
    let mut frames: Vec<(usize, usize)> = scan_loops(code)
        .into_iter()
        .filter(|(start, end)| pc >= *start && pc < *end)
        .collect();
    frames.sort_by_key(|(start, end)| std::cmp::Reverse(end - start));
    frames
}

/// Render the code as a readable listing, one instruction per line.
pub fn disassemble(code: &[u8]) -> String {
    let mut out = String::new();
    let mut pc = 0usize;

    while pc < code.len() {
        let start = pc;
        let byte = code[pc];

        let Some(op) = Opcode::from_byte(byte) else {
            let _ = writeln!(out, "{start:04x}  .byte 0x{byte:02x}");
            pc += 1;
            continue;
        };

        match op {
            Opcode::Halt
            | Opcode::Out
            | Opcode::In
            | Opcode::Up
            | Opcode::Down
            | Opcode::Load
            | Opcode::Store
            | Opcode::Addr
            | Opcode::Ind
            | Opcode::And
            | Opcode::Or
            | Opcode::Not
            | Opcode::Xor
            | Opcode::Shl
            | Opcode::Shr
            | Opcode::Syscall
            | Opcode::Indw
            | Opcode::Addrw
            | Opcode::Loadw
            | Opcode::Storew => {
                let _ = writeln!(out, "{start:04x}  {}", op.name());
                pc += 1;
            }
            Opcode::Add | Opcode::Move | Opcode::Radd => match read_i32(code, pc + 1) {
                Some(value) => {
                    let _ = writeln!(out, "{start:04x}  {} {value}", op.name());
                    pc += OPERAND_INSTR_SIZE;
                }
                None => {
                    let _ = writeln!(out, "{start:04x}  {} <truncated>", op.name());
                    break;
                }
            },
            Opcode::Jz | Opcode::Jnz => match read_u32(code, pc + 1) {
                Some(target) => {
                    let _ = writeln!(out, "{start:04x}  {} {target:04x}", op.name());
                    pc += OPERAND_INSTR_SIZE;
                }
                None => {
                    let _ = writeln!(out, "{start:04x}  {} <truncated>", op.name());
                    break;
                }
            },
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_operands() {
        let mut code = Vec::new();
        emit(&mut code, Opcode::Add, Some((-3i32) as u32));
        emit(&mut code, Opcode::Jz, Some(0x1234));
        assert_eq!(read_i32(&code, 1), Some(-3));
        assert_eq!(read_u32(&code, 6), Some(0x1234));
    }

    #[test]
    fn patch_rewrites_in_place() {
        let mut code = Vec::new();
        let start = emit(&mut code, Opcode::Jz, Some(0));
        patch(&mut code, start + 1, 42);
        assert_eq!(read_u32(&code, start + 1), Some(42));
    }

    #[test]
    fn verify_rejects_unknown_opcode() {
        assert!(matches!(
            verify(&[0xff]),
            Err(crate::Error::InvalidOpcode {
                offset: 0,
                byte: 0xff
            })
        ));
    }

    #[test]
    fn verify_rejects_truncated_operand() {
        assert!(matches!(
            verify(&[Opcode::Add as u8, 1, 0]),
            Err(crate::Error::TruncatedInstruction(0))
        ));
    }

    #[test]
    fn verify_rejects_out_of_range_jump() {
        let mut code = Vec::new();
        emit(&mut code, Opcode::Jz, Some(999));
        assert!(matches!(
            verify(&code),
            Err(crate::Error::BadJumpTarget {
                offset: 0,
                target: 999
            })
        ));
    }

    #[test]
    fn verify_accepts_a_jump_to_the_end() {
        let mut code = Vec::new();
        emit(&mut code, Opcode::Jz, Some(5));
        assert!(verify(&code).is_ok());
    }

    #[test]
    fn symbols_follow_the_sign_of_the_operand() {
        assert_eq!(Opcode::Add.symbol(Some(3)), Some("+"));
        assert_eq!(Opcode::Add.symbol(Some((-3i32) as u32)), Some("-"));
        assert_eq!(Opcode::Move.symbol(Some(1)), Some(">"));
        assert_eq!(Opcode::Move.symbol(Some((-1i32) as u32)), Some("<"));
        assert_eq!(Opcode::Radd.symbol(Some(1)), Some("{"));
        assert_eq!(Opcode::Radd.symbol(Some((-1i32) as u32)), Some("}"));
        assert_eq!(Opcode::Halt.symbol(None), None);
    }

    #[test]
    fn disassembly_names_each_instruction() {
        let mut code = Vec::new();
        emit(&mut code, Opcode::Add, Some(3));
        emit(&mut code, Opcode::Out, None);
        emit(&mut code, Opcode::Halt, None);
        let text = disassemble(&code);
        assert!(text.contains("add 3"));
        assert!(text.contains("out"));
        assert!(text.contains("halt"));
    }

    #[test]
    fn extension_opcodes_round_trip() {
        for (byte, op) in [
            (0x07, Opcode::Radd),
            (0x08, Opcode::Up),
            (0x09, Opcode::Down),
            (0x0A, Opcode::Load),
            (0x0B, Opcode::Store),
            (0x0C, Opcode::Addr),
            (0x0D, Opcode::Ind),
            (0x0E, Opcode::And),
            (0x0F, Opcode::Or),
            (0x10, Opcode::Not),
            (0x11, Opcode::Xor),
            (0x12, Opcode::Shl),
            (0x13, Opcode::Shr),
            (0x14, Opcode::Syscall),
            (0x15, Opcode::Indw),
            (0x16, Opcode::Addrw),
            (0x17, Opcode::Loadw),
            (0x18, Opcode::Storew),
        ] {
            assert_eq!(Opcode::from_byte(byte), Some(op));
            assert_eq!(op as u8, byte);
        }
        assert_eq!(Opcode::from_byte(0x19), None);
    }

    #[test]
    fn only_radd_of_the_extension_carries_an_operand() {
        assert!(Opcode::Radd.has_operand());
        assert_eq!(Opcode::Radd.size(), OPERAND_INSTR_SIZE);
        for op in [
            Opcode::Up,
            Opcode::Down,
            Opcode::Load,
            Opcode::Store,
            Opcode::Addr,
            Opcode::Ind,
            Opcode::And,
            Opcode::Or,
            Opcode::Not,
            Opcode::Xor,
            Opcode::Shl,
            Opcode::Shr,
            Opcode::Syscall,
            Opcode::Indw,
            Opcode::Addrw,
            Opcode::Loadw,
            Opcode::Storew,
        ] {
            assert!(!op.has_operand(), "{op:?}");
            assert_eq!(op.size(), 1);
        }
    }

    #[test]
    fn disassembly_shows_extension_mnemonics() {
        let mut code = Vec::new();
        emit(&mut code, Opcode::Up, None);
        emit(&mut code, Opcode::Radd, Some(5));
        emit(&mut code, Opcode::Store, None);
        emit(&mut code, Opcode::Ind, None);
        let text = disassemble(&code);
        assert!(text.contains("up"), "{text}");
        assert!(text.contains("radd 5"), "{text}");
        assert!(text.contains("store"), "{text}");
        assert!(text.contains("ind"), "{text}");
    }

    #[test]
    fn verify_accepts_the_extension() {
        let mut code = Vec::new();
        emit(&mut code, Opcode::Up, None);
        emit(&mut code, Opcode::Radd, Some(65));
        emit(&mut code, Opcode::Store, None);
        emit(&mut code, Opcode::Down, None);
        emit(&mut code, Opcode::Out, None);
        assert!(verify(&code).is_ok());
    }

    #[test]
    fn scan_loops_finds_bodies_outer_first() {
        // +[>+[<-]<-]  → two loops, the outer one first.
        let code = crate::compile("+[>+[<-]<-]").unwrap();
        let ranges = scan_loops(&code);
        assert_eq!(ranges.len(), 2);
        assert!(ranges[0].0 < ranges[1].0);
        assert!(ranges[0].1 > ranges[1].1);
    }

    #[test]
    fn loop_frames_at_nests_from_the_outside_in() {
        let code = crate::compile("+[>+[<-]<-]").unwrap();
        let ranges = scan_loops(&code);
        let inner = ranges[1].0;
        let frames = loop_frames_at(&code, inner);
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0], ranges[0]);
        assert_eq!(frames[1], ranges[1]);
        assert!(loop_frames_at(&code, 0).is_empty());
    }
}
