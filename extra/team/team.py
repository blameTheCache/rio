"""team: one prompt to every hcom agent, and a live board.

    team up            start Claude, Codex and Antigravity here, as splits
                       of this Rio window (run it in the project folder)
    team <prompt...>   send the prompt to all agents as bigboss, then nudge
                       idle Antigravity agents (they don't wake for mail)
    team board         live view: agents with their model, TEAM.md, messages

See docs/rio-hcom.md. Needs only Python and hcom on PATH.
"""

import json
import os
import re
import shutil
import subprocess
import sys
import time

SENDER = "bigboss"  # hcom's name for the human; agents can reply to it
NUDGE = "You have a new hcom message. Read it and act on it."
TAIL_BYTES = 256 * 1024
MODEL_RE = re.compile(r'"model"\s*:\s*"([^"]+)"')
ICONS = {"active": "▶", "listening": "◉", "blocked": "■", "inactive": "○"}


AGY_PROMPT = "You're connected to hcom. Reply OK, then wait for messages."


def up_commands():
    """The hcom launches for `team up`. agy needs a first prompt for its
    hooks to register. Codex and agy run without approval prompts (the
    user's choice): agy otherwise stops on every `hcom send`, because its
    `command(hcom send)` allow rule isn't honoured. Only these sessions."""
    return [
        ["hcom", "claude"],
        # --go: with extra flags hcom only previews the launch otherwise
        ["hcom", "codex", "--go", "--dangerously-bypass-approvals-and-sandbox"],
        ["hcom", "agy", "--go", "--dangerously-skip-permissions", "--hcom-prompt", AGY_PROMPT],
    ]


def up_problem(env):
    """Why `team up` can't run here, or None."""
    if not env.get("RIO_IPC"):
        return "run `team up` inside a Rio pane (RIO_IPC is not set)"
    return None


def latest_model(text):
    """The last `"model": "<id>"` in transcript text, or None."""
    found = MODEL_RE.findall(text)
    return found[-1] if found else None


def model_for(transcript_path):
    """The model an agent's transcript last recorded (reads only the tail)."""
    if not transcript_path:
        return None
    try:
        with open(transcript_path, "rb") as f:
            f.seek(0, os.SEEK_END)
            f.seek(max(0, f.tell() - TAIL_BYTES))
            return latest_model(f.read().decode("utf-8", "replace"))
    except OSError:
        return None


def agents_to_nudge(agents):
    """Antigravity agents sitting idle with unread mail."""
    return [
        a["name"]
        for a in agents
        if a.get("tool") == "antigravity"
        and a.get("status") in ("listening", "blocked")
        and (a.get("unread_count") or 0) > 0
    ]


def messages_from_events(lines, count):
    """The last `count` messages from `hcom events` lines, as (HH:MM, from, text)."""
    out = []
    for line in lines:
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") != "message":
            continue
        data = event.get("data") or {}
        if str(data.get("from", "")).startswith("[hcom-"):
            continue  # launcher notices, not something an agent said
        ts = event.get("ts", "")
        out.append((ts[11:16], data.get("from", "?"), data.get("text", "")))
    return out[-count:] if count else []


def board_folder(given, cwd, agents):
    """Where to read TEAM.md: --dir, else cwd if it has one, else the folder
    most agents run in (a new Rio pane starts in the home folder)."""
    if given:
        return given
    if os.path.exists(os.path.join(cwd, "TEAM.md")):
        return cwd
    folders = [a.get("directory") for a in agents if a.get("directory")]
    return max(set(folders), key=folders.count) if folders else cwd


def _fit(text, width):
    text = " ".join(text.split()) if "\n" in text else text
    return text if len(text) <= width else text[: max(0, width - 1)] + "…"


def render_board(agents, team_md, messages, width, height=None):
    """The board as text, every line at most `width` columns. With `height`,
    the oldest messages are dropped so the newest stay on screen."""
    rule = "─" * width
    lines = [_fit("AGENTS", width)]
    if not agents:
        lines.append("  no agents running")
    for a in agents:
        unread = a.get("unread_count") or 0
        row = "  {} {:<8} {:<12} {:<26} {}{}".format(
            ICONS.get(a.get("status"), "◦"),
            a.get("name", "?"),
            a.get("tool", "?"),
            a.get("model") or "model ?",
            a.get("status", "?"),
            f"  {unread} unread" if unread else "",
        )
        lines.append(row.rstrip())
    lines += [rule, "TEAM.md"]
    if team_md is None:
        lines.append("  no TEAM.md in this folder")
    else:
        lines += ["  " + l for l in team_md.splitlines() if l.strip()] or ["  (empty)"]
    lines += [rule, "MESSAGES"]
    if height is not None:
        messages = messages[-max(0, height - len(lines)):] if height > len(lines) else []
    if not messages:
        lines.append("  no messages yet")
    for hhmm, sender, text in messages:
        lines.append(f"  {hhmm} {sender}: {' '.join(text.split())}")
    if height is not None:
        lines = lines[:height]
    return "\n".join(_fit(l, width) for l in lines)


# --- talking to hcom -------------------------------------------------------


def _hcom(*args):
    return subprocess.run(
        ["hcom", *args], capture_output=True, text=True, encoding="utf-8", errors="replace"
    )


def list_agents():
    try:
        agents = json.loads(_hcom("list", "--json").stdout or "[]")
    except ValueError:
        return []
    for a in agents:
        a["model"] = model_for(a.get("transcript_path"))
    return agents


def send_all(prompt):
    result = _hcom("send", "--from", SENDER, "--", prompt)
    print((result.stdout + result.stderr).strip())
    if result.returncode != 0:
        return result.returncode
    nudged = set()
    for _ in range(10):  # give hooks a moment to deliver, then nudge
        time.sleep(1)
        for name in agents_to_nudge(list_agents()):
            if name not in nudged:
                _hcom("term", "inject", name, NUDGE, "--enter")
                nudged.add(name)
                print(f"nudged {name}")
    return 0


def up():
    problem = up_problem(os.environ)
    if problem:
        print(f"team: {problem}", file=sys.stderr)
        return 1
    failed = 0
    for cmd in up_commands():
        print(f"starting {cmd[1]}...", flush=True)
        result = subprocess.run(
            cmd,
            stdin=subprocess.DEVNULL,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
        )
        lines = (result.stdout + result.stderr).splitlines()
        keep = [l for l in lines if l.startswith(("Names:", "Launch ready", "Error"))]
        print("  " + "\n  ".join(keep or lines[-2:]))
        failed += result.returncode != 0
    return 1 if failed else 0


def board(given_dir, interval):
    try:
        while True:
            agents = list_agents()
            folder = board_folder(given_dir, os.getcwd(), agents)
            path = os.path.join(folder, "TEAM.md")
            try:
                with open(path, encoding="utf-8", errors="replace") as f:
                    team_md = f.read()
            except OSError:
                team_md = None
            events = _hcom("events", "--last", "200", "--type", "message").stdout.splitlines()
            cols, rows = shutil.get_terminal_size((100, 40))
            messages = messages_from_events(events, 30)
            text = render_board(agents, team_md, messages, cols - 1, height=rows - 1)
            sys.stdout.write("\x1b[H\x1b[2J" + text + "\n")
            sys.stdout.flush()
            time.sleep(interval)
    except KeyboardInterrupt:
        return 0


def main(argv):
    if not argv or argv[0] in ("-h", "--help"):
        print(__doc__.strip())
        return 0 if argv else 2
    if argv == ["up"]:
        return up()
    if argv[0] == "board":
        given = argv[argv.index("--dir") + 1] if "--dir" in argv[:-1] else None
        return board(given, 2.0)
    return send_all(" ".join(argv))


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main(sys.argv[1:]))
