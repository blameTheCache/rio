//! Custom: control channel that lets `rio cli` (and so hcom) ask a running
//! Rio to open panes. See docs/superpowers/plans/2026-11-27-rio-hcom-panes.md.

#[cfg(windows)]
pub mod pipe_windows;
pub mod protocol;
pub mod quote;
