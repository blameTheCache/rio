//! Custom: `rio cli …`, commands that act on a running Rio over its
//! control pipe instead of opening a window of their own. Used by hcom's
//! Rio terminal preset (docs/rio-hcom.md).

use crate::cli::{CliAction, CliArgs};
use crate::ipc::{ENV_PANE, ENV_PIPE};

/// How long `rio cli` waits for Rio's answer (Rio answers within 5 s).
#[cfg(windows)]
const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(6);

/// The pipe to talk to: `--pipe`, else `$RIO_IPC`.
pub fn resolve_pipe(flag: Option<String>, env: Option<String>) -> Result<String, String> {
    flag.or(env)
        .filter(|pipe| !pipe.is_empty())
        .ok_or_else(|| format!("not inside a Rio pane ({ENV_PIPE} unset); pass --pipe"))
}

/// The pane to split next to: `--target-pane`, else `$RIO_PANE_ID`.
pub fn resolve_target(flag: Option<usize>, env: Option<String>) -> Option<usize> {
    flag.or_else(|| env.and_then(|id| id.trim().parse().ok()))
}

/// Runs a `rio cli` subcommand and returns the process exit code.
///
/// Output goes through `writeln!` with errors ignored: `println!` panics
/// when the reader has gone (e.g. PowerShell not waiting for a GUI-subsystem
/// exe), and a panic in rio.exe pops up a crash dialog.
pub fn run(args: CliArgs) -> i32 {
    use std::io::Write;
    match execute(args) {
        Ok(output) => {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{output}");
            let _ = out.flush();
            0
        }
        Err(err) => {
            let _ = writeln!(std::io::stderr(), "rio cli: {err}");
            1
        }
    }
}

#[cfg(windows)]
fn execute(args: CliArgs) -> Result<String, String> {
    use crate::ipc::pipe_windows::request;
    use crate::ipc::protocol::{Request, SplitRequest};

    let env = |name: &str| std::env::var(name).ok();
    let (pipe, req) = match args.action {
        CliAction::Ping { pipe } => (resolve_pipe(pipe, env(ENV_PIPE))?, Request::Ping),
        CliAction::Split {
            down,
            cwd,
            target_pane,
            pipe,
            cmd,
        } => {
            let pipe = resolve_pipe(pipe, env(ENV_PIPE))?;
            let cwd = match cwd {
                Some(cwd) => cwd,
                None => std::env::current_dir()
                    .map_err(|e| format!("no working directory: {e}"))?
                    .to_string_lossy()
                    .into_owned(),
            };
            let (exe, args) = cmd.split_first().ok_or("missing command after --")?;
            let split = SplitRequest {
                exe: exe.clone(),
                args: args.to_vec(),
                cwd,
                target_pane: resolve_target(target_pane, env(ENV_PANE)),
                down,
            };
            (pipe, Request::Split(split))
        }
    };
    let is_ping = matches!(req, Request::Ping);
    let response = request(&pipe, &req, TIMEOUT).map_err(|e| format!("{pipe}: {e}"))?;
    if !response.ok {
        return Err(response.error.unwrap_or_else(|| "rio refused".into()));
    }
    match (is_ping, response.pane) {
        (true, _) => Ok("ok".into()),
        (false, Some(pane)) => Ok(pane.to_string()),
        (false, None) => Err("rio did not report the new pane".into()),
    }
}

#[cfg(not(windows))]
fn execute(_args: CliArgs) -> Result<String, String> {
    Err("rio cli is only supported on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_without_pipe_errors() {
        let err = resolve_pipe(None, None).unwrap_err();
        assert!(err.contains("RIO_IPC unset"), "{err}");
        assert_eq!(
            resolve_pipe(Some("p".into()), Some("e".into())),
            Ok("p".to_string())
        );
        assert_eq!(resolve_pipe(None, Some("e".into())), Ok("e".to_string()));
        assert!(resolve_pipe(None, Some(String::new())).is_err());
    }

    #[test]
    fn cli_target_defaults_from_env() {
        assert_eq!(resolve_target(None, Some("5".into())), Some(5));
        assert_eq!(resolve_target(Some(7), Some("5".into())), Some(7));
        assert_eq!(resolve_target(None, None), None);
        assert_eq!(resolve_target(None, Some("junk".into())), None);
    }
}
