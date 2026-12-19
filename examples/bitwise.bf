// the four bitwise operations, one byte each
//
// R0 = 12 and R1 = 10 throughout. Each `%` token reads the sibling register
// R[rptr ^ 1] and writes R[rptr], so `(R0, R1)` is one even-aligned pair and
// neither half can corrupt the other.
//
//   %&  12 & 10  = 8      -> 0x08
//   %|  12 | 10  = 14     -> 0x0e
//   %^  12 ^ 10  = 6      -> 0x06
//   %~  !12      = 243    -> 0xf3
//
// There are no immediates: the operands are registers, so R0 is rebuilt with
// `{` and `}` between steps.

{{{{{{{{{{{{^{{{{{{{{{{v%&*.{{{{%|*.}}%^*.{{{{{{%~*.
