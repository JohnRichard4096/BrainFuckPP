/*
 * Embed the bf++ debugger from C.
 *
 * Build (after `cargo build --release`):
 *   cc examples/embed.c -Iinclude -Ltarget/release -lbfpp -o /tmp/embed
 *   LD_LIBRARY_PATH=target/release /tmp/embed
 */

#include "bfpp.h"

#include <stdio.h>
#include <string.h>

int main(void) {
    /* Accumulate 65 in R1, store it to the tape, print it. */
        const char *src =
        "^"
        "{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{"
        "{"
        "*v.";
    char *err = NULL;

    BfppDebugger *dbg = bfpp_debugger_new((const uint8_t *)src, strlen(src), &err);
    if (!dbg) {
        fprintf(stderr, "compile failed: %s\n", err ? err : "?");
        bfpp_string_free(err);
        return 1;
    }

    if (bfpp_debugger_run(dbg) != 0) {
        fprintf(stderr, "run failed: %s\n", bfpp_last_error());
        bfpp_debugger_free(dbg);
        return 1;
    }

    BfppDebugInfo info = bfpp_debugger_info(dbg);
    printf("pc=%u ptr=%u cell=%u steps=%llu halted=%u\n",
           info.pc, info.ptr, info.cell,
           (unsigned long long)info.steps, info.halted);
    printf("rptr=R%u regs=%02x %02x %02x %02x\n",
           info.rptr, info.regs[0], info.regs[1], info.regs[2], info.regs[3]);

    printf("stdout (%zu bytes): ", info.stdout_len);
    fwrite(info.stdout_data, 1, info.stdout_len, stdout);
    printf("\n");

    if (info.stderr_len > 0) {
        printf("stderr (%zu bytes): ", info.stderr_len);
        fwrite(info.stderr_data, 1, info.stderr_len, stdout);
        printf("\n");
    }

    bfpp_debugger_free(dbg);
    return 0;
}
