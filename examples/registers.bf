// print "A" by accumulating in a register, then storing to the tape
//
// rptr starts at 0, which is R0, so `^` moves the selection to R1.
//
// ^        select R1
// { x65    R1 = 65
// *        tape[head] = R1
// v        back to R0
// .        print tape[head]
//
// The tape is only an I/O buffer here; the arithmetic happens on the
// vertical axis.

^{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{
*v.
