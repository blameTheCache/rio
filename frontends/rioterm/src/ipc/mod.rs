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

/// Chooses which pane of a tab to split for a new agent, and whether
/// downwards: the largest pane (the source pane wins ties), split along
/// its longer side, so repeated splits stay a balanced grid instead of
/// ever-thinner strips. `panes` are `(route_id, width_px, height_px)`.
pub fn choose_split(
    panes: &[(usize, f32, f32)],
    source: usize,
    force_down: bool,
) -> Option<(usize, bool)> {
    let area = |&(_, w, h): &(usize, f32, f32)| w * h;
    let biggest = panes.iter().map(area).fold(0.0_f32, f32::max);
    let &(route, width, height) = panes
        .iter()
        .find(|p| p.0 == source && area(p) >= biggest)
        .or_else(|| panes.iter().find(|p| area(p) >= biggest))?;
    Some((route, force_down || height >= width))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_goes_to_largest_pane_along_longer_side() {
        // A wide window: the source pane is split sideways.
        assert_eq!(choose_split(&[(1, 1600.0, 800.0)], 1, false), Some((1, false)));
        // Source got narrow: the bigger neighbour is split, downwards
        // when it is taller than wide.
        let panes = [(1, 400.0, 800.0), (2, 800.0, 800.0), (3, 400.0, 900.0)];
        assert_eq!(choose_split(&panes, 1, false), Some((2, true)));
        // Ties keep the source pane.
        let panes = [(1, 800.0, 800.0), (2, 800.0, 800.0)];
        assert_eq!(choose_split(&panes, 2, false), Some((2, true)));
        // --down is respected.
        assert_eq!(choose_split(&[(1, 1600.0, 800.0)], 1, true), Some((1, true)));
        assert_eq!(choose_split(&[], 1, false), None);
    }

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
