/*
 * bfpp.h — C ABI for the bf++ debugger.
 *
 * Link against libbfpp (cdylib or staticlib). Every entry point is null-safe:
 * a null handle is an error, never a crash.
 *
 * Functions that can fail return 0 on success and -1 on failure. The message
 * is available from bfpp_last_error() (thread-local) and, after a failed call,
 * from the `error` field of BfppDebugInfo.
 *
 * The pointers inside BfppDebugInfo borrow the debugger's internal buffers.
 * They stay valid until the next call that mutates the debugger, or until
 * bfpp_debugger_free(). Copy what you need before then.
 */

#ifndef BFPP_H
#define BFPP_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct BfppDebugger BfppDebugger;

typedef struct {
    uint32_t pc;
    uint32_t ptr;
    uint8_t  cell;
    uint64_t steps;
    uint32_t tape_len;
    uint8_t  rptr;        /* selected register, 0..=3 */
    uint8_t  regs[4];     /* the four orthogonal registers */
    uint8_t  halted;
    uint8_t  started;
    uint32_t breakpoint_count;
    const uint8_t *stdout_data;
    size_t   stdout_len;
    const uint8_t *stderr_data;
    size_t   stderr_len;
    const char *error;
} BfppDebugInfo;

/* Build a debugger from Brainfuck source. Returns NULL on failure and, when
 * `error` is non-NULL, stores a malloc'd message there (free with
 * bfpp_string_free). */
BfppDebugger *bfpp_debugger_new(const uint8_t *source, size_t len, char **error);

/* Build a debugger from a .bff container. Same error contract. */
BfppDebugger *bfpp_debugger_from_bytecode(const uint8_t *data, size_t len, char **error);

/* Release a handle. Safe to call with NULL. */
void bfpp_debugger_free(BfppDebugger *dbg);

/* Rewind to the start and clear captured output. */
int bfpp_debugger_reset(BfppDebugger *dbg);

/* Execute one instruction. */
int bfpp_debugger_step(BfppDebugger *dbg);

/* Restart and run to a breakpoint or the end. */
int bfpp_debugger_run(BfppDebugger *dbg);

/* Resume from the current pc. */
int bfpp_debugger_continue(BfppDebugger *dbg);

/* Set a breakpoint at a bytecode offset. */
int bfpp_debugger_set_breakpoint(BfppDebugger *dbg, uint32_t addr);

/* Remove every breakpoint. */
int bfpp_debugger_clear_breakpoints(BfppDebugger *dbg);

/* Queue bytes for the program's ',' instructions. */
int bfpp_debugger_feed_input(BfppDebugger *dbg, const uint8_t *data, size_t len);

/* Snapshot the debugger, including captured stdout and stderr. */
BfppDebugInfo bfpp_debugger_info(BfppDebugger *dbg);

/* Message from the last failed call on this thread. */
const char *bfpp_last_error(void);

/* Free a string returned by this library. */
void bfpp_string_free(char *text);

/* Copy a C string into a freshly allocated one (free with bfpp_string_free). */
char *bfpp_cstr_to_string(const char *text);

#ifdef __cplusplus
}
#endif

#endif /* BFPP_H */
