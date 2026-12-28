"""Tests for session_tokens.py: each rule, on small made-up sessions."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import session_tokens as st  # noqa: E402


class Session:
    """Builds a session file entry by entry, with a clock."""

    def __init__(self, name="s"):
        self.name, self.lines, self.n, self.clock = name, [], 0, 1_000_000

    def put(self, **entry):
        self.n += 1
        stamp = st.datetime.fromtimestamp(self.clock, st.datetime.now().astimezone().tzinfo)
        self.lines.append({"uuid": f"{self.name}{self.n}", "timestamp": stamp.isoformat(), **entry})
        return self

    def wait(self, seconds):
        self.clock += seconds
        return self

    def say(self, text="hello"):
        return self.put(type="user", message={"content": text})

    def ask(self, fresh=0, write=0, read=0, out=0, calls=(), long=False, model="m", ident=None):
        ident = ident or f"{self.name}-r{self.n}"
        usage = {
            "input_tokens": fresh,
            "cache_creation_input_tokens": write,
            "cache_read_input_tokens": read,
            "output_tokens": out,
            "cache_creation": {"ephemeral_1h_input_tokens": write if long else 0},
        }
        # One entry per block, each repeating the usage, as Claude Code writes it.
        for block in calls or ({"type": "text", "text": "ok"},):
            self.put(type="assistant", message={"id": ident, "model": model, "usage": usage, "content": [block]})
        return self

    def tool(self, name, given, result, error=False, fresh=10):
        call = f"{self.name}-t{self.n}"
        self.ask(fresh=fresh, calls=[{"type": "tool_use", "id": call, "name": name, "input": given}])
        block = {"type": "tool_result", "tool_use_id": call, "content": result, "is_error": error}
        return self.put(type="user", message={"content": [block]})

    def bash(self, command, result="", error=False, fresh=10):
        return self.tool("Bash", {"command": command}, result, error, fresh)

    def text(self):
        return "\n".join(json.dumps(line) for line in self.lines)


def collect(files):
    with tempfile.TemporaryDirectory() as root:
        for name, text in files.items():
            path = Path(root, name)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        return st.collect(Path(root))


def one(session):
    sessions, seen = collect({"p/a.jsonl": session.text()})
    return sessions[0], seen


class Commands(unittest.TestCase):
    def test_a_filter_is_not_part_of_the_program(self):
        self.assertEqual(
            st.runs("cd /x && RUST_LOG=1 cargo test 2>&1 | grep 'a|b' | tail -5"),
            [("cargo test", "grep 'a|b' | tail -5")],
        )

    def test_quotes_hide_separators(self):
        self.assertEqual(st.runs("git commit -m 'a; b && c'"), [("git commit -m 'a; b && c'", "")])

    def test_looking_at_files_is_not_a_run(self):
        self.assertEqual(st.runs("cat a | head; Get-Content b; git status -sb; ls"), [])

    def test_what_changes_files(self):
        for command in ("sed -i s/a/b/ f", "perl -pi -e x f", "rm -f f", "git checkout x", "cargo fmt"):
            self.assertEqual(st.runs(command), [st.EDITED], command)
        self.assertEqual(st.runs("sed -n 1,5p n-api.md"), [])

    def test_a_heredoc_is_a_script(self):
        self.assertEqual(st.runs("python3 - <<'EOF'\ncargo test\nEOF"), [st.SCRIPT])


class Again(unittest.TestCase):
    def test_another_filter_is_running_again_to_see_more(self):
        t, _ = one(Session().bash("make | tail -5").bash("make | grep x").ask(fresh=1))
        self.assertEqual((t.commands, t.again_least, t.again_most), (2, 1, 1))

    def test_the_same_filter_is_not(self):
        t, _ = one(Session().bash("make | tail -5").bash("make | tail -5").ask(fresh=1))
        self.assertEqual(t.again_most, 0)

    def test_after_an_edit_it_is_a_new_run(self):
        s = Session().bash("make | tail").tool("Edit", {"file_path": "f"}, "ok").bash("make | grep x")
        self.assertEqual(one(s.ask(fresh=1))[0].again_most, 0)

    def test_a_script_may_have_edited(self):
        s = Session().bash("make | tail").bash("python3 - <<E\nx\nE").bash("make | grep x")
        t, _ = one(s.ask(fresh=1))
        self.assertEqual((t.again_least, t.again_most), (0, 1))

    def test_the_same_command_after_a_cut_failure(self):
        cut = "Exit code 1\nx ... [4,200 characters truncated] ... y"
        t, _ = one(Session().bash("make", cut, error=True).bash("make").ask(fresh=1))
        self.assertEqual((t.cut, t.again_least), (1, 1))


class Carried(unittest.TestCase):
    def test_a_result_counts_once_for_every_request_after_it(self):
        t, _ = one(Session().bash("make", "x" * 3_000).ask(fresh=9).ask(fresh=9))
        self.assertEqual(t.requests, 3)
        self.assertEqual((t.command_carried, t.command_excess), (6_000, 2_000))

    def test_a_request_written_as_two_entries_counts_once(self):
        blocks = [{"type": "text", "text": "a"}, {"type": "text", "text": "b"}]
        t, _ = one(Session().ask(fresh=7, calls=blocks))
        self.assertEqual((t.requests, t.sent), (1, 7))

    def test_compacting_drops_results(self):
        s = Session().bash("make", "x" * 100)
        s.put(type="system", subtype="compact_boundary", compactMetadata={})
        self.assertEqual(one(s.ask(fresh=9))[0].command_carried, 0)

    def test_compacting_keeps_what_it_says_it_kept(self):
        s = Session().bash("make", "x" * 100)
        kept = {"preservedMessages": {"allUuids": [s.lines[-1]["uuid"]]}}
        s.put(type="system", subtype="compact_boundary", compactMetadata=kept)
        self.assertEqual(one(s.ask(fresh=9))[0].command_carried, 100)

    def test_reading_saved_output_is_command_output(self):
        s = Session().tool("Read", {"file_path": "C:\\u\\tool-results\\a.txt"}, "x" * 50)
        s.tool("Read", {"file_path": "/src/main.rs"}, "y" * 70)
        t, _ = one(s.ask(fresh=1))
        self.assertEqual((t.command_size, t.other_size), (50, 70))

    def test_subagents_count_with_their_session(self):
        main, agent = Session("m").ask(fresh=5), Session("a").ask(fresh=6)
        files = {"p/a.jsonl": main.text(), "p/a/subagents/agent-1.jsonl": agent.text()}
        sessions, _ = collect(files)
        self.assertEqual([s.sent for s in sessions], [11])

    def test_a_forked_session_counts_what_it_repeats_once(self):
        s = Session().bash("make", "x" * 100).ask(fresh=9)
        sessions, _ = collect({"p/a.jsonl": s.text(), "p/b.jsonl": s.text()})
        self.assertEqual(sum(t.requests for t in sessions), 2)
        self.assertEqual(sum(t.commands for t in sessions), 1)
        self.assertEqual(sum(t.command_carried for t in sessions), 100)

    def test_characters_per_token_are_measured(self):
        _, seen = one(Session().bash("make", "x" * 6_000, fresh=100).ask(fresh=2_100))
        self.assertEqual(seen.ratios, [3.0])


class Cold(unittest.TestCase):
    def session(self, wait, long=False, **last):
        s = Session().say().ask(write=1_000, long=long).wait(wait).say()
        return one(s.ask(**(last or {"write": 1_100})))[0]

    def test_waiting_past_the_cache_life(self):
        t = self.session(400)
        self.assertEqual((t.cold_message, t.cold_tokens), (1, 1_000))
        self.assertAlmostEqual(t.cold_extra, 1_000 * (1.25 - 0.1))

    def test_an_hour_cache_outlives_the_same_wait(self):
        self.assertEqual(self.session(400, long=True).cold_message, 0)
        self.assertEqual(self.session(4_000, long=True).cold_message, 1)

    def test_a_warm_request_is_not_cold(self):
        self.assertEqual(self.session(400, read=1_000, write=100).cold_message, 0)

    def test_a_large_paste_is_not_cold(self):
        self.assertEqual(self.session(400, read=1_000, write=9_000).cold_message, 0)

    def test_a_long_command(self):
        s = Session().ask(write=1_000)
        s.bash("make").wait(400).ask(write=1_100)
        s.lines[1]["message"]["usage"]["cache_creation_input_tokens"] = 1_000
        self.assertEqual(one(s)[0].cold_tool, 1)

    def test_a_cached_token_costs_less_on_newer_models(self):
        self.assertEqual(st.read_price("claude-opus-5-6"), 0.05)
        self.assertEqual(st.read_price("claude-fable-5-1-20260901"), 0.025)
        self.assertEqual(st.read_price("claude-opus-4-5"), 0.1)


class Report(unittest.TestCase):
    def test_it_prints_nothing_from_the_session(self):
        s = Session().say("SECRETtext")
        for i in range(6):
            s.bash(f"SECRETcommand{i}", "SECRETresult")
            s.tool("mcp__SECRETserver__x", {"SECRETkey": "SECRETvalue"}, "SECRET")
        text = st.report(*collect({"SECRETproject/SECRETname.jsonl": s.text()}))
        self.assertIn("1 sessions", text)
        self.assertNotIn("SECRET", text)
        self.assertTrue(text.isascii())  # any Windows console can print it

    def test_what_it_cannot_read_is_said(self):
        s = Session()
        for _ in range(6):
            s.ask(fresh=5)
        text = st.report(*collect({"p/a.jsonl": s.text() + '\n{"broken\n[1]\n'}))
        self.assertIn("Not understood: 2 lines", text)

    def test_no_sessions(self):
        self.assertIn("No session", st.report(*collect({})))

    def test_p90(self):
        self.assertEqual(st.p90([float(n) for n in range(1, 11)]), 9.0)
        self.assertEqual(st.p90([4.0]), 4.0)


if __name__ == "__main__":
    unittest.main()
