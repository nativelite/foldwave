# foldwave

A GPU-rendered, high-throughput terminal for agentic work: many agents with heavy
output, steered by one human.

**Status: M5, the beta, under way.** The M4 alpha is met: every performance
target in the design is measured in `fwterm`, foldwave's terminal (scorecard in
[`docs/design.md`](docs/design.md) §10.1). Built for the beta so far: the Mirai
look, a settings sheet, a first run, a one-file installer, and the agent layer's
first slices (atrium's agents and what they need show in the window) and the
activity ribbon.
Building happens with
[atrium](https://github.com/nativelite/atrium) fleets.

One of three products that each own a key piece of agentic development:

| Product | Owns |
| --- | --- |
| [atrium](https://github.com/nativelite/atrium) | running and coordinating many agents |
| [rationale](https://github.com/nativelite/rationale) | the reasoning behind code, anchored to it |
| **foldwave** | seeing and scaling it all: the terminal |

## Design documents

| Document | What it covers |
| --- | --- |
| [`docs/design.md`](docs/design.md) | The design, plus founder decisions (§11) and milestones (§10) |
| [`docs/prior-art.md`](docs/prior-art.md) | Verified facts about 13 open-source terminals: licences, parsers, renderers, scrollback |
| [`docs/compute.md`](docs/compute.md) | GPU compute: CUDA and vendor-neutral options, experiment E1 (GPU contention), and what each OS offers for placing work cheaply |
| [`docs/philosophy.md`](docs/philosophy.md) | A proposal: what "best" means once the targets are met, and the experiments that would prove it |

The competitive landscape for the whole suite is in
[nativelite/ops `roadmap/competitive-landscape.md`](https://github.com/nativelite/ops/blob/main/roadmap/competitive-landscape.md).

## Crates

| Crate | Concern | License |
| --- | --- | --- |
| [`crates/fwterm`](crates/fwterm) | the terminal: split panes, logs, search, blocks, settings, first run, install | FSL-1.1-Apache-2.0 |
| [`crates/fwrender`](crates/fwrender) | the renderer: cell frames, glyph atlas, Vulkan and CPU backends, the Win32 window and the Wayland window | MIT |
| [`crates/resmon`](crates/resmon) | CPU, RAM, disk I/O and GPU use by process tree; drives and CPU sets | MIT |
| [`crates/fwcuda`](crates/fwcuda) | a runtime-loaded binding to the CUDA driver, for the GPU search index | MIT |
| [`crates/fwbench`](crates/fwbench) | measurement harness: pane floods, key-echo latency, log checks | MIT |
| [`crates/fwprobe`](crates/fwprobe) | measures any terminal from outside: key-to-screen latency, throughput | MIT |

## Use

| Keys | Does |
| --- | --- |
| Ctrl+Comma | settings; the sheet takes the mouse too: click a field, a switch or a choice, SAVE or CANCEL |
| F1 | help: the keys |
| Alt+Shift+Plus / Minus / D | split the focused pane right / down / along its longer side |
| Alt+Shift+N | choose the new pane's shell (PowerShell, Command Prompt, Git Bash, WSL, ...), then split with it |
| Alt+Arrow, click | move focus between panes |
| Ctrl+Shift+Z | zoom the focused pane, and back |
| Ctrl+Shift+J | show the pane of an atrium agent that needs you: waiting on a decision, finished, or failed |
| Ctrl+Shift+W | close the focused pane |
| Ctrl+Shift+F | search every pane's log, and earlier sessions' |
| Ctrl+Up / Ctrl+Down | jump between commands' prompts |
| Ctrl+Shift+O | select a command's output |
| Ctrl+click | open the web link (http, https) under the pointer: one the program marked (OSC 8), else a URL in the text; Ctrl+Shift+click while a program has the mouse |
| Ctrl+Shift+[ / ] | fold a command's output, unfold it |

While a program asks for the mouse (atrium with Ctrl+A m, vim, htop), clicks
and the wheel go to it; hold Shift to select or scroll in foldwave instead.

The instrument strip under the title bar shows the agents atrium runs in the
panes, one glyph each by pane (working, waiting on a decision, finished,
failed), so an agent behind a zoomed pane is still present. An agent that
reports its own status (OSC 7501, as Claude Code does) and has stopped working
leads the roster while its prompt cache is still warm, the one that goes cold
soonest first, followed by the minutes it has left (`3 ◆ 4m`). A cold cache
makes the next request write the whole conversation again at the write price.
`cache_minutes` in the settings file sets how long a cache lives: 60 by
default, as on a Claude Code subscription; 5 on an API key; `off` hides the
minutes. foldwave opens with the panes the last window closed with, split the same
way and each in the directory its program last reported (cmd panes report
theirs); `restore = off` in the settings file opens one fresh pane instead.
Only the default shell is started again, never another program. `WAITED 42m` at the strip's end is how long agents waited on you
today, each agent's wait counted (three waiting ten minutes are thirty),
added up across fwterm windows in `waited.txt` beside the settings. The activity
ribbon at each pane's right edge maps the lines the pane holds onto its rows:
where commands started, in red where one failed, and where the view is.
`instruments = off` and `ribbon = off` in the settings file (or the settings
sheet) hide them. A program's title shows after FOCUS in the strip and in the
title bar; its bell colours its pane's brackets for a moment, flashes the
taskbar button, and asks for Ctrl+Shift+J when the pane is not the focused
one; its notification (OSC 9) shows in the bar for a few seconds (`notify =
windows` also raises a Windows notification, `off` shows neither); its
progress (OSC 9;4) is a badge on the pane and on the taskbar button. A
program can put text on the clipboard (OSC 52) but never read it: the query
gets no answer. A new split starts in the directory the focused pane's
program last reported (OSC 7, as shells with integration and many prompts
send), if it exists on this machine. A program that asks for focus reports
(`?1004`) gets `CSI I` and `CSI O` as its pane gains and loses the focus.

Command Prompt and PowerShell need no setup: fwterm has them report their
directory and mark their prompts and exit codes, and a PowerShell pane's
title follows its directory (unless your profile names the window). Start
fwterm with `--shell-integration off` to leave them as they are.

### WSL

Set WSL as every pane's shell with `shell = wsl.exe` in the settings file
(or the settings sheet), or open one WSL pane with Alt+Shift+N. A WSL pane
starts in the Linux directory its pane last reported (`wsl.exe --cd`), for
new splits and restored sessions alike, once bash reports it. Add this to
`~/.bashrc` inside WSL: it reports the directory (OSC 7) and marks each
prompt and its command's exit code (OSC 133), so jumping between commands,
folding and selecting their output, and red marks for failures work too:

```bash
__foldwave_prompt() { printf '\e]133;D;%s\e\\\e]7;file://%s%s\e\\' "$?" "$HOSTNAME" "$PWD"; }
PROMPT_COMMAND="__foldwave_prompt${PROMPT_COMMAND:+;$PROMPT_COMMAND}"
PS1='\[\e]133;A\e\\\]'"$PS1"'\[\e]133;B\e\\\]'
```

The directory counts only if WSL's hostname is this machine's name, which
is WSL's default.

Claude Code's agent teams open as panes. Every pane carries `TMUX` and a
`tmux.exe` on its PATH that is fwterm itself, so a lead's teammates split the
window beside it (70 % wide, as Claude Code asks, without taking the
keyboard), each a pane that is logged, searchable and present in the strip;
`list-panes`, `send-keys` and `kill-pane` work inside the lead's own panes,
and `capture-pane` is refused, since a terminal never hands one pane another's
text. A `claude` started as a pane's program (`fwterm -- claude`) gets
`--teammate-mode auto`; one typed into a shell needs `teammateMode` set to
`auto` in Claude Code's settings. Inside atrium's panes atrium's own shim
serves instead. The strip's SETTINGS and HELP buttons, at its right end,
light up under the pointer and open the settings sheet and this help.

`fwterm --help` lists every option and key.

## Linux

foldwave builds and runs on Linux (64-bit x86 and ARM) on a Wayland desktop,
as a first cut: `cargo build --release --bin fwterm`, then
`target/release/fwterm`. It needs nothing installed: Wayland is spoken by
[`nativelite-wayland`](https://github.com/nativelite/wayland-rs) and the
keyboard read by [`nativelite-xkb`](https://github.com/nativelite/xkb-rs),
nativelite's own, and the binary links libc alone. The GPU draws the window
where the driver and the compositor both handle dmabufs (written, and not
yet run on a real GPU); otherwise the CPU renderer does. What works and what
does not yet (no installer, no pointer shapes) is in
[`docs/design.md`](docs/design.md) §8.9.

## Install (Windows)

`python dev.py package` builds `dist\foldwave-setup-<version>.exe`, one file
that carries everything foldwave needs. Run it: it installs for you alone (no
administrator) into `%LOCALAPPDATA%\Programs\foldwave`, adds foldwave to the
Start menu, to Apps & features and to your PATH (so `fwterm` works in any
terminal opened afterwards), and opens it on its first run. Uninstall
from Apps & features, or with `fwterm --uninstall`; settings and logs are kept.

## Develop

```
python dev.py check     # dependency guard + docs gate + cargo fmt --check + tests
cargo build --release --bin fwterm && target\release\fwterm.exe   # run from source
python dev.py package   # dist\foldwave-setup-<version>.exe
```

There is no CI, so this local check is the sole gate and runs before every push.

## Principles (from the design)

- **Nothing slow on the input or render path.** Every blocking source gets its
  own thread.
- **The log is the truth.** History lives on disk; RAM is a cache; the screen is
  a view.
- **Use the whole machine in balance:** CPU, RAM, SSD and GPU, each for what it
  measurably wins.
- **A crash in one part never takes the ship down.**
- **Zero third-party dependencies.** Inspiration from open source, our own code.
- **Every performance claim measured,** on the reference machine.

## License

The foldwave app (`crates/fwterm`) is [FSL-1.1-Apache-2.0](LICENSE) (founder
decision, 2026-09-15): source-available, for any purpose except a competing
use (making it available in a commercial product or service that substitutes
for it or offers substantially similar functionality), and each release
becomes Apache-2.0 two years after it ships. The engine crates it is built
on, here and in the other nativelite repositories, are MIT, like the rest of
nativelite.
