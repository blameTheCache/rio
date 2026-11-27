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

/// Chooses where a split opens. With a target pane: the window holding
/// it, whichever window is focused (an error if it has closed). Without
/// one: the focused window, else any window, splitting its current pane.
pub fn pick_target<W: Copy + PartialEq>(
    windows: &[(W, Vec<usize>)],
    focused: Option<W>,
    target: Option<usize>,
) -> Result<(W, Option<usize>), String> {
    if let Some(pane) = target {
        return windows
            .iter()
            .find(|(_, panes)| panes.contains(&pane))
            .map(|(window, _)| (*window, Some(pane)))
            .ok_or_else(|| format!("source pane {pane} is closed"));
    }
    focused
        .filter(|f| windows.iter().any(|(w, _)| w == f))
        .or_else(|| windows.first().map(|(w, _)| *w))
        .map(|window| (window, None))
        .ok_or_else(|| "no rio window".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u8 = 1;
    const B: u8 = 2;

    fn windows() -> Vec<(u8, Vec<usize>)> {
        vec![(A, vec![1, 2]), (B, vec![3])]
    }

    #[test]
    fn split_targets_source_pane_not_focus() {
        assert_eq!(pick_target(&windows(), Some(B), Some(2)), Ok((A, Some(2))));
    }

    #[test]
    fn closed_source_pane_is_an_error() {
        assert_eq!(
            pick_target(&windows(), Some(B), Some(9)),
            Err("source pane 9 is closed".to_string())
        );
    }

    #[test]
    fn no_target_uses_focused_then_any_window() {
        assert_eq!(pick_target(&windows(), Some(B), None), Ok((B, None)));
        assert_eq!(pick_target(&windows(), None, None), Ok((A, None)));
        assert_eq!(
            pick_target::<u8>(&[], None, None),
            Err("no rio window".to_string())
        );
    }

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
