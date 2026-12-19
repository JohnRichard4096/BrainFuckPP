//! Embedding the debugger from Rust — no FFI needed.
//!
//! ```sh
//! cargo run --example embed
//! ```

use bfpp::{Config, Debugger};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Accumulate 65 in R1, store it to the tape, print it.
    let src = format!("^{}*v.", "{".repeat(65));
    let mut dbg = Debugger::from_source(&src, Config::default())?;
    dbg.run()?;

    let info = dbg.info();
    println!(
        "pc={} ptr={} cell={} steps={} halted={}",
        info.pc, info.ptr, info.cell, info.steps, info.halted
    );
    println!(
        "rptr=R{} regs={:02x?}",
        info.rptr, info.regs
    );
    println!("stdout: {:?}", String::from_utf8_lossy(&info.stdout));
    Ok(())
}
