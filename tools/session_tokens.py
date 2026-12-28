#!/usr/bin/env python3
"""What Claude Code sessions spend their context on (design 8.7e, experiment E17).

Reads the session files Claude Code keeps on this machine and prints totals.
It only reads, it opens no connection, and it prints no command, path, project
name or message text: the output is counts and shares, safe to paste.

  python tools/session_tokens.py              # every session still on disk
  python tools/session_tokens.py --days 14    # sessions touched in 14 days
  python tools/session_tokens.py --dir PATH   # another projects directory

Three questions, one per section of the output:

1. How much of what is sent to the model is command output? A result is sent
   again with every later request until the conversation is compacted, so each
   one is counted once per request that carried it.
2. How often is a command run again only to see more of its output?
3. How often did a session go cold, and what did that cost?

The session format is Claude Code's own and changes between versions. Anything
not understood is counted and reported, never guessed at.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import time
from dataclasses import dataclass, field
from datetime import datetime
from pathlib import Path
from statistics import median

SHELLS = {"Bash", "PowerShell"}
EDITS = {"Edit", "MultiEdit", "Write", "NotebookEdit"}
# Output Claude Code put in a file and the agent then read is command output.
SAVED_OUTPUT = re.compile(r"[\\/]tool-results[\\/]|[\\/]tasks[\\/][^\\/]+\.output$")
CUT = re.compile(r"\[\d[\d,]* characters truncated\]")
KEEP = 2_000  # characters of a result assumed to stay if long output is shortened
SHORT_CACHE, LONG_CACHE = 300, 3_600  # seconds a cache entry lives
MIN_REQUESTS = 5  # a session shorter than this says nothing about carrying
MIN_SESSIONS = 30
MIN_SAMPLES = 5  # fewer than this and characters per token is assumed
ASSUMED_RATIO = 2.7  # seen in one session on 2026-12-28; prose is nearer 4

# Prices as multiples of a model's input price, read 2026-12-28:
# platform.claude.com/docs/en/build-with-claude/prompt-caching.md
WRITE_SHORT, WRITE_LONG, OUTPUT = 1.25, 2.0, 5.0
READ_PRICES = (
    (re.compile(r"(fable|mythos)-5-[12]\b"), 0.025),
    (re.compile(r"(opus|sonnet)-5-[56]\b"), 0.05),
)

# Programs that only look at files or at what is running now: seeing more of a
# file is not a second run, and the state of the machine has to be asked again.
LOOKERS = {
    "awk", "cat", "cd", "dir", "echo", "export", "find", "gc", "gci",
    "get-childitem", "get-content", "get-item", "grep", "head", "jq", "ls",
    "pgrep", "pkill", "printf", "ps", "pwd", "rg", "sed", "select-string",
    "set-location", "sleep", "sort", "tail", "test", "type", "wc", "write-host",
    "write-output",
}  # fmt: skip
SHELL_WORDS = {"case", "do", "done", "else", "esac", "fi", "for", "if", "then", "while"}

# Shell commands that change files, so that a run after one is a new run.
SHELL_EDIT = re.compile(
    r"(sed|perl)\s(.*\s)?-\w*i|(cp|mv|rm|patch|tee|copy-item|move-item|remove-item"
    r"|set-content|out-file)\s|cargo (fmt|fix)"
    r"|git (am|apply|checkout|cherry-pick|merge|pull|rebase|reset|restore|revert"
    r"|stash|switch)",
    re.I,
)


def read_price(model: str) -> float:
    return next((price for name, price in READ_PRICES if name.search(model)), 0.1)


def split_top(text: str, separators: tuple[str, ...]) -> list[str]:
    """`text` split at separators that are not inside quotes."""
    parts, start, i, quote = [], 0, 0, ""
    while i < len(text):
        c = text[i]
        if quote:
            quote = "" if c == quote else quote
        elif c in "'\"":
            quote = c
        else:
            hit = next((s for s in separators if text.startswith(s, i)), None)
            if hit:
                parts.append(text[start:i])
                i += len(hit)
                start = i
                continue
        i += 1
    return parts + [text[start:]]


EDITED, SCRIPT = "edited", "script"


def runs(command: str) -> list[tuple[str, str] | str]:
    """The programs a command line runs, each with how its output was filtered,
    EDITED where files changed and SCRIPT where they may have.

    `cargo test 2>&1 | tail -5` is ("cargo test", "tail -5"). Two runs with the
    same first part and a different second part are one job looked at twice.
    A heredoc's text is not read as commands, and what follows it is skipped.
    """
    out: list[tuple[str, str] | str] = []
    lines, heredoc, _ = command.partition("<<")
    for part in split_top(lines, ("&&", "||", ";", "\n")):
        program, *filters = split_top(part, ("|",))
        program = re.sub(r"\s*(\d|&)?>>?\s*(&\d|\S+)", "", program)
        words = [w for w in program.split() if not re.match(r"^\w+=\S*$", w)]
        program = " ".join(words).lstrip("({ ")
        if not program.strip("})") or words[0] in SHELL_WORDS:
            continue
        if SHELL_EDIT.match(program):
            out.append(EDITED)
        elif program.startswith("git status"):
            continue
        elif Path(program.split()[0]).name.lower() not in LOOKERS:
            out.append((program, " | ".join(" ".join(f.split()) for f in filters)))
    if heredoc:
        out = out[:-1] + [SCRIPT]  # the last program is the one it feeds
    return out


def text_length(content) -> int:
    if isinstance(content, str):
        return len(content)
    return sum(
        len(b.get("text") or "") for b in content or [] if isinstance(b, dict)
    )


def seconds(stamp) -> float | None:
    try:
        return datetime.fromisoformat(stamp.replace("Z", "+00:00")).timestamp()
    except (AttributeError, ValueError):
        return None


@dataclass
class Totals:
    """Counts for one session: its main conversation and its subagents."""

    requests: int = 0
    sent: int = 0  # tokens of context, summed over requests
    spend: float = 0.0  # in units of one input token
    command_carried: int = 0  # characters, summed over requests
    command_excess: int = 0  # the part of that past KEEP in each result
    other_carried: int = 0
    commands: int = 0
    command_size: int = 0
    other_size: int = 0
    cut: int = 0  # failing results that came back with the middle missing
    again_least: int = 0  # run again to see more, if every script edits files
    again_most: int = 0  # the same if none does
    cold_message: int = 0
    cold_tool: int = 0
    cold_other: int = 0
    cold_tokens: int = 0
    cold_extra: float = 0.0

    def add(self, other: "Totals") -> None:
        for name, value in vars(other).items():
            setattr(self, name, getattr(self, name) + value)


@dataclass
class Seen:
    """What is shared between files: a forked session repeats its parent's
    messages, and each request and command must count once."""

    requests: set = field(default_factory=set)
    tools: set = field(default_factory=set)
    ratios: list = field(default_factory=list)  # measured characters per token
    bad_lines: int = 0
    unreadable: int = 0


class Reruns:
    """Programs run since files last changed, to tell a run made only to see
    more of the output. Whether a script changed files is not knowable from its
    text here, so `scripts_edit` says which way to take it."""

    def __init__(self, scripts_edit: bool):
        self.scripts_edit = scripts_edit
        self.shown: dict[str, set[str]] = {}  # program -> filters used
        self.cut: set[str] = set()

    def edited(self) -> None:
        self.shown.clear()
        self.cut.clear()

    def ran(self, steps: list[tuple[str, str] | str], cut: bool) -> bool:
        again = False
        for step in steps:
            if isinstance(step, str):
                if step == EDITED or self.scripts_edit:
                    self.edited()
                continue
            program, shown = step
            before = self.shown.setdefault(program, set())
            again |= bool(before) and (shown not in before or program in self.cut)
            before.add(shown)
            if cut:
                self.cut.add(program)
        return again


class Conversation:
    """One context window's history, replayed in file order."""

    def __init__(self, totals: Totals, seen: Seen):
        self.totals, self.seen = totals, seen
        self.held: list[tuple[str, bool, int]] = []  # (entry, is command, chars)
        self.sums = [0, 0, 0]  # command, its part past KEEP, other: of `held`
        self.calls: dict[str, tuple[str, dict]] = {}
        self.ids: set[str] = set()
        self.least, self.most = Reruns(True), Reruns(False)
        self.previous = None  # (time, context, output, cache life)
        self.fresh_command = 0
        self.fresh_other = False
        self.after_message = False

    def compacted(self, entry: dict) -> None:
        kept = (entry.get("compactMetadata") or {}).get("preservedMessages") or {}
        keep = set(kept.get("allUuids") or kept.get("uuids") or [])
        held, self.held, self.sums = self.held, [], [0, 0, 0]
        for result in held:
            if result[0] in keep:
                self.hold(*result)
        self.previous = None

    def hold(self, uuid: str, is_command: bool, size: int) -> None:
        self.held.append((uuid, is_command, size))
        self.sums[0 if is_command else 2] += size
        self.sums[1] += max(0, size - KEEP) if is_command else 0

    def user(self, entry: dict) -> None:
        content = (entry.get("message") or {}).get("content")
        results = [
            b
            for b in (content if isinstance(content, list) else [])
            if isinstance(b, dict) and b.get("type") == "tool_result"
        ]
        if not results:
            self.after_message = self.fresh_other = True
            return
        self.after_message = False
        for block in results:
            self.result(entry.get("uuid") or "", block)

    def result(self, uuid: str, block: dict) -> None:
        call = block.get("tool_use_id")
        name, given = self.calls.get(call, ("", {}))
        size = text_length(block.get("content"))
        shell = name in SHELLS
        is_command = shell or name == "BashOutput" or bool(
            name == "Read" and SAVED_OUTPUT.search(str(given.get("file_path", "")))
        )
        self.hold(uuid, is_command, size)
        if is_command:
            self.fresh_command += size
        else:
            self.fresh_other = True

        first_time = call not in self.seen.tools
        self.seen.tools.add(call)
        t = self.totals if first_time else Totals()
        if is_command:
            t.command_size += size
        else:
            t.other_size += size
        if name in EDITS and not block.get("is_error"):
            self.least.edited()
            self.most.edited()
        if shell:
            content = block.get("content")
            cut = bool(
                block.get("is_error")
                and isinstance(content, str)
                and CUT.search(content)
            )
            t.commands += 1
            t.cut += cut
            steps = runs(str(given.get("command", "")))
            t.again_least += self.least.ran(steps, cut)
            t.again_most += self.most.ran(steps, cut)

    def assistant(self, entry: dict) -> None:
        message = entry.get("message") or {}
        for block in message.get("content") or []:
            if isinstance(block, dict) and block.get("type") == "tool_use":
                self.calls[block.get("id")] = (
                    block.get("name") or "",
                    block.get("input") if isinstance(block.get("input"), dict) else {},
                )
        usage, ident = message.get("usage"), message.get("id")
        # One request is written as several entries, one per block.
        if not isinstance(usage, dict) or not ident or ident in self.ids:
            return
        self.ids.add(ident)
        count = lambda key, of=usage: int(of.get(key) or 0)  # noqa: E731
        fresh = count("input_tokens")
        write = count("cache_creation_input_tokens")
        read = count("cache_read_input_tokens")
        output = count("output_tokens")
        context = fresh + write + read
        if not context:
            return  # an error shown as a message, not a request
        kinds = usage.get("cache_creation") or {}
        long_write = min(write, count("ephemeral_1h_input_tokens", kinds))
        model = str(message.get("model") or "")
        now = seconds(entry.get("timestamp"))

        new = ident not in self.seen.requests
        self.seen.requests.add(ident)
        if new:
            self.charge(context, fresh, write, long_write, read, output, model)
            self.cold(now, context, write, long_write, read, model)
            self.calibrate(context)
        life = LONG_CACHE if long_write else SHORT_CACHE
        if not write and self.previous:
            life = self.previous[3]
        self.previous = (now, context, output, life)
        self.fresh_command, self.fresh_other = 0, False
        self.after_message = False

    def charge(self, context, fresh, write, long_write, read, output, model) -> None:
        t = self.totals
        t.requests += 1
        t.sent += context
        t.spend += (
            fresh
            + WRITE_SHORT * (write - long_write)
            + WRITE_LONG * long_write
            + read_price(model) * read
            + OUTPUT * output
        )
        t.command_carried += self.sums[0]
        t.command_excess += self.sums[1]
        t.other_carried += self.sums[2]

    def cold(self, now, context, write, long_write, read, model) -> None:
        """A request that had to write most of its context again."""
        if not self.previous or write <= read:
            return
        before, held, _, life = self.previous
        rewritten = min(write, held)
        if rewritten <= read:
            return  # mostly new text, not old text sent again
        t = self.totals
        waited = now is not None and before is not None and now - before > life
        if not waited:
            t.cold_other += 1
            return
        if self.after_message:
            t.cold_message += 1
        else:
            t.cold_tool += 1
        price = WRITE_SHORT + (WRITE_LONG - WRITE_SHORT) * long_write / write
        t.cold_tokens += rewritten
        t.cold_extra += rewritten * (price - read_price(model))

    def calibrate(self, context: int) -> None:
        """Characters per token, from steps that added only command output and
        what Claude Code attaches itself, which is small beside 4,000."""
        if self.previous and not self.fresh_other and self.fresh_command >= 4_000:
            grown = context - self.previous[1] - self.previous[2]
            if grown > 0:
                ratio = self.fresh_command / grown
                if 1 <= ratio <= 8:
                    self.seen.ratios.append(ratio)


def read_file(path: Path, totals: Totals, seen: Seen) -> None:
    conversations: dict[str, Conversation] = {}
    with open(path, encoding="utf-8", errors="replace") as lines:
        for line in lines:
            if not line.strip():
                continue
            try:
                entry = json.loads(line)
            except ValueError:
                seen.bad_lines += 1
                continue
            if not isinstance(entry, dict):
                seen.bad_lines += 1
                continue
            # Older versions kept subagents in the main file, marked.
            side = str(entry.get("agentId") or "side") if entry.get("isSidechain") else ""
            talk = conversations.setdefault(side, Conversation(totals, seen))
            kind = entry.get("type")
            if kind == "assistant":
                talk.assistant(entry)
            elif kind == "user":
                talk.user(entry)
            elif kind == "system" and entry.get("subtype") == "compact_boundary":
                talk.compacted(entry)


def session_of(path: Path) -> Path:
    """Subagents are in <session>/subagents/, and count with their session."""
    for parent in path.parents:
        if parent.name == "subagents":
            return parent.parent
    return path.with_suffix("")


def collect(root: Path, since: float = 0.0) -> tuple[list[Totals], Seen]:
    files = []
    for path in root.rglob("*.jsonl"):
        try:
            changed = path.stat().st_mtime
        except OSError:
            continue
        if changed >= since:
            files.append((changed, str(path), path))
    sessions: dict[Path, Totals] = {}
    seen = Seen()
    for _, _, path in sorted(files):
        try:
            read_file(path, sessions.setdefault(session_of(path), Totals()), seen)
        except OSError:
            seen.unreadable += 1
    return list(sessions.values()), seen


def share(part: float, whole: float) -> float:
    return 100 * part / whole if whole else 0.0


def p90(values: list[float]) -> float:
    ordered = sorted(values)
    return ordered[max(0, -(-9 * len(ordered) // 10) - 1)]


def report(sessions: list[Totals], seen: Seen) -> str:
    used = [s for s in sessions if s.requests >= MIN_REQUESTS]
    if not used:
        return f"No session with at least {MIN_REQUESTS} requests was found."
    whole = Totals()
    for s in used:
        whole.add(s)
    measured = len(seen.ratios) >= MIN_SAMPLES
    ratio = median(seen.ratios) if measured else ASSUMED_RATIO

    def carried(s: Totals, chars: int) -> float:
        return min(100.0, share(chars / ratio, s.sent))

    def row(label: str, of) -> str:
        each = [of(s) for s in used]
        return f"  {label:<46}{of(whole):>7.1f}%{median(each):>8.1f}%{p90(each):>8.1f}%"

    output = lambda s: carried(s, s.command_carried)  # noqa: E731
    least = lambda s: share(s.again_least, s.commands)  # noqa: E731
    most = lambda s: share(s.again_most, s.commands)  # noqa: E731
    head = f"  {'':<46}{'all':>8}{'median':>9}{'p90':>9}"
    how = f"measured, n={len(seen.ratios)}" if measured else "assumed"
    lines = [
        f"{len(used)} sessions, {whole.requests:,} requests, {whole.commands:,} commands"
        f" ({len(sessions) - len(used)} sessions under {MIN_REQUESTS} requests left out)",
        "'all' adds every session together; median and p90 are per session.",
        "",
        "1. What is sent to the model",
        head,
        row("command output, of everything sent", output),
        row(
            f"  the part past {KEEP:,} characters a result",
            lambda s: carried(s, s.command_excess),
        ),
        row("other tool results", lambda s: carried(s, s.other_carried)),
        row(
            "command output, of all tool results by size",
            lambda s: share(s.command_size, s.command_size + s.other_size),
        ),
        f"  Tokens from characters at {ratio:.2f} characters a token ({how}).",
        "",
        "2. Running it again",
        head,
        row("run again to see more, of commands: at least", least),
        row("  at most, if no shell script changed a file", most),
        f"  {whole.cut:,} failing results came back with the middle cut out.",
        "",
        "3. Going cold",
        f"  {whole.cold_message:,} times after waiting for a message, {whole.cold_tool:,}"
        f" after a long command or a permission prompt,",
        f"  {whole.cold_other:,} for another reason (a changed model or setting).",
        f"  The waits sent {whole.cold_tokens:,} tokens again,"
        f" {share(whole.cold_extra, whole.spend):.1f}% of all spending.",
        "",
        "The rule in design 8.7e, on the 'all' column",
        f"  T2 record  (run again at least 5%):       "
        f"{least(whole):.1f}% to {most(whole):.1f}%  "
        + ("yes" if least(whole) >= 5 else "no" if most(whole) < 5 else "unclear"),
        f"  T3 shorten (command output at least 25%): {output(whole):.1f}%  "
        + ("yes" if output(whole) >= 25 else "no"),
    ]
    if len(used) < MIN_SESSIONS:
        lines.append(f"  Too few sessions to decide: {len(used)} of {MIN_SESSIONS}.")
    if seen.bad_lines or seen.unreadable:
        lines.append(
            f"Not understood: {seen.bad_lines} lines, {seen.unreadable} files."
        )
    return "\n".join(lines)


def main(argv: list[str] | None = None) -> int:
    home = Path(os.environ.get("CLAUDE_CONFIG_DIR") or Path.home() / ".claude")
    parser = argparse.ArgumentParser(
        description="What Claude Code sessions spend their context on. Reads only,"
        " sends nothing, prints totals only."
    )
    parser.add_argument("--dir", type=Path, default=home / "projects")
    parser.add_argument("--days", type=float, help="only sessions touched since")
    args = parser.parse_args(argv)
    if not args.dir.is_dir():
        print("No Claude Code sessions there. Name the projects directory with --dir.")
        return 1
    since = time.time() - args.days * 86_400 if args.days else 0.0
    print(report(*collect(args.dir, since)))
    return 0


if __name__ == "__main__":
    sys.exit(main())
