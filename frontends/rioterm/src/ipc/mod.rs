//! Custom: control channel that lets `rio cli` (and so hcom) ask a running
//! Rio to open panes. See docs/superpowers/plans/2026-11-27-rio-hcom-panes.md.

#[cfg(windows)]
pub mod pipe_windows;
pub mod protocol;
pub mod quote;

/// Env var naming the pipe of the Rio a pane belongs to.
pub const ENV_PIPE: &str = "RIO_IPC";
/// Env var holding the pane's own route id.
pub const ENV_PANE: &str = "RIO_PANE_ID";

/// Environment every pane process gets, so `rio cli` run inside it can
/// find this Rio and name the pane it was started from.
pub fn pane_env(pipe: &str, route_id: usize) -> Vec<(String, String)> {
    vec![
        (ENV_PIPE.to_string(), pipe.to_string()),
        (ENV_PANE.to_string(), route_id.to_string()),
    ]
}

/// [`pane_env`] for this process's own pipe.
pub fn own_pane_env(route_id: usize) -> Vec<(String, String)> {
    pane_env(&protocol::pipe_name(std::process::id()), route_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pane_env_pairs() {
        assert_eq!(
            pane_env(r"\\.\pipe\rio-ipc-7", 3),
            vec![
                ("RIO_IPC".to_string(), r"\\.\pipe\rio-ipc-7".to_string()),
                ("RIO_PANE_ID".to_string(), "3".to_string()),
            ]
        );
    }
}
