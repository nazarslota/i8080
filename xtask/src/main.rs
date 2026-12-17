//! Project chores, written in Rust instead of shell scripts. The `xtask`
//! alias in `.cargo/config.toml` runs this binary:
//!
//! ```sh
//! cargo xtask check
//! cargo xtask roms
//! cargo xtask --help
//! ```

mod check;
mod roms;

use std::env;
use std::path::Path;
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};

/// Project chores for the i8080 workspace.
#[derive(Parser)]
struct Args {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Formats the code, then runs clippy, the tests and rustdoc. Stops at
    /// the first step that fails; clippy and rustdoc fail on any warning.
    Check,
    /// Downloads the free ROMs, tapes and disk images into roms/ and checks
    /// each against its SHA-256. Skips the files that are already there.
    Roms,
}

fn main() -> ExitCode {
    let result = match Args::parse().task {
        Task::Check => check::run(),
        Task::Roms => roms::run(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The root of the workspace, one level above `xtask/`.
fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask/ sits inside the workspace root")
}

/// Prints `command`, runs it and fails if it exits with an error.
fn run(command: &mut Command) -> Result<(), String> {
    let line = describe(command);
    eprintln!("$ {line}");
    let status = command
        .status()
        .map_err(|error| format!("{line}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{line}: {status}"))
    }
}

/// The shell line for `command`, such as
/// `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`.
fn describe(command: &Command) -> String {
    let envs = command.get_envs().filter_map(|(key, value)| {
        Some(format!(
            "{}={:?} ",
            key.to_string_lossy(),
            value?.to_string_lossy()
        ))
    });
    let program = Path::new(command.get_program())
        .file_name()
        .unwrap_or(command.get_program());
    let mut line: String = envs.collect();
    line.push_str(&program.to_string_lossy());
    for arg in command.get_args() {
        line.push(' ');
        line.push_str(&arg.to_string_lossy());
    }
    line
}
