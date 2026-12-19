// indirect addressing: one register holds an address, another holds a value
//
// rptr starts at 0 (R0), so the first `^` selects R1 and the second selects R2.
//
// tape[3] = 3
// R1 = 3          (save the address)
// head = R1       (jump there through the register)
// R2 = tape[3]    (indirect read)
// head = 0
// tape[0] = R2    (indirect write)
// print tape[0]

>>>+++          // tape[3] = 3
^:              // R1 = head = 3
<<<             // head = 0
!               // head = R1 = 3
^@              // R2 = tape[3] = 3
v<<<            // back to the tape, head = 0
^*              // tape[0] = R2
v.              // print tape[0]
