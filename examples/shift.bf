// shifts take their count from the sibling register
//
//   R0 = 1,   R1 = 4  ->  %<  ->  16    -> 0x10
//   R0 = 128, R1 = 3  ->  %>  ->  16    -> 0x10
//   R0 = 1,   R1 = 8  ->  %<  ->  0     -> 0x00
//
// A count of 8 or more shifts every bit out. It does not wrap modulo 8, which
// would make `shl 8` the identity and stop it being a shift at all.

{^{{{{v%<*.{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{^}v%>*.}}}}}}}}}}}}}}}^{{{{{v%<*.
