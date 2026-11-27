// Custom: git branch / status for the tab strip.
//
// Called on every redraw, so it must never block: the branch comes from
// reading `.git/HEAD` directly, and `git status` runs on a background thread
// at most once every few seconds per repo. Results are cached; the next
// redraw picks them up.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const STATUS_TTL: Duration = Duration::from_secs(3);
const ROOT_TTL: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitInfo {
    pub branch: String,
    /// Changed + untracked + conflicted entries.
    pub changed: u32,
    pub ahead: u32,
    pub behind: u32,
    /// Lines added / removed vs HEAD (staged + unstaged), as in the diff
    /// split. Untracked files aren't counted.
    pub added: u32,
    pub removed: u32,
}

struct Entry {
    info: Option<GitInfo>,
    fetched: Option<Instant>,
    in_flight: bool,
}

fn status_cache() -> &'static Mutex<HashMap<PathBuf, Entry>> {
    static C: OnceLock<Mutex<HashMap<PathBuf, Entry>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn root_cache() -> &'static Mutex<HashMap<PathBuf, (Instant, Option<PathBuf>)>> {
    static C: OnceLock<Mutex<HashMap<PathBuf, (Instant, Option<PathBuf>)>>> =
        OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Git info for the repo containing `cwd`, or `None` outside a repo.
pub fn info_for(cwd: &Path) -> Option<GitInfo> {
    let root = repo_root(cwd)?;

    let mut cache = status_cache().lock().ok()?;
    let entry = cache.entry(root.clone()).or_insert(Entry {
        info: None,
        fetched: None,
        in_flight: false,
    });
    let stale = entry.fetched.is_none_or(|t| t.elapsed() > STATUS_TTL);
    if stale && !entry.in_flight {
        entry.in_flight = true;
        let root_bg = root.clone();
        let _ = std::thread::Builder::new()
            .name("rio-git-status".into())
            .spawn(move || {
                let info = run_status(&root_bg);
                if let Ok(mut cache) = status_cache().lock() {
                    if let Some(e) = cache.get_mut(&root_bg) {
                        // Keep the last good value if git failed this time.
                        if info.is_some() {
                            e.info = info;
                        }
                        e.fetched = Some(Instant::now());
                        e.in_flight = false;
                    }
                }
            });
    }

    entry.info.clone().or_else(|| {
        head_branch(&root).map(|branch| GitInfo {
            branch,
            ..GitInfo::default()
        })
    })
}

/// Nearest ancestor of `cwd` containing `.git` (dir or worktree file).
fn repo_root(cwd: &Path) -> Option<PathBuf> {
    if let Ok(cache) = root_cache().lock() {
        if let Some((t, root)) = cache.get(cwd) {
            if t.elapsed() < ROOT_TTL {
                return root.clone();
            }
        }
    }
    let root = cwd
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .map(Path::to_path_buf);
    if let Ok(mut cache) = root_cache().lock() {
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(cwd.to_path_buf(), (Instant::now(), root.clone()));
    }
    root
}

/// Branch name from `.git/HEAD`, or a short hash when detached.
fn head_branch(root: &Path) -> Option<String> {
    let mut git_dir = root.join(".git");
    if git_dir.is_file() {
        // Worktree / submodule: `.git` is a file "gitdir: <path>".
        let text = std::fs::read_to_string(&git_dir).ok()?;
        let path = text.trim().strip_prefix("gitdir:")?.trim();
        git_dir = root.join(path);
    }
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    parse_head(&head)
}

fn parse_head(head: &str) -> Option<String> {
    let head = head.trim();
    if let Some(r) = head.strip_prefix("ref:") {
        let r = r.trim();
        Some(r.strip_prefix("refs/heads/").unwrap_or(r).to_string())
    } else if head.len() >= 7 {
        Some(head[..7].to_string())
    } else {
        None
    }
}

fn git_output(root: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C")
        .arg(root)
        // Never run repo-configured fsmonitor hooks just because a pane
        // cd'd into a repo.
        .args(["-c", "core.fsmonitor=false", "--no-optional-locks"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn run_status(root: &Path) -> Option<GitInfo> {
    let mut info = parse_status(&git_output(root, &["status", "--porcelain=v2", "--branch"])?)?;
    // `HEAD` fails in a repo without commits; fall back to staged changes.
    // Never run repo-configured external diff tools or textconv filters
    // from a background refresh.
    let stat = git_output(
        root,
        &["diff", "--no-ext-diff", "--no-textconv", "HEAD", "--shortstat"],
    )
    .or_else(|| {
        git_output(
            root,
            &["diff", "--no-ext-diff", "--no-textconv", "--cached", "--shortstat"],
        )
    });
    if let Some(stat) = stat {
        let (added, removed) = parse_shortstat(&stat);
        info.added = added;
        info.removed = removed;
    }
    Some(info)
}

/// " 3 files changed, 121 insertions(+), 4 deletions(-)" -> (121, 4).
fn parse_shortstat(text: &str) -> (u32, u32) {
    let (mut added, mut removed) = (0, 0);
    for part in text.split(',') {
        let part = part.trim();
        let n = part
            .split_whitespace()
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        if part.contains("insertion") {
            added = n;
        } else if part.contains("deletion") {
            removed = n;
        }
    }
    (added, removed)
}

fn parse_status(text: &str) -> Option<GitInfo> {
    let mut info = GitInfo::default();
    let mut oid = String::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("# branch.head ") {
            info.branch = head.to_string();
        } else if let Some(o) = line.strip_prefix("# branch.oid ") {
            oid = o.to_string();
        } else if let Some(ab) = line.strip_prefix("# branch.ab ") {
            for part in ab.split_whitespace() {
                if let Some(n) = part.strip_prefix('+') {
                    info.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    info.behind = n.parse().unwrap_or(0);
                }
            }
        } else if !line.starts_with('#') && !line.is_empty() {
            info.changed += 1;
        }
    }
    if info.branch == "(detached)" {
        info.branch = oid.chars().take(7).collect();
    }
    if info.branch.is_empty() {
        return None;
    }
    Some(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_head_ref_and_detached() {
        assert_eq!(parse_head("ref: refs/heads/custom\n").as_deref(), Some("custom"));
        assert_eq!(
            parse_head("24aa095182deadbeef\n").as_deref(),
            Some("24aa095")
        );
    }

    #[test]
    fn parses_porcelain_v2() {
        let text = "# branch.oid 24aa095182\n# branch.head custom\n# branch.upstream origin/custom\n# branch.ab +2 -1\n1 .M N... 100644 100644 100644 a b src/x.rs\n? new.txt\n";
        let info = parse_status(text).unwrap();
        assert_eq!(info.branch, "custom");
        assert_eq!((info.changed, info.ahead, info.behind), (2, 2, 1));
    }

    #[test]
    fn parses_shortstat() {
        assert_eq!(
            parse_shortstat(" 4 files changed, 121 insertions(+), 3 deletions(-)\n"),
            (121, 3)
        );
        assert_eq!(parse_shortstat(" 1 file changed, 1 insertion(+)\n"), (1, 0));
        assert_eq!(parse_shortstat(" 1 file changed, 2 deletions(-)\n"), (0, 2));
        assert_eq!(parse_shortstat(""), (0, 0));
    }

    #[test]
    fn detached_head_uses_short_oid() {
        let text = "# branch.oid 24aa095182abc\n# branch.head (detached)\n";
        assert_eq!(parse_status(text).unwrap().branch, "24aa095");
    }
}
