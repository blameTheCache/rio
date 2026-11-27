import os
import tempfile
import unittest

import team


class LatestModel(unittest.TestCase):
    def test_takes_the_last_model_named(self):
        text = '{"model":"gpt-6.2-astra"}\n{"x":1,"model": "gpt-6.2-sol"}\n'
        self.assertEqual(team.latest_model(text), "gpt-6.2-sol")

    def test_ignores_model_objects_and_missing(self):
        self.assertIsNone(team.latest_model('{"model":{"description":"x"}}'))
        self.assertIsNone(team.latest_model(""))

    def test_reads_only_the_tail_of_a_transcript(self):
        with tempfile.NamedTemporaryFile("w", suffix=".jsonl", delete=False) as f:
            f.write('{"model":"old"}\n' + "x" * 300_000 + '\n{"model":"claude-opus-5-5"}\n')
        try:
            self.assertEqual(team.model_for(f.name), "claude-opus-5-5")
        finally:
            os.unlink(f.name)
        self.assertIsNone(team.model_for(None))
        self.assertIsNone(team.model_for("C:/no/such/file.jsonl"))


class Up(unittest.TestCase):
    def test_starts_claude_codex_and_agy_with_its_prompt(self):
        cmds = team.up_commands()
        self.assertEqual([c[:2] for c in cmds], [["hcom", "claude"], ["hcom", "codex"], ["hcom", "agy"]])
        agy = cmds[2]
        self.assertIn("wait for messages", agy[agy.index("--hcom-prompt") + 1])

    def test_codex_and_agy_run_without_approval_prompts(self):
        claude, codex, agy = team.up_commands()
        self.assertEqual(claude, ["hcom", "claude"])
        self.assertIn("--dangerously-bypass-approvals-and-sandbox", codex)
        self.assertIn("--dangerously-skip-permissions", agy)
        # hcom only previews a launch with extra flags unless told --go
        self.assertEqual(codex[2], "--go")
        self.assertEqual(agy[2], "--go")

    def test_refuses_outside_a_rio_pane(self):
        self.assertIn("Rio", team.up_problem({}))
        self.assertIsNone(team.up_problem({"RIO_IPC": r"\\.\pipe\rio-ipc-1"}))


class Nudge(unittest.TestCase):
    def test_only_idle_antigravity_agents_with_unread_mail(self):
        agents = [
            {"name": "mimi", "tool": "antigravity", "status": "listening", "unread_count": 1},
            {"name": "vera", "tool": "antigravity", "status": "blocked", "unread_count": 2},
            {"name": "busy", "tool": "antigravity", "status": "active", "unread_count": 1},
            {"name": "read", "tool": "antigravity", "status": "listening", "unread_count": 0},
            {"name": "lulu", "tool": "claude", "status": "listening", "unread_count": 1},
        ]
        self.assertEqual(team.agents_to_nudge(agents), ["mimi", "vera"])


class Messages(unittest.TestCase):
    def test_keeps_the_last_messages_in_order(self):
        lines = [
            '{"data":{"from":"bigboss","text":"roll call"},"ts":"2026-11-27T15:26:00","type":"message"}',
            '{"data":{"status":"listening"},"ts":"2026-11-27T15:26:01","type":"status"}',
            'not json',
            '{"data":{"from":"gino","text":"I am gino"},"ts":"2026-11-27T15:26:30","type":"message"}',
            '{"data":{"from":"mimi","text":"mimi - Antigravity"},"ts":"2026-11-27T15:27:06","type":"message"}',
        ]
        self.assertEqual(
            team.messages_from_events(lines, 2),
            [("15:26", "gino", "I am gino"), ("15:27", "mimi", "mimi - Antigravity")],
        )


class Folder(unittest.TestCase):
    def test_prefers_dir_then_cwd_with_team_md_then_agents_folder(self):
        with tempfile.TemporaryDirectory() as here, tempfile.TemporaryDirectory() as proj:
            agents = [{"directory": proj}, {"directory": proj}, {"directory": here}]
            self.assertEqual(team.board_folder("X:/given", here, agents), "X:/given")
            # cwd has no TEAM.md: the folder most agents run in
            self.assertEqual(team.board_folder(None, here, agents), proj)
            open(os.path.join(here, "TEAM.md"), "w").close()
            self.assertEqual(team.board_folder(None, here, agents), here)
            self.assertEqual(team.board_folder(None, proj, []), proj)


class LauncherNoise(unittest.TestCase):
    def test_launcher_notices_are_not_messages(self):
        lines = [
            '{"data":{"from":"[hcom-launcher]","text":"ready"},"ts":"2026-11-27T15:32:00","type":"message"}',
            '{"data":{"from":"lime","text":"hi"},"ts":"2026-11-27T15:33:00","type":"message"}',
        ]
        self.assertEqual(team.messages_from_events(lines, 5), [("15:33", "lime", "hi")])


class Board(unittest.TestCase):
    def test_shows_agents_with_models_board_and_messages(self):
        agents = [
            {"name": "lulu", "tool": "claude", "status": "listening", "unread_count": 0,
             "model": "claude-opus-5-5"},
            {"name": "mimi", "tool": "antigravity", "status": "active", "unread_count": 2,
             "model": None},
        ]
        out = team.render_board(agents, "## Now\n- lulu: sqrt - files: calc.py\n", [("15:27", "lulu", "done")], 80)
        self.assertIn("lulu", out)
        self.assertIn("claude-opus-5-5", out)
        self.assertIn("model ?", out)
        self.assertIn("2 unread", out)
        self.assertIn("- lulu: sqrt - files: calc.py", out)
        self.assertIn("15:27 lulu: done", out)
        self.assertTrue(all(len(line) <= 80 for line in out.splitlines()))

    def test_short_window_drops_oldest_messages_not_newest(self):
        msgs = [("15:0%d" % i, "a", "msg %d" % i) for i in range(10)]
        out = team.render_board([], "## Now\n", msgs, 60, height=12)
        lines = out.splitlines()
        self.assertLessEqual(len(lines), 12)
        self.assertIn("msg 9", lines[-1])
        self.assertNotIn("msg 0", out)

    def test_says_when_nothing_is_there(self):
        out = team.render_board([], None, [], 60)
        self.assertIn("no agents running", out)
        self.assertIn("no TEAM.md", out)
        self.assertIn("no messages yet", out)


if __name__ == "__main__":
    unittest.main()
