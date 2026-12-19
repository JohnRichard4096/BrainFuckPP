//! The same thing through the C ABI surface, from Rust.
//!
//! ```sh
//! cargo run --example embed_ffi
//! ```

use std::ffi::{c_char, CStr};
use std::ptr;

use bfpp::ffi::*;

fn main() {
    let src = b"^{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{{*v.";
    let mut err: *mut c_char = ptr::null_mut();

    let dbg = unsafe { bfpp_debugger_new(src.as_ptr(), src.len(), &mut err) };
    if dbg.is_null() {
        unsafe {
            let msg = CStr::from_ptr(err).to_string_lossy().into_owned();
            eprintln!("compile failed: {msg}");
            bfpp_string_free(err);
        }
        return;
    }

    unsafe {
        assert_eq!(bfpp_debugger_run(dbg), 0);
        let info = bfpp_debugger_info(dbg);
        println!(
            "pc={} ptr={} cell={} steps={} halted={}",
            info.pc, info.ptr, info.cell, info.steps, info.halted
        );
        println!(
            "rptr=R{} regs={:02x?}",
            info.rptr, info.regs
        );
        let out = std::slice::from_raw_parts(info.stdout_data, info.stdout_len);
        println!("stdout: {:?}", String::from_utf8_lossy(out));
        bfpp_debugger_free(dbg);
    }
}
