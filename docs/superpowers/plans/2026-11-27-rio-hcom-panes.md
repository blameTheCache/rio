# Rio as an hcom Terminal: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `hcom claude`, `hcom codex` and `hcom agy`, typed in a Rio pane, open each agent in a new split of the same Rio window, next to the pane they were typed in, instead of a separate Warp window.

**Architecture:** Each Rio process serves a Windows named pipe and puts its name (`RIO_IPC`) and the pane's own id (`RIO_PANE_ID`) into the environment of every pane. A new `rio cli split -- <exe> <args…>` subcommand sends a one-line JSON request over that pipe. Rio opens the split next to the calling pane with the existing `ContextManager::split_with_command`, using a command line it quotes itself. It replies with the new pane's id only after the child process has started. hcom uses this through a custom terminal preset. Closing relies on Rio already closing a pane when its process exits. Task 7 proves that.

**Tech Stack:** Rust 1.99.1; `windows-sys` 0.60.2 (already a Windows dependency of `frontends/rioterm`; adds features); `serde` (workspace); `serde_json` (already in `Cargo.lock`, added as a direct dependency); `clap` 4 (already used in `frontends/rioterm/src/cli.rs`).

**Spec:** `docs/superpowers/plans/2026-11-27-agent-board-pilot.md`, the pilot results. The decision there was to use hcom for messaging, and gap (f) was "hcom can't open agents in Rio panes". This plan closes gap (f). It was revised after an external review on 2026-11-27, which led to the two early proof steps, the explicit pane identity, the quoted argv, and the full-lifecycle test.

## How to review this plan (for the checking agent)

1. **Security:** can any process other than the same Windows user's own processes open the pipe and run commands through Rio? Check Task 3's access rules.
2. Can a malformed, huge, or slow client hang Rio's UI thread or crash the pipe server?
3. **Identity:** does every pane, including the first (pre-started) shell, carry its own `RIO_PANE_ID`? Do the split reply and the new child's `RIO_PANE_ID` always name the same, new pane?
4. **Quoting:** is each argument the child receives byte-for-byte what `rio cli split` was given, including spaces, quotes, and trailing backslashes?
5. Do Tasks 0–1 really settle the two unknowns (hcom reading the pane id from a GUI-subsystem `rio.exe`, and windows closing on `hcom kill`) before any pipe code is written?

## Global Constraints

- Fork-only (`custom` branch of `blameTheCache/rio`); never merge from or rebase onto upstream `raphamorim/rio`.
- Pipe server and CLI client are `#[cfg(windows)]`. On other platforms, `rio cli` prints `rio cli is only supported on Windows` and exits 1.
- Pipe name: `\\.\pipe\rio-ipc-<process id>`. Env vars set in every pane: `RIO_IPC` (pipe name) and `RIO_PANE_ID` (that pane's decimal route id).
- Protocol v1 has only `ping` and `split`. A split carries an executable, an argument list, an explicit working directory, and an optional target pane. UTF-8 JSON, one request line and one response line per connection, each ≤ 64 KiB. The server replies within 5 s or sends `{"ok":false,"error":"timeout"}`.
- Pipe access: only the current user's SID, `PIPE_REJECT_REMOTE_CLIENTS`. No TCP, no world-accessible pipe.
- **Never pass argv through `teletypewriter::create_pty`'s `args`**. It joins them with plain spaces (`teletypewriter/src/windows/mod.rs:53`). IPC splits pass a single, fully quoted command line as `program` with empty `args`. Don't change `create_pty` itself: the git-diff pane passes a pre-quoted argument (`"\"core.pager=less -R -+F -+X\""`, `screen/mod.rs` ~1745), and quoting it again would break it.
- Mark new fork code with `/// Custom:` doc comments (existing convention, e.g. `split_with_command` at `frontends/rioterm/src/context/mod.rs:1457`).
- Commit after every task: `feat(ipc): …`.

## Review Focus

1. **Launch from window A, then focus window B before Rio handles the request** → the split still opens in window A next to the calling pane. Pinned in Task 5 (`split_targets_source_pane_not_focus`, plus a manual two-window check).
2. **Arguments with spaces, embedded quotes, or trailing backslashes** (`C:\Users\x\hcom pilot\a.ps1`, `q"z`, `dir\`) → the child receives exactly those arguments. Pinned in Task 2 (`quote_round_trips_via_commandlinetoargvw`) and Task 6 Step 5 (child writes its received args to a file).
3. **`--target-pane` names a pane that has closed** → `{"ok":false,"error":"source pane <n> is closed"}`; nothing opens anywhere. Pinned in Task 5 (`closed_source_pane_is_an_error`).
4. **A request line over 64 KiB, invalid JSON, or a client that connects and sends nothing** → `ok:false` or the connection drops after 5 s; the server keeps serving. Pinned in Task 3 (`oversize_and_garbage_requests_get_errors`, `silent_client_does_not_block_next`).
5. **The first pane comes from the pre-started shell** (`prespawn_pty`, `context/mod.rs:277`), which starts before `create_context` assigns ids (line 334) → it still gets its own `RIO_PANE_ID` because the id is reserved at prespawn time. Pinned in Task 4 (`prespawned_pane_keeps_reserved_id`).

---

## Stage 1: Prove the contract (no pipe yet)

### Task 0: Baseline, agents in separate Rio windows (decision point)

**Files:** Modify `docs/superpowers/plans/2026-11-27-agent-board-pilot.md` (append results).

- [ ] **Step 1:** Run `hcom config terminal --info` and record the installed version's preset fields. Then `hcom config terminal "rio -e powershell -NoProfile -ExecutionPolicy Bypass -File {script}"`.
- [ ] **Step 2:** From a Rio pane in a test repo, run `hcom codex` (one agent only). Check and record:
  - (i) a new Rio window opens running Codex;
  - (ii) Codex's working directory is the repo you launched from (ask it `pwd`);
  - (iii) `hcom list` shows it `listening` with `hooks=true`.
- [ ] **Step 3:** `hcom kill <name>`. Check and record:
  - (iv) that window closes;
  - (v) the original Rio window and its pane are still alive;
  - (vi) no `powershell` process is left running the launch script (`Get-Process powershell` before and after).
- [ ] **Step 4: Decision.** If separate windows are acceptable, stop here: keep the preset, write `docs/rio-hcom.md`, done. Otherwise run `hcom config terminal default` and continue.

### Task 1: Prove that hcom reads the pane id from `rio.exe` (stub CLI)

**Files:**
- Modify: `frontends/rioterm/src/cli.rs`. Add an optional subcommand: `Cli { #[command(subcommand)] command: Option<CliCommand> }`, `CliCommand::Cli(CliArgs)`, where `CliArgs` has a subcommand `Split { #[arg(long)] cwd: Option<String>, #[arg(long)] target_pane: Option<usize>, #[arg(long)] pipe: Option<String>, #[arg(long)] down: bool, #[arg(last = true, required = true)] cmd: Vec<String> }`.
- Modify: `frontends/rioterm/src/main.rs`. Right after `cli::Cli::parse()` (line ~150), before any window or GPU setup: for `rio cli split`, the **stub** spawns `rio -e <cmd…>` (a new window, as Task 0 does), prints `4242` plus a newline to stdout, flushes, and exits 0. The spawned `rio -e` must **not** inherit handles (`CreateProcessW` with `bInheritHandles = FALSE` and std handles closed), or hcom hangs until the window closes. Task 0 hit exactly this: 143 s.

- [ ] **Step 1: Write failing test** `cli_parses_split`: `Cli::try_parse_from(["rio","cli","split","--cwd","C:\\x","--","powershell","-File","a b.ps1"])` → `Split{cwd:Some("C:\\x"), cmd:[3 items]}`. Also check that plain `["rio"]` still parses with `command == None`.
- [ ] **Step 2:** FAIL → **Step 3:** implement the stub → **Step 4:** `cargo test -p rioterm` PASS, then `cargo build --profile fast`.
- [ ] **Step 5: Contract check through real hcom.** In `~/.hcom/config.toml`:
  ```toml
  [terminal.presets.riostub]
  open = "<path-to-built>\\rio.exe cli split --cwd {cwd} -- powershell -NoProfile -ExecutionPolicy Bypass -File {script}"
  close = "cmd /c echo {pane_id}> %TEMP%\\hcom-close-id.txt"
  binary = "rio"
  ```
  This preset has **no** `pane_id_env`, which forces hcom to use the `{id}` it captured from stdout. Run `hcom config terminal riostub`, then `hcom codex`. Record:
  - (i) `hcom codex` returns promptly, within the time it took in Task 0;
  - (ii) Codex starts;
  - (iii) after `hcom kill <name>`, `%TEMP%\hcom-close-id.txt` contains exactly `4242`.
- [ ] **Step 6: Gate.** If (iii) fails, hcom can't read stdout from GUI-subsystem `rio.exe`. Before continuing, add a tiny console-subsystem `rio-cli.exe` `[[bin]]` (same code path) and re-run Step 5 with it. Record which binary works. Restore `hcom config terminal default`.
- [ ] **Step 7:** Commit `feat(ipc): rio cli split stub + hcom contract check`.

## Stage 2: Build it

### Task 2: Protocol types and Windows argv quoting

**Files:**
- Create: `frontends/rioterm/src/ipc/mod.rs`, `frontends/rioterm/src/ipc/protocol.rs`, `frontends/rioterm/src/ipc/quote.rs`
- Modify: `frontends/rioterm/src/main.rs` (`mod ipc;`), `frontends/rioterm/Cargo.toml` (`serde_json = "1"`; `windows-sys` feature `Win32_UI_Shell` is already present for `CommandLineToArgvW` in tests)

**Interfaces (produces):**
- `pub enum Request { Ping, Split(SplitRequest) }`, `#[serde(tag = "op", rename_all = "lowercase")]`
- `pub struct SplitRequest { pub exe: String, pub args: Vec<String>, pub cwd: String, pub target_pane: Option<usize>, #[serde(default)] pub down: bool }`
- `pub struct Response { pub ok: bool, pub pane: Option<usize>, pub error: Option<String> }`, with `Response::pane(id)` and `Response::err(msg)`
- `pub const MAX_LINE: usize = 65_536;`
- `pub fn parse_request(line: &str) -> Result<Request, String>`: rejects lines over `MAX_LINE`, invalid JSON, an empty `exe`, more than 256 `args`, and a `cwd` that isn't an existing directory
- `pub fn pipe_name(pid: u32) -> String` → `\\.\pipe\rio-ipc-<pid>`
- `pub fn quote_arg(arg: &str) -> String`: MS C runtime / `CommandLineToArgvW` rules. Quote when the argument is empty or contains a space, tab or `"`. Inside quotes, double the backslashes that come before a `"` or the closing quote, and escape `"` as `\"`.
- `pub fn command_line(exe: &str, args: &[String]) -> String`: `quote_arg(exe)` and each `quote_arg(arg)`, joined by single spaces

- [ ] **Step 1: Write failing tests:**
  - `parses_split`: `{"op":"split","exe":"powershell","args":["-File","C:\\a b\\x.ps1"],"cwd":"<existing tmp dir>"}` → `Split` with 2 args.
  - `rejects_empty_exe`, `rejects_oversize_line` (`"x".repeat(MAX_LINE + 1)`), `rejects_garbage` (`"{not json"`), `rejects_missing_cwd`.
  - `response_shapes`: `Response::pane(12)` serializes with `"ok":true` and `"pane":12`; `Response::err("x")` with `"ok":false` and `"error":"x"`.
  - `pipe_name_format`: `pipe_name(42) == r"\\.\pipe\rio-ipc-42"`.
  - `quote_simple`: `quote_arg("abc") == "abc"`, `quote_arg("") == "\"\""`, `quote_arg("a b") == "\"a b\""`.
  - `quote_round_trips_via_commandlinetoargvw` (`#[cfg(windows)]`): for `exe = r"C:\Program Files\x\y.exe"` and args `["C:\\Users\\x\\hcom pilot\\a.ps1", "q\"z", "dir\\", "dir with space\\", "", "plain"]`, `CommandLineToArgvW(command_line(..))` returns exactly `[exe, args…]`.
- [ ] **Step 2:** `cargo test -p rioterm ipc::` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test -p rioterm ipc::` → PASS.
- [ ] **Step 5:** Commit `feat(ipc): protocol types and Windows argv quoting`.

### Task 3: Named-pipe server and client (Windows)

**Files:**
- Create: `frontends/rioterm/src/ipc/pipe_windows.rs`
- Modify: `frontends/rioterm/Cargo.toml` (`windows-sys` features: add `Win32_System_Pipes`, `Win32_Storage_FileSystem`, `Win32_Security_Authorization`)

**Interfaces:**
- Consumes: `Request`, `Response`, `parse_request`, `MAX_LINE` (Task 2)
- Produces:
  - `pub fn serve(name: &str, handler: impl Fn(Request) -> Response + Send + Sync + 'static) -> std::io::Result<()>`: one accept thread loops `CreateNamedPipeW` → `ConnectNamedPipe`. Each connection goes to its own short-lived thread: read one line (5 s timeout) → `handler` → write one line → disconnect. A slow client never blocks the next.
  - `pub fn request(name: &str, req: &Request, timeout: Duration) -> std::io::Result<Response>`: client side, using `WaitNamedPipeW` + `CreateFileW`.
  - `fn current_user_sddl() -> std::io::Result<String>`: `"D:P(A;;GA;;;<user SID string>)"` from the process token (`OpenProcessToken` → `GetTokenInformation(TokenUser)` → `ConvertSidToStringSidW`). Pipes are created with this descriptor plus `PIPE_REJECT_REMOTE_CLIENTS`.

- [ ] **Step 1: Write failing tests** (`#[cfg(windows)]`; unique pipe name per test, `rio-ipc-test-<pid>-<n>`):
  - `ping_round_trip`: `serve(name, |_| Response::pane(0))`; `request(name, &Request::Ping, 2s)` → `ok == true`.
  - `split_reaches_handler`: the handler echoes `args.len()` as `pane` → `Some(2)` for a 2-arg split.
  - `oversize_and_garbage_requests_get_errors`: raw writes of `"{not json\n"` and a `MAX_LINE + 1` line each get `"ok":false`; a following `Ping` still succeeds.
  - `silent_client_does_not_block_next`: one client opens the pipe and sends nothing; a second client's `Ping` succeeds within 2 s.
  - `sddl_names_only_current_user`: starts with `D:P(A;;GA;;;S-1-5-` and contains exactly one `(A;`.
- [ ] **Step 2:** `cargo test -p rioterm ipc::pipe_windows` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the same command 3 times → PASS every time.
- [ ] **Step 5:** Commit `feat(ipc): per-user named pipe server and client`.

### Task 4: Every pane knows its own id

**Files:**
- Modify: `frontends/rioterm/src/context/mod.rs`:
  - `prespawn_pty` (line 277) reserves `ROUTE_ID_COUNTER.fetch_add(1, SeqCst)` and stores it in `PRESPAWNED_PTY` with the PTY: `(cols, rows, route_id, pty)`. It spawns with `pane_env(pipe, Some(reserved))`.
  - `take_prespawned_pty` returns `(route_id, pty)`.
  - `create_context` (line 334) uses the reserved id when it takes the prespawned PTY. Otherwise it takes a fresh id **before** spawning, and passes `pane_env(pipe, Some(route_id))` merged into the env vector given to `create_pty` (call sites at lines ~406 and ~438).
- Modify: `frontends/rioterm/src/ipc/mod.rs` (`pane_env`)

**Interfaces:**
- Produces: `pub fn pane_env(pipe: &str, route_id: usize) -> Vec<(String, String)>` → `[("RIO_IPC", pipe), ("RIO_PANE_ID", route_id.to_string())]`. The pipe name is `ipc::pipe_name(std::process::id())`.

- [ ] **Step 1: Write failing tests:**
  - `pane_env_pairs`: `pane_env(r"\\.\pipe\rio-ipc-7", 3)` equals the two pairs above.
  - `prespawned_pane_keeps_reserved_id` (`#[cfg(windows)]`): after `prespawn_pty(..)` reserves id `r`, the first `create_context` for the same size has `route_id == r`, and the next context gets an id greater than `r`.
- [ ] **Step 2:** FAIL → **Step 3:** implement → **Step 4:** `cargo test -p rioterm` PASS.
- [ ] **Step 5: Manual:** fast build. In the first pane and in a new split, `$env:RIO_IPC; $env:RIO_PANE_ID` shows the same pipe name and two different ids.
- [ ] **Step 6:** Commit `feat(ipc): every pane carries RIO_IPC and its own RIO_PANE_ID`.

### Task 5: Rio opens the split next to the source pane

**Files:**
- Modify: `rio-vt/src/event/mod.rs:129`. Add `RioEvent::IpcSplit { line: String, reply: IpcReply }` with `pub type IpcReply = std::sync::Arc<std::sync::Mutex<Option<std::sync::mpsc::Sender<String>>>>`. Carry the raw JSON line, not rioterm types, so `rio-vt` gains no dependency. `RioEvent` is `#[derive(Clone)]`, which this satisfies.
- Modify: `frontends/rioterm/src/context/mod.rs`. `split_with_command` (line 1459) gains a `down: bool` parameter; the git-diff caller passes `false`. Add `pub fn focus_route(&mut self, route_id: usize) -> bool`, which switches to the tab and pane holding `route_id`, or returns false.
- Modify: `frontends/rioterm/src/application.rs`. At startup (Windows), `ipc::serve(pipe_name(pid), handler)`. The handler answers `Ping` directly. For `Split`, it sends `RioEvent::IpcSplit` through the event proxy to window 0's id (as the watcher does) and waits up to 5 s for the reply. Handle `IpcSplit` in the event match next to `RioEvent::Bell` (line ~953).

**Interfaces:**
- Consumes: `SplitRequest`, `Response`, `command_line` (Task 2); `pane_env` (Task 4)
- Produces:
  - `pub fn pick_target(windows: &[(WindowId, Vec<usize>)], last_focused: Option<WindowId>, target: Option<usize>) -> Result<(WindowId, Option<usize>), String>`. With `Some(t)`: the window holding `t`, otherwise `Err(format!("source pane {t} is closed"))`. With `None`: `last_focused` and no pane, otherwise `Err("no rio window")`. It never looks at which window is currently focused when a target is given.
  - Handling: `pick_target` → in that window, `focus_route(t)` if any → `split_with_command(rich_text_id, command_line(&exe, &args), vec![], Some(cwd), down, sugarloaf)`. When it returns `Some(new_id)`, the PTY and child have been created, so reply `Response::pane(new_id)`. When it returns `None`, reply `Response::err("spawn failed")`. Then mark dirty and request a redraw.

- [ ] **Step 1: Write failing tests:**
  - `split_targets_source_pane_not_focus`: `pick_target(&[(A, vec![1,2]), (B, vec![3])], Some(B), Some(2))` → `Ok((A, Some(2)))`.
  - `closed_source_pane_is_an_error`: `pick_target(.., Some(B), Some(9))` → `Err("source pane 9 is closed")`.
  - `no_target_uses_last_focused`: `pick_target(.., Some(B), None)` → `Ok((B, None))`; with no windows → `Err("no rio window")`.
  - `split_with_command_down_splits_down`: with the existing context-manager test helpers, `down = true` puts the new pane below the old one.
- [ ] **Step 2:** FAIL → **Step 3:** implement → **Step 4:** `cargo test -p rioterm` PASS.
- [ ] **Step 5:** Commit `feat(ipc): open splits next to the source pane`.

### Task 6: Real `rio cli split` / `rio cli ping`

**Files:**
- Modify: `frontends/rioterm/src/cli.rs` (add `Ping`), `frontends/rioterm/src/main.rs` (replace the Task 1 stub). If Task 1 Step 6 required `rio-cli.exe`, change that binary instead.

**Interfaces:**
- Consumes: `ipc::request` (Task 3), `Request`/`SplitRequest` (Task 2)
- Produces:
  - `rio cli split [--down] [--cwd DIR] [--target-pane ID] [--pipe NAME] -- <exe> <args…>`. `cmd[0]` is `exe` and the rest are `args`. `cwd` defaults to the current directory. `--target-pane` defaults to `RIO_PANE_ID`. On success it prints the new pane id as the first stdout line and exits 0; on error it writes to stderr and exits 1.
  - `rio cli ping` prints `ok`.
  - `fn resolve_pipe(flag: Option<String>, env: Option<String>) -> Result<String, String>`; `fn resolve_target(flag: Option<usize>, env: Option<String>) -> Option<usize>`

- [ ] **Step 1: Write failing tests:**
  - `cli_without_pipe_errors`: `resolve_pipe(None, None)` → `Err` containing `RIO_IPC unset`.
  - `cli_target_defaults_from_env`: `resolve_target(None, Some("5".into()))` → `Some(5)`; `resolve_target(Some(7), Some("5".into()))` → `Some(7)`.
- [ ] **Step 2:** FAIL → **Step 3:** implement → **Step 4:** `cargo test -p rioterm` PASS.
- [ ] **Step 5: Manual, argv as the child receives it.** Create `C:\Temp\rio ipc\args.ps1` containing `$args | ForEach-Object { "[$_]" } | Set-Content "$env:TEMP\rio-args.txt"`. In a Rio pane, run `rio cli split -- powershell -NoProfile -File "C:\Temp\rio ipc\args.ps1" "x y" 'q"z' 'dir\'`. Expected: a split opens next to this pane, the command prints its id, and `rio-args.txt` reads `[x y]`, `[q"z]`, `[dir\]` on three lines.
- [ ] **Step 6: Manual, two windows.** Open two Rio windows, A and B. In A, run `Start-Sleep 2; rio cli split -- powershell -NoLogo`, then click window B within the 2 s. Expected: the split opens in A, next to the calling pane. Then close a pane, and `rio cli split --target-pane <its id> -- cmd` → exit 1 with `source pane <id> is closed`.
- [ ] **Step 7:** Commit `feat(ipc): rio cli split/ping over the pipe`.

### Task 7: hcom preset, full lifecycle

**Files:**
- Create: `docs/rio-hcom.md` (the preset, usage, and the agy launch prompt)
- Modify: `docs/superpowers/plans/2026-11-27-agent-board-pilot.md` (append the e2e results)

Preset (if Task 1 showed only `rio-cli.exe` works, use that path):

```toml
[terminal.presets.rio]
open = "rio cli split --cwd {cwd} -- powershell -NoProfile -ExecutionPolicy Bypass -File {script}"
binary = "rio"
pane_id_env = "RIO_PANE_ID"
```

- [ ] **Step 1:** Add the preset and run `hcom config terminal rio`.
- [ ] **Step 2: One agent first.** In a Rio pane, run `hcom codex`. Expected: one new split next to that pane, `hcom list` shows `listening`, and Codex's `pwd` is the launch directory. Then `hcom kill <name>`. Expected: only that split disappears, the calling pane is still alive, and no `powershell` launch-script process is left (`Get-Process powershell` before and after). **Stop here if this fails.**
- [ ] **Step 3: All three.** `hcom claude`, `hcom codex`, `hcom agy --hcom-prompt "You're connected to hcom. Reply OK, then wait for messages."` → three splits, all `listening`, hooks bound.
- [ ] **Step 4:** Kill one agent by its hcom name. Expected: only its pane disappears and its launcher has exited. The other two still exchange a message: ask one to `hcom send` the other, then confirm the reply in `hcom events`.
- [ ] **Step 5:** Repeat pilot checks (a) mid-task delivery and (b) idle wake inside the visible panes. Use `hcom config claude_delivery inject` if Claude doesn't wake. Record everything.
- [ ] **Step 6:** Commit `docs: Rio as an hcom terminal`.

## Out of scope (v1)

- File claims between agents (pilot check d). That's a separate plan if wanted.
- Arranging the agent panes into `main-stack`/`grid` automatically. Each split opens next to its calling pane.
- `rio cli close` / `list`. Add `close` only if Task 7 shows panes don't close when their process exits.
- macOS and Linux (Unix-socket version).
