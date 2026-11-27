//! Custom: `rio cli …`, commands that act on a running Rio instead of
//! opening a window of their own.
//!
//! STUB (Task 1 of docs/superpowers/plans/2026-11-27-rio-hcom-panes.md):
//! `split` opens the command in a *new Rio window* and prints the fixed
//! pane id `4242`. It only exists to prove that hcom can read the id this
//! GUI-subsystem binary prints. The pipe-based version replaces it.

use crate::cli::{CliAction, CliArgs};

/// Fixed id the stub reports, so the hcom contract check can look for it.
pub const STUB_PANE_ID: usize = 4242;

/// Runs a `rio cli` subcommand and returns the process exit code.
pub fn run(args: CliArgs) -> i32 {
    match args.action {
        CliAction::Split { cwd, cmd, .. } => split_stub(cwd, cmd),
    }
}

#[cfg(windows)]
fn split_stub(cwd: Option<String>, cmd: Vec<String>) -> i32 {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => {
            eprintln!("rio cli split: cannot find rio.exe: {err}");
            return 1;
        }
    };

    // Our std handles may be the caller's pipes (hcom reads stdout until
    // it closes). Std's spawn inherits every inheritable handle, so make
    // ours non-inheritable first or the new window keeps hcom waiting.
    disinherit_std_handles();

    let mut command = Command::new(exe);
    if let Some(dir) = &cwd {
        command.arg("--working-dir").arg(dir);
    }
    command
        .arg("-e")
        .args(&cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Err(err) = command.spawn() {
        eprintln!("rio cli split: failed to start rio: {err}");
        return 1;
    }

    let mut out = std::io::stdout().lock();
    if writeln!(out, "{STUB_PANE_ID}").and_then(|_| out.flush()).is_err() {
        return 1;
    }
    0
}

#[cfg(not(windows))]
fn split_stub(_cwd: Option<String>, _cmd: Vec<String>) -> i32 {
    eprintln!("rio cli is only supported on Windows");
    1
}

#[cfg(windows)]
fn disinherit_std_handles() {
    use windows_sys::Win32::Foundation::{
        SetHandleInformation, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::System::Console::{
        GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
    };

    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: GetStdHandle has no preconditions; SetHandleInformation
        // only changes the inherit flag of a handle we own.
        unsafe {
            let handle = GetStdHandle(which);
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0);
            }
        }
    }
}
