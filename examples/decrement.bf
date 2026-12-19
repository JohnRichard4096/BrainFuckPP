// print "321" by counting a register down
//
// R0 starts at 0, so 51 `{` make it 51, which is ASCII '3'. `*` copies the
// register to the tape and `.` prints it. `}` then steps the register down one
// at a time, so the same two instructions print '2' and '1'.
//
// The tape is only an I/O buffer; the counting happens on the vertical axis.

{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{*.}*.}*.
