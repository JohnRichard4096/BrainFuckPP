// wide addressing: a 16-bit pointer held in a register pair
//
// The pair is keyed on the even base, so it is R0:R1 while rptr is 0 or 1.
// Little-endian: R0 is the low byte, R1 the high byte.
//
//   R0:R1 = 0x1234   %W   tape[0..2] = 0x1234
//   clear the pair   %L   pair = tape[0..2] = 0x1234   -> print 0x34
//   R0:R1 = 300      %I   head = 300
//                    %A   pair = head = 300            -> print 0x2c
//
// 300 is past the 8-bit window, which is the whole point: `:` and `!` stop at
// 255, `%A` and `%I` do not.

{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{^{{{{{{{{{{{{{{{{{{v%W}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}^}}}}}}}}}}}}}}}}}}v%L*.}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}}^}}}}}}}}}}}}}}}}}}v{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{^{v%I%A*.
