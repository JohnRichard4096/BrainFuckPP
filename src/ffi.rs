//! C ABI for embedding the debugger.
//!
//! Every entry point is `extern "C"` and null-safe: passing a null handle is an
//! error, never a crash. Functions that can fail return `0` on success and `-1`
//! on failure; the message is available from [`bfpp_last_error`] (thread-local)
//! and, after a failed call, from the `error` field of [`BfppDebugInfo`].
//!
//! See `include/bfpp.h` for the C declarations.

use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_int};
use std::ptr;

use crate::debugger::Debugger;
use crate::vm::Config;

/// Opaque handle handed to C callers.
pub struct BfppDebugger {
    inner: Debugger,
    error_buf: CString,
}

/// Snapshot returned to C callers.
///
/// `stdout_data` and `stderr_data` borrow the debugger's internal buffers. They
/// stay valid until the next call that mutates the debugger, or until
/// [`bfpp_debugger_free`]. Copy what you need before then.
#[repr(C)]
pub struct BfppDebugInfo {
    pub pc: u32,
    pub ptr: u32,
    pub cell: u8,
    pub steps: u64,
    pub tape_len: u32,
    pub rptr: u8,
    pub regs: [u8; 4],
    pub halted: u8,
    pub started: u8,
    pub breakpoint_count: u32,
    pub stdout_data: *const u8,
    pub stdout_len: usize,
    pub stderr_data: *const u8,
    pub stderr_len: usize,
    pub error: *const c_char,
}

thread_local! {
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::new("").expect("empty"));
}

fn set_error(msg: &str) {
    LAST_ERROR.with(|slot| {
        *slot.borrow_mut() = CString::new(msg).unwrap_or_else(|_| CString::new("error").unwrap());
    });
}

fn dup_cstring(text: &str) -> *mut c_char {
    CString::new(text)
        .map(|c| c.into_raw())
        .unwrap_or(ptr::null_mut())
}

unsafe fn fail(msg: &str, error: *mut *mut c_char) -> *mut BfppDebugger {
    unsafe {
        set_error(msg);
        if !error.is_null() {
            *error = dup_cstring(msg);
        }
        ptr::null_mut()
    }
}

fn empty_info() -> BfppDebugInfo {
    BfppDebugInfo {
        pc: 0,
        ptr: 0,
        cell: 0,
        steps: 0,
        tape_len: 0,
        rptr: 0,
        regs: [0; 4],
        halted: 0,
        started: 0,
        breakpoint_count: 0,
        stdout_data: ptr::null(),
        stdout_len: 0,
        stderr_data: ptr::null(),
        stderr_len: 0,
        error: ptr::null(),
    }
}

impl BfppDebugger {
    fn refresh_error(&mut self) {
        let msg = self.inner.last_error().unwrap_or("");
        self.error_buf = CString::new(msg).unwrap_or_else(|_| CString::new("error").unwrap());
    }
}

/// The message from the last failed call on this thread.
///
/// The pointer is owned by the library and stays valid until the next failure
/// on the same thread.
#[unsafe(no_mangle)]
pub extern "C" fn bfpp_last_error() -> *const c_char {
    LAST_ERROR.with(|slot| slot.borrow().as_ptr())
}

/// Free a string returned by this library (for example the `error` out-param).
///
/// # Safety
///
/// `text` must be null, or a pointer previously produced by this library via
/// `CString::into_raw` — for example the `error` out-param or the result of
/// [`bfpp_cstr_to_string`]. It must not be freed twice, and nothing may read it
/// afterwards.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_string_free(text: *mut c_char) {
    unsafe {
        if !text.is_null() {
            drop(CString::from_raw(text));
        }
    }
}

/// Build a debugger from Brainfuck source.
///
/// # Safety
///
/// `source` must point to at least `len` readable bytes that stay valid for the
/// whole call, and `len` must be that buffer's true length. `error` must be
/// null or a writable `*mut *mut c_char` slot. A non-null handle returned here
/// must eventually be released with [`bfpp_debugger_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_new(
    source: *const u8,
    len: usize,
    error: *mut *mut c_char,
) -> *mut BfppDebugger {
    unsafe {
        if source.is_null() {
            return fail("source pointer is null", error);
        }
        let bytes = std::slice::from_raw_parts(source, len);
        let text = String::from_utf8_lossy(bytes);
        match Debugger::from_source(&text, Config::default()) {
            Ok(inner) => Box::into_raw(Box::new(BfppDebugger {
                inner,
                error_buf: CString::new("").expect("empty"),
            })),
            Err(e) => fail(&e.to_string(), error),
        }
    }
}

/// Build a debugger from a `.bff` container.
///
/// # Safety
///
/// `data` must point to at least `len` readable bytes that stay valid for the
/// whole call, and `len` must be that buffer's true length. `error` must be
/// null or a writable `*mut *mut c_char` slot. A non-null handle returned here
/// must eventually be released with [`bfpp_debugger_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_from_bytecode(
    data: *const u8,
    len: usize,
    error: *mut *mut c_char,
) -> *mut BfppDebugger {
    unsafe {
        if data.is_null() {
            return fail("bytecode pointer is null", error);
        }
        let bytes = std::slice::from_raw_parts(data, len);
        match Debugger::from_bytecode(bytes, Config::default()) {
            Ok(inner) => Box::into_raw(Box::new(BfppDebugger {
                inner,
                error_buf: CString::new("").expect("empty"),
            })),
            Err(e) => fail(&e.to_string(), error),
        }
    }
}

/// Release a debugger handle.
///
/// # Safety
///
/// `dbg` must be null or a handle returned by [`bfpp_debugger_new`] or
/// [`bfpp_debugger_from_bytecode`] that has not been freed yet. The handle
/// becomes dangling after this call and must not be used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_free(dbg: *mut BfppDebugger) {
    unsafe {
        if !dbg.is_null() {
            drop(Box::from_raw(dbg));
        }
    }
}

/// Rewind to the start and clear captured output.
///
/// # Safety
///
/// `dbg` must be null or a live handle returned by this library and not yet
/// released with [`bfpp_debugger_free`]. The handle must not be used from two
/// threads at the same time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_reset(dbg: *mut BfppDebugger) -> c_int {
    unsafe {
        let Some(handle) = dbg.as_mut() else {
            set_error("null debugger");
            return -1;
        };
        handle.inner.reset();
        0
    }
}

/// Execute one instruction.
///
/// # Safety
///
/// `dbg` must be null or a live handle returned by this library and not yet
/// released with [`bfpp_debugger_free`]. The handle must not be used from two
/// threads at the same time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_step(dbg: *mut BfppDebugger) -> c_int {
    unsafe {
        let Some(handle) = dbg.as_mut() else {
            set_error("null debugger");
            return -1;
        };
        match handle.inner.step() {
            Ok(_) => 0,
            Err(e) => {
                set_error(&e.to_string());
                -1
            }
        }
    }
}

/// Restart and run to a breakpoint or the end.
///
/// # Safety
///
/// `dbg` must be null or a live handle returned by this library and not yet
/// released with [`bfpp_debugger_free`]. The handle must not be used from two
/// threads at the same time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_run(dbg: *mut BfppDebugger) -> c_int {
    unsafe {
        let Some(handle) = dbg.as_mut() else {
            set_error("null debugger");
            return -1;
        };
        match handle.inner.run() {
            Ok(()) => 0,
            Err(e) => {
                set_error(&e.to_string());
                -1
            }
        }
    }
}

/// Resume from the current pc.
///
/// # Safety
///
/// `dbg` must be null or a live handle returned by this library and not yet
/// released with [`bfpp_debugger_free`]. The handle must not be used from two
/// threads at the same time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_continue(dbg: *mut BfppDebugger) -> c_int {
    unsafe {
        let Some(handle) = dbg.as_mut() else {
            set_error("null debugger");
            return -1;
        };
        match handle.inner.continue_exec() {
            Ok(()) => 0,
            Err(e) => {
                set_error(&e.to_string());
                -1
            }
        }
    }
}

/// Set a breakpoint at a bytecode offset.
///
/// # Safety
///
/// `dbg` must be null or a live handle returned by this library and not yet
/// released with [`bfpp_debugger_free`]. The handle must not be used from two
/// threads at the same time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_set_breakpoint(dbg: *mut BfppDebugger, addr: u32) -> c_int {
    unsafe {
        let Some(handle) = dbg.as_mut() else {
            set_error("null debugger");
            return -1;
        };
        match handle.inner.set_breakpoint(addr as usize) {
            Ok(_) => 0,
            Err(e) => {
                set_error(&e);
                -1
            }
        }
    }
}

/// Remove every breakpoint.
///
/// # Safety
///
/// `dbg` must be null or a live handle returned by this library and not yet
/// released with [`bfpp_debugger_free`]. The handle must not be used from two
/// threads at the same time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_clear_breakpoints(dbg: *mut BfppDebugger) -> c_int {
    unsafe {
        let Some(handle) = dbg.as_mut() else {
            set_error("null debugger");
            return -1;
        };
        handle.inner.clear_breakpoints();
        0
    }
}

/// Queue bytes for the program's `,` instructions.
///
/// # Safety
///
/// `dbg` must be null or a live handle returned by this library and not yet
/// released with [`bfpp_debugger_free`]. `data` must point to at least `len`
/// readable bytes that stay valid for the whole call, and `len` must be that
/// buffer's true length. The handle must not be used from two threads at once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_feed_input(
    dbg: *mut BfppDebugger,
    data: *const u8,
    len: usize,
) -> c_int {
    unsafe {
        let Some(handle) = dbg.as_mut() else {
            set_error("null debugger");
            return -1;
        };
        if data.is_null() && len > 0 {
            set_error("input pointer is null");
            return -1;
        }
        let bytes = if len == 0 {
            &[][..]
        } else {
            std::slice::from_raw_parts(data, len)
        };
        handle.inner.feed_input(bytes);
        0
    }
}

/// Snapshot the debugger, including captured stdout and stderr.
///
/// # Safety
///
/// `dbg` must be null or a live handle returned by this library and not yet
/// released with [`bfpp_debugger_free`]. The `stdout_data` and `stderr_data`
/// pointers in the returned snapshot borrow the handle's internal buffers: they
/// stay valid only until the next call that mutates the debugger, or until
/// [`bfpp_debugger_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_debugger_info(dbg: *mut BfppDebugger) -> BfppDebugInfo {
    unsafe {
        let Some(handle) = dbg.as_mut() else {
            return empty_info();
        };
        handle.refresh_error();

        let inner = &handle.inner;
        let stdout = inner.stdout();
        let stderr = inner.stderr();

        BfppDebugInfo {
            pc: inner.pc() as u32,
            ptr: inner.ptr() as u32,
            cell: inner.cell(),
            steps: inner.steps(),
            tape_len: inner.tape_len() as u32,
            rptr: inner.rptr(),
            regs: inner.regs(),
            halted: inner.halted() as u8,
            started: inner.started() as u8,
            breakpoint_count: inner.breakpoint_count() as u32,
            stdout_data: stdout.as_ptr(),
            stdout_len: stdout.len(),
            stderr_data: stderr.as_ptr(),
            stderr_len: stderr.len(),
            error: handle.error_buf.as_ptr(),
        }
    }
}

/// Copy a C string into a Rust `String`, for callers that prefer it.
///
/// # Safety
///
/// `text` must be null or a valid NUL-terminated C string that stays valid for
/// the whole call. A non-null pointer returned here must be released with
/// [`bfpp_string_free`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn bfpp_cstr_to_string(text: *const c_char) -> *mut c_char {
    unsafe {
        if text.is_null() {
            return ptr::null_mut();
        }
        let s = CStr::from_ptr(text).to_string_lossy();
        dup_cstring(&s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_the_c_abi() {
        let src = b"+++.";
        let mut err: *mut c_char = ptr::null_mut();
        let dbg = unsafe { bfpp_debugger_new(src.as_ptr(), src.len(), &mut err) };
        assert!(!dbg.is_null());
        assert!(err.is_null());

        unsafe {
            assert_eq!(bfpp_debugger_run(dbg), 0);
            let info = bfpp_debugger_info(dbg);
            assert_eq!(info.stdout_len, 1);
            assert_eq!(*info.stdout_data, 3);
            assert_eq!(info.halted, 1);
            assert_eq!(info.started, 1);
            bfpp_debugger_free(dbg);
        }
    }

    #[test]
    fn reports_compile_errors_through_both_channels() {
        let src = b"[";
        let mut err: *mut c_char = ptr::null_mut();
        let dbg = unsafe { bfpp_debugger_new(src.as_ptr(), src.len(), &mut err) };
        assert!(dbg.is_null());
        assert!(!err.is_null());

        unsafe {
            let msg = CStr::from_ptr(err).to_string_lossy().into_owned();
            assert!(msg.contains("unmatched"), "{msg}");
            bfpp_string_free(err);

            let last = CStr::from_ptr(bfpp_last_error())
                .to_string_lossy()
                .into_owned();
            assert!(last.contains("unmatched"), "{last}");
        }
    }

    #[test]
    fn null_handles_are_errors_not_crashes() {
        unsafe {
            assert_eq!(bfpp_debugger_step(ptr::null_mut()), -1);
            let msg = CStr::from_ptr(bfpp_last_error())
                .to_string_lossy()
                .into_owned();
            assert!(msg.contains("null"), "{msg}");

            let info = bfpp_debugger_info(ptr::null_mut());
            assert_eq!(info.pc, 0);
            assert!(info.stdout_data.is_null());
        }
    }

    #[test]
    fn breakpoints_and_input_work_through_the_abi() {
        let src = b",[.,]";
        let mut err: *mut c_char = ptr::null_mut();
        let dbg = unsafe { bfpp_debugger_new(src.as_ptr(), src.len(), &mut err) };
        assert!(!dbg.is_null());

        unsafe {
            assert_eq!(bfpp_debugger_feed_input(dbg, b"ok".as_ptr(), 2), 0);
            assert_eq!(bfpp_debugger_set_breakpoint(dbg, 1), 0);
            assert_eq!(bfpp_debugger_run(dbg), 0);

            let info = bfpp_debugger_info(dbg);
            assert_eq!(info.breakpoint_count, 1);
            assert_eq!(info.pc, 1);
            assert!(!info.stderr_data.is_null());
            let msg = std::slice::from_raw_parts(info.stderr_data, info.stderr_len);
            assert!(String::from_utf8_lossy(msg).contains("Breakpoint 1"));

            assert_eq!(bfpp_debugger_clear_breakpoints(dbg), 0);
            assert_eq!(bfpp_debugger_continue(dbg), 0);

            let info = bfpp_debugger_info(dbg);
            let out = std::slice::from_raw_parts(info.stdout_data, info.stdout_len);
            assert_eq!(out, b"ok");

            bfpp_debugger_free(dbg);
        }
    }

    #[test]
    fn bytecode_loader_accepts_a_bff_blob() {
        let code = crate::compile("+++.").unwrap();
        let blob = crate::encode(&code);
        let mut err: *mut c_char = ptr::null_mut();
        let dbg = unsafe { bfpp_debugger_from_bytecode(blob.as_ptr(), blob.len(), &mut err) };
        assert!(!dbg.is_null());

        unsafe {
            assert_eq!(bfpp_debugger_run(dbg), 0);
            let info = bfpp_debugger_info(dbg);
            assert_eq!(*info.stdout_data, 3);
            bfpp_debugger_free(dbg);
        }
    }

    #[test]
    fn reset_clears_captured_output() {
        let src = b"+++.";
        let mut err: *mut c_char = ptr::null_mut();
        let dbg = unsafe { bfpp_debugger_new(src.as_ptr(), src.len(), &mut err) };

        unsafe {
            assert_eq!(bfpp_debugger_run(dbg), 0);
            assert_eq!(bfpp_debugger_info(dbg).stdout_len, 1);
            assert_eq!(bfpp_debugger_reset(dbg), 0);
            let info = bfpp_debugger_info(dbg);
            assert_eq!(info.stdout_len, 0);
            assert_eq!(info.pc, 0);
            assert_eq!(info.started, 0);
            bfpp_debugger_free(dbg);
        }
    }
}
