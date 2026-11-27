# hcom Pilot Results

Part A of `2026-11-27-agent-board.md`. Fill in each check as it runs.

## Installer review (done 2026-11-27)

- Version: **hcom v0.7.31**, released 2026-10-21, MIT licence.
- `hcom-installer.ps1` (627 lines) is a standard cargo-dist installer. It:
  - downloads `hcom-x86_64-pc-windows-msvc.zip` (8.1 MB) from `github.com/aannoo/hcom/releases/download/v0.7.31`;
  - unzips `hcom.exe` to `%USERPROFILE%\.local\bin`;
  - writes a receipt to `%LOCALAPPDATA%\hcom\hcom-receipt.json`;
  - adds `%USERPROFILE%\.local\bin` to the front of the user `Path` in the registry. Set `HCOM_NO_MODIFY_PATH=1` to skip this.
  - It does not download an updater for Windows, run anything else, or need admin rights.
  - It does **not** check the zip's checksum, although `hcom-x86_64-pc-windows-msvc.zip.sha256` is published next to it.
- Safer manual install, which checks the zip's checksum:
  ```powershell
  $v = "v0.7.31"; $base = "https://github.com/aannoo/hcom/releases/download/$v"
  $tmp = New-Item -ItemType Directory (Join-Path $env:TEMP "hcom-$v")
  Invoke-WebRequest "$base/hcom-x86_64-pc-windows-msvc.zip" -OutFile "$tmp\hcom.zip"
  Invoke-WebRequest "$base/hcom-x86_64-pc-windows-msvc.zip.sha256" -OutFile "$tmp\hcom.zip.sha256"
  (Get-FileHash "$tmp\hcom.zip" -Algorithm SHA256).Hash.ToLower()   # must match the first word of:
  Get-Content "$tmp\hcom.zip.sha256"
  Expand-Archive "$tmp\hcom.zip" "$tmp\x"; New-Item -Force -ItemType Directory "$HOME\.local\bin" | Out-Null
  Copy-Item "$tmp\x\hcom.exe" "$HOME\.local\bin\"; & "$HOME\.local\bin\hcom.exe" --version
  ```

## Setup findings (2026-11-27)

- Installed the checksum-verified zip. `hcom --version` prints `hcom 0.7.31`, and `hcom status` reports Claude ✓, Codex ✓, Antigravity `~` (partial).
- **hcom opens each agent in its own terminal.** `hcom claude|codex|agy` "opens new terminal", and auto-detection picked **Warp**, not Rio. There's no option to run an agent in the current pane.
- Claude and Codex hooks load only in sessions launched with `hcom <tool>`. Running `hcom start` inside an already-running agent gives manual delivery only, with no hooks.
- Antigravity needs persistent hooks: `hcom hooks add antigravity` writes to agy's global config and is undone with `hcom hooks remove antigravity`.
- hcom accepts custom terminal presets in `~/.hcom/config.toml` (`[terminal.presets.<name>]` with `open`, `close`, `binary`, `pane_id_env`). If Rio could open a pane from the command line, it could act as an hcom-managed terminal, the way WezTerm does.

## How the pilot ran (2026-11-27, unattended)

- Throwaway git repo in the session scratchpad (`hcom-pilot`, containing `calc.py` and `README.md`). Rio's code wasn't touched.
- `hcom claude --headless --tag pilot` → agent `pilot-neto` (Claude Code 2.1.326). It stopped at Claude's folder-trust prompt; I answered "yes" through `hcom term inject`.
- `hcom codex --headless --tag pilot` → agent `pilot-tori`. Ready in under a second.
- **Antigravity was not tested.** `hcom hooks add antigravity` was blocked by Claude Code's auto-mode safety check, and nobody was there to approve it.
- I sent messages from outside as `bigboss` (`hcom send -b`). Results come from `hcom events`. Both agents were stopped afterwards with `hcom kill`.
- Headless means no visible terminal. Behaviour inside a visible Rio pane may differ; see note (b).

## Checks

| # | Check | Result | Evidence |
|---|---|---|---|
| a | A message from Claude reaches Codex mid-task | **PASS** | Codex was running a search command (event 16, 12:39:39). Claude's message (event 15, 12:39:39) was delivered to Codex at 12:39:44, about 5 s later, mid-turn. Codex replied "I will add multiply…" 7 s after that, then did the extra work. All 8 tests passed. |
| b | A message to an idle agent wakes it | **PASS (headless)** | Idle Claude replied "PONG 6" about 3 s after the message. Idle Codex replied "PONG 8 tests" about 15 s after. **Caveat:** hcom logged `claude.mod_unavailable`: "messages stay queued until a prompt is typed in Claude" unless `hcom config claude_delivery inject` is set. In a visible pane, an idle Claude probably won't wake without that setting. |
| c | A message sent while the agent is closed arrives after restart | **PARTIAL** | hcom **rejects** messages to a stopped agent ("No active agent for @pilot-tori") instead of holding them. After `hcom r pilot-tori --go`, Codex kept its name and memory ("RESUMED multiply"). Also, after the resume Codex sent its old "PONG 8 tests" reply a second time (events 44 and 59), so a duplicate reply after a resume is possible. |
| d | Two agents avoid editing the same file at once | **FAIL** | Both were given edits to `calc.py` at the same moment, with no instruction to coordinate. Both edited `calc.py` in the same second (12:44:59), and `test_calc.py` within 14 s. `hcom events --collision` showed nothing, and no warning reached either agent. They exchanged no messages. The final file was fine (4 functions, 17/17 tests pass) only because both tools re-read the file before editing. hcom has no way for an agent to claim a file. |
| e | Runs on Windows without errors | **PASS** | 0 errors in `~/.hcom/.tmp/logs/hcom.log`. The 87 warnings are 86 `resolve.no_identity` (from my outside commands, harmless) plus 1 `claude.mod_unavailable` (see b). |
| f | Rio `startup-commands` puts each agent in a Rio pane | **NOT POSSIBLE as-is** | `hcom <tool>` always opens its own terminal window. Auto-detection picked Warp. It can't run inside the pane it was typed in. Running `hcom start` inside an agent that's already running gives no hooks for Claude or Codex. |

## Antigravity follow-up (2026-11-27, with approval)

- `hcom hooks add antigravity` wrote `~/.gemini/config/hooks.json`, and `hcom status` now shows Antigravity ✓. (agy CLI 1.5.18, Gemini 4 Carbon.)
- First launch (`pilot-lira`): agy stopped at its folder-trust prompt. After confirming, hcom still kept it marked `blocked: launch_blocked`. Its hooks never connected, and a message sat undelivered (`delivery.gate_blocked: not_idle`, 600+ retries).
- Clean relaunch (`pilot-sora`): showed as ready and listening, but still `hooks=false`. A direct message wasn't delivered within 20 s. The log repeated `delivery.gate_blocked: prompt_has_text`. hcom reads agy's grey placeholder hint ("Auto mode: edits & safe commands auto-approved…") as typed text, so it won't inject. Stopped with `hcom kill`.
- Cause of `hooks=false`: hcom's agy hooks register the session under `PreInvocation` (`hcom gemini-sessionstart`), so they only connect once agy takes its first turn. An agy that has never taken a turn never connects. This is how hcom's agy setup works, not a bug.
- **Fix test 3 (`pilot-nuve`): launch with `--hcom-prompt`.** `hcom agy --headless --hcom-prompt "You are connected to hcom. Reply OK briefly, then wait for messages."` → agy answered "OK" and the hooks connected (`hooks=true`, session registered).
  - Idle wake: **still FAIL.** Once agy was idle again, messages queued behind `prompt_has_text`.
  - Nudge: `hcom term inject pilot-nuve "check your hcom messages" --enter` started a turn, and the `PreInvocation` hook delivered both queued messages (`deliver:bigboss`).
  - Mid-task: **PASS.** A message sent while agy was editing files was delivered after its next `run_command`. agy's reply contained the marker words from both messages ("…Ran 20 tests total (all OK). MIDTASK BANANA").
  - agy's own safety check asked before running `hcom send @bigboss`. I approved once (not saved). In normal use, allow `hcom send` in agy's settings, or approve each time.
- **Result for agy: PARTIAL.** It works mid-task once connected, given a launch prompt. It does **not** wake from idle on its own (hcom bug: agy's grey hint read as typed text). Workarounds: nudge with `hcom term inject`, or tell agy to run `hcom listen` when idle. Report the grey-hint bug to hcom.

## Gate decision

**Recommendation: use hcom for messaging. Build only the parts it lacks in Rio. Don't build our own message board.**

- Messaging works on Windows: mid-task delivery in about 5 s, idle wake-up, no errors, agents keep their identity and memory across restarts. Our Part B board would rebuild exactly this.
- Gaps the pilot found, and what fills each:
  1. **No Rio pane integration (f).** Add a small Rio command that opens a pane running a given command, plus an hcom terminal preset (`[terminal.presets.rio]` with `open`/`close`/`pane_id_env`) so `hcom claude` opens inside Rio, the way WezTerm works with hcom today. This is Rio work, not a message board.
  2. **No file claims (d).** If this matters, add a small claim step (Part B Task 3: SQLite transaction, grant ids, expiry) on top of hcom, or have agents announce edits with `hcom send`. Optional. In this pilot, simultaneous edits did no damage.
  3. **Messages to stopped agents are rejected (c).** Accept for now: the sender sees the error and can retry after `hcom r`.
  4. **Idle Claude in a visible pane (b).** Set `hcom config claude_delivery inject` and check again inside Rio.
- **Antigravity works partly** (see the follow-up above). Always launch it with `--hcom-prompt`. Mid-task delivery works, but idle wake-up doesn't until hcom fixes the grey-hint misread. Workarounds: nudge with `hcom term inject`, or have agy run `hcom listen` when idle. A home-made agy hook wouldn't help, because it would have the same idle limit.
- Still to test with you present: everything inside visible Rio panes, not headless.

- [x] hcom is enough for messaging. Next: a short plan for (1) Rio as an hcom terminal and, optionally, (2) file claims.
- [ ] Build the board (Part B). Not recommended unless the visible-pane tests fail.

## Task 0 of the Rio-panes plan: agents in separate Rio windows (2026-11-27)

Rio fast build (`target\fast\rio.exe`), launching `hcom codex` (one agent) into the pilot repo.

| Check | Result |
|---|---|
| (i) A new Rio window opens running the agent | **PASS** (window title `◉ t0-<name> - hcom-pilot`) |
| (ii) Agent's working directory is the launch dir | **PASS** (Codex replied with the `hcom-pilot` path) |
| (iii) `hcom list` shows it `listening` | **PASS** (`hooks=false` until its first turn, as in the pilot) |
| (iv) `hcom kill` closes that window | **PASS** (within ~2 s) |
| (v) The calling terminal stays alive | **PASS** |
| (vi) No launcher left running | **PASS** (no `hcom pty` / launch-script processes left) |

Problems found and fixed along the way:
1. **Our startup panes ran in `rio -e` windows.** With `startup-layout = "main-stack"` and `startup-commands = ["claude","codex","agy"]` in the user's config, every `rio -e` window was split three ways, and "claude" was typed into the agent's prompt, which blocked it. Fixed: `Overrides::has_command()` (`frontends/rioterm/src/cli.rs`), and startup layout/commands are skipped when Rio is launched with `-e` (`application.rs`). Test: `cli::tests::command_flag_skips_startup_panes`.
2. **`hcom <tool>` hung until the agent window closed (143 s).** hcom waits for its open command's output pipe to close. Windows hands every inheritable handle down to child processes, so `rio.exe` kept hcom's pipe open. Neither `cmd /c start` nor `>NUL` helped. Fixed with a wrapper that uses PowerShell `Start-Process`, which passes no handles. hcom then returns in about 3 s.
3. hcom parses the open command shell-style and **strips quotes**, so the launch has to live in a wrapper script, not inline.

Working preset (wrapper currently in the session scratchpad; move it somewhere permanent before relying on it):
```
hcom config terminal "powershell -NoProfile -ExecutionPolicy Bypass -File <path>\rio-open.ps1 {script}"
```
`rio-open.ps1`: `param($Script) Start-Process -FilePath <rio.exe> -ArgumentList @('-e','powershell','-NoProfile','-ExecutionPolicy','Bypass','-File',"`"$Script`"")`

Meaning for the panes plan: Task 1's stub must not start a child that inherits hcom's handles either (use `Start-Process`-style spawning, i.e. `bInheritHandles = FALSE`). The real `rio cli split` only talks to the already-running Rio over the pipe and exits, so the problem doesn't arise there.

## Task 1 of the Rio-panes plan: stub `rio cli split` (2026-11-27)

- Preset `riostub` (list form, one entry per argument; hcom warns that the string form mangles backslashes on Windows): `open = ['…\rio.exe','cli','split','--cwd','{cwd}','--','powershell',…,'-File','{script}']`, plus a `close` command that writes `{pane_id}` to a file.
- `hcom codex` returned in 4 s and the agent started. On `hcom kill`, hcom reported "closed riostub pane 4242" and the file contained exactly `4242`.
- **Gate:** hcom reads stdout from the GUI-subsystem `rio.exe` correctly, so **no separate `rio-cli.exe` is needed**.
- The stub clears the inherit flag on its std handles before spawning, so the new window doesn't keep hcom's pipe open.

## Task 7 of the Rio-panes plan: agents as splits, end to end (2026-11-27)

Preset `rio` (see `docs/rio-hcom.md`), run against a fresh `target\fast\rio.exe` window whose first pane is PowerShell in the pilot repo.

- **`rio cli`:** `ping` → `ok`, exit code 0. `split` returned the new pane id; the child received `x y`, `dir\` and `plain` exactly, and its own `RIO_PANE_ID`. A closed source pane returned `source pane 9999 is closed`, exit code 1.
- **One agent:** `hcom codex` returned in 2 s; the agent was `listening` in the launch directory, in a split. `hcom kill` → the launcher PowerShell exited (process count back to the starting value), Rio stayed up, and no Codex process was left.
- **All three, first try:** Claude and Codex were ready, but agy was `launch_blocked`. Each agent had split the same first pane, leaving agy 11 columns wide, too narrow for hcom to read its prompt. **Fix:** a new split goes to the largest pane of the source tab, along its longer side (`ipc::choose_split`).
- **All three, after the fix:** all three `listening`, each 42×11 in a 2×2 grid with the shell (small test window).
- **Kill one:** killing Codex closed its pane, and Claude's pane grew back from 42 to 56 columns. Claude → agy `ping`; agy needed the known idle nudge (`hcom term inject … --enter`), then replied `pong`. Claude woke from idle by itself and confirmed the round trip.
- **Not rechecked here:** mid-task delivery (pilot check a). It's unchanged from the pilot, because delivery doesn't depend on the terminal.

## TEAM.md board (hcom `notes`), 2026-11-27

Claude (haru) and Codex (lube) were given overlapping tasks on `calc.py` at the same moment, without mentioning the board. In order:

1. At 13 s, Claude claimed `calc.py` and `test_calc.py` under `## Now`.
2. At 30 s, Codex added its own line: README now, `calc.py` "after haru releases it". It also messaged Claude asking to be told when `calc.py` was free.
3. At 39 s, Claude finished. It removed its line, left a handoff note under `## Notes`, and messaged "calc.py released".
4. Codex then did its `calc.py` part and cleared its line at 75 s.

Both changes landed: type checks plus docstrings in all six functions and a README section. All 24 tests pass. This needed the `Edit(**/TEAM.md)` allow rule in Claude Code's settings. agy wasn't part of this run.

### Three-way run with agy

Claude (muse), Codex (bono) and agy (suki) each got a `calc.py` task at the same moment: `sqrt`, `average` and type hints on every function.

1. At 14 s, Claude claimed `calc.py`.
2. At 18 s, Codex listed the same files, but messaged Claude "please let me know when your sqrt edits are finished" and waited.
3. At 45 s, Claude finished and replied "both files are free".
4. Codex re-claimed the files at 62 s and released them at 80 s.
5. agy read the files, checked `hcom list` and its events twice, then made its first edit after both others had released `calc.py`. It claimed the file at 128 s and released it with a note at 190 s.
6. No idle nudges were needed: agy was active the whole time.

Result: `sqrt`, `average`, and type hints on all 9 functions. 35 tests pass and nothing was overwritten.
