// write a buffer, then exit, through the %S trap
//
// %S does not consult rptr. It is a machine-level trap, so it uses fixed
// registers: R0 picks the call, R2:R3 address an eight-byte block on the tape.
//
//   block + 0   u16   status
//   block + 2   u16   arg0
//   block + 4   u16   arg1
//
// Call 2 writes arg1 bytes from arg0 and reports the count. Call 0 exits with
// arg0 as the process status. The buffer sits at 16 so the block at 0 and the
// data do not overlap.

>>>>>>>>>>>>>>>>++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++>+++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++>++++++++++<<<<<<<<<<<<<<<<<<>>++++++++++++++++>>+++{{%S<<----------------}}%S
