//! `cargo xtask check`: the four steps `AGENTS.md` asks for before a commit.

use std::env;
use std::process::Command;

use crate::workspace_root;

/// Formats the code, then runs clippy, the tests and rustdoc, and stops at
/// the first step that fails.
pub fn run() -> Result<(), String> {
    crate::run(cargo().args(["fmt", "--all"]))?;
    crate::run(cargo().args([
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]))?;
    crate::run(cargo().args(["test", "--workspace"]))?;
    crate::run(
        cargo()
            .args(["doc", "--workspace", "--no-deps"])
            .env("RUSTDOCFLAGS", "-D warnings"),
    )
}

/// A `cargo` command that runs in the workspace root.
fn cargo() -> Command {
    // Cargo puts its own path in CARGO when it runs xtask, so the steps use
    // the same toolchain as `cargo xtask`.
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.current_dir(workspace_root());
    command
}
