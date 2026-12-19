//! The examples in README.md and docs/embedding.md, kept honest.

use bfpp::{Config, Debugger};

#[test]
fn readme_embedding_example() {
    let mut dbg = Debugger::from_source("++++++++[>++++<-]>.", Config::default()).unwrap();
    dbg.run().unwrap();
    let info = dbg.info();
    assert_eq!(info.stdout, b" ");
    assert_eq!(info.regs, [0; 4]);
}

#[test]
fn embedding_page_example() {
    let src = format!("^{}*v.", "{".repeat(65));
    let mut dbg = Debugger::from_source(&src, Config::default()).unwrap();
    dbg.run().unwrap();

    let info = dbg.info();
    assert_eq!(info.stdout, b"A");
    assert_eq!(info.regs, [0, 65, 0, 0]);
    assert_eq!(info.rptr, 0);
}

#[test]
fn index_page_examples() {
    // examples/registers.bf prints A
    let src = std::fs::read_to_string(format!(
        "{}/examples/registers.bf",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut dbg = Debugger::from_source(&src, Config::default()).unwrap();
    dbg.run().unwrap();
    assert_eq!(dbg.info().stdout, b"A");

    // examples/indirect.bf prints 3
    let src = std::fs::read_to_string(format!(
        "{}/examples/indirect.bf",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap();
    let mut dbg = Debugger::from_source(&src, Config::default()).unwrap();
    dbg.run().unwrap();
    assert_eq!(dbg.info().stdout, &[3]);
}
