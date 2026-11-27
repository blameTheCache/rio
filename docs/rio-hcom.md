# Rio as an hcom terminal (Windows)

[hcom](https://github.com/aannoo/hcom) launches coding agents (Claude Code,
Codex, Antigravity) that can message each other. With this preset, every
agent opens as a split in the Rio window you launched it from.

## How it works

- Every Rio pane gets two environment variables: `RIO_IPC` (the pipe of
  its Rio, `\\.\pipe\rio-ipc-<pid>`) and `RIO_PANE_ID` (that pane's id).
- `rio cli split -- <command…>` asks that Rio to open a split running the
  command and prints the new pane id. The split goes in the window and tab
  of the pane that asked, in that tab's largest pane, along its longer
  side, so several agents form a grid. `--down` forces a split downwards.
  An error like `source pane 7 is closed` means the asking pane is gone.
- `rio cli ping` prints `ok` if a Rio is listening.
- A pane closes when its process exits, so `hcom kill <name>` closes the
  agent's split.
- The pipe accepts only the current user, local clients only.

## Setup

Add to `~/.hcom/config.toml` (the list form keeps backslashes intact),
using the path of your Rio build:

```toml
[terminal.presets.rio]
open = ['C:\path\to\rio.exe', 'cli', 'split', '--cwd', '{cwd}', '--', 'powershell', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', '{script}']
binary = "rio"
pane_id_env = "RIO_PANE_ID"
```

Then `hcom config terminal rio`. Undo with `hcom config terminal default`.

## Use

From a pane in that Rio:

```powershell
hcom claude
hcom codex
hcom agy --hcom-prompt "You're connected to hcom. Reply OK, then wait for messages."
```

Antigravity needs `--hcom-prompt` (its hooks register on the first
prompt), and it doesn't wake by itself for a message while idle. Nudge it:
`hcom term inject <name> "You have a new hcom message. Read it and reply." --enter`.

## Team board (TEAM.md)

hcom's `notes` setting is added to every agent's startup context. It tells
the agents to share a `TEAM.md` in the project root:

- `## Now`: one line per agent, `- <name>: <task> - files: <paths>`, removed when done
- `## Notes`: decisions, broken things and handoffs, signed with the agent's name

The rules: read it before starting a task; if another agent already lists
a file, don't list or edit it yourself, message that agent and wait for
their release; never commit the file. View or
change the text with `hcom config notes`.

This is a convention, not a lock: an agent that skips it can still
overwrite another's work. Claude Code may ask permission before writing
`TEAM.md`; allow it, or Claude can't post to the board.

## One prompt for everyone, and a board (`team`)

`extra/team/team.py`, with `team.cmd` to run it, needs only Python and hcom.
Put a copy of `team.cmd` (pointing at `team.py`) on PATH, e.g. in
`~/.local/bin`.

- `team up`, run in a Rio pane in the project folder, starts Claude, Codex
  and Antigravity (with its `--hcom-prompt`) as splits of that window.
  Codex and agy start with `--dangerously-bypass-approvals-and-sandbox`
  and `--dangerously-skip-permissions`, so they never stop to ask before
  running a command. They can run anything without asking; use it in git
  projects. Launched any other way, they still ask.
  Rio's `startup-layout`/`startup-commands` should then stay empty: agents
  typed in by Rio at startup aren't connected to hcom.
- `team <prompt>` sends the prompt to every agent as `bigboss` (hcom's
  name for you, so the agents can reply), then nudges any idle Antigravity
  agent that has the message unread.
- `team board` is a live view, refreshed every 2 s, showing:
  - each agent with its tool, **model** (read from its session
    transcript) and status;
  - `TEAM.md`;
  - the latest messages.

  It reads `TEAM.md` from `--dir`, else the current folder, else the folder
  the agents run in. Give it a decent-size pane or its own window:
  `rio -e cmd /c team board`.
- hcom's own dashboard (`hcom`, no arguments) also works in Rio, given
  room. It shows messages and status and can message, launch and kill
  agents. It doesn't show `TEAM.md` or models.

## Gotchas

- `rio.exe` is a windowed program, so PowerShell doesn't wait for it or
  show its output when you type `rio cli …` by hand. Pipe it:
  `rio cli ping | Out-String`. hcom reads the output itself and is fine.
- From Git Bash, `\\.\pipe\…` arguments get rewritten; pass `--pipe` from
  PowerShell or rely on `RIO_IPC`.
- A small window still makes small panes. hcom marks an agent
  `launch_blocked` if its pane is too narrow to read its prompt.
