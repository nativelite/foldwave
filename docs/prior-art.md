# Prior art: open-source terminals (verified)

Checked on 2026-09-15 against primary sources: repo LICENSE and Cargo files,
source, official docs, and maintainer posts or PRs. Every line carries its
source. Anything that couldn't be confirmed says **unverified**. Re-check
licenses before porting anything: projects relicense.

## Reusable? (license summary)

Our libraries are MIT (see [design §6](design.md)).

| Project | License (SPDX) | Port into an MIT crate? |
| --- | --- | --- |
| Ghostty (incl. libghostty-vt) | MIT | ✅ with attribution |
| WezTerm | MIT | ✅ |
| Windows Terminal (incl. AtlasEngine, OpenConsole) | MIT | ✅ |
| foot | MIT | ✅ |
| Rio | MIT | ✅ |
| xterm.js | MIT | ✅ |
| libvterm (neovim mirror, archived) | MIT | ✅ (upstream leonerd license **unverified**) |
| Warp `warpui` / `warpui_core` | MIT | ✅ those crates only |
| `vte` crate (alacritty/vte) | Apache-2.0 OR MIT | ✅ take it under MIT |
| vtebench | MIT OR Apache-2.0 | ✅ (a benchmark, for M0) |
| Alacritty | Apache-2.0 | ⚠️ code keeps its Apache-2.0 terms and NOTICE, so not pure MIT |
| Contour | Apache-2.0 | ⚠️ same as Alacritty |
| kitty | GPL-3.0 | ❌ read for ideas only |
| Zed `crates/terminal` | GPL-3.0-or-later | ❌ |
| Warp (everything except the MIT UI crates) | AGPL-3.0 | ❌ |

**Porting SIMD code means rewriting it on std.** Ghostty's SIMD path uses Google
Highway and simdutf; `vte` depends on `memchr` and `arrayvec`; Rio uses `memchr`
and simdutf. Porting any of them to our zero-dependency rule means rewriting
those parts on std (`std::arch` or word-at-a-time tricks).

## Per project

### Alacritty (Rust)
- License `Apache-2.0` — https://github.com/alacritty/alacritty/blob/master/alacritty/Cargo.toml
- Parser: the `vte` crate (0.15) — https://github.com/alacritty/alacritty/blob/master/alacritty_terminal/Cargo.toml
- Renderer: OpenGL, with a GLES2 or GLSL3 path chosen at runtime — https://github.com/alacritty/alacritty/blob/master/alacritty/src/renderer/mod.rs
- Windows: 0.17.0 (winget) ships no `conpty.dll`, so it uses the system's built-in console host (*observed*: only `alacritty.exe` in `C:\Program Files\Alacritty`). Measured with `fwprobe` (design §8.6): 7.2 ms p50 key-to-screen; a 1 MiB write at 17.6 MiB/s, but 8 and 32 MiB writes stalled for minutes (cause not investigated; *unverified* whether it is Alacritty or our harness).
  - Glyph atlas — https://github.com/alacritty/alacritty/blob/master/alacritty/src/renderer/text/mod.rs
  - Per-line damage tracking — https://github.com/alacritty/alacritty/blob/master/alacritty_terminal/src/term/mod.rs
- Scrollback: in-memory ring buffer rotated by a `zero` offset — https://github.com/alacritty/alacritty/blob/master/alacritty_terminal/src/grid/storage.rs
  - Capped at `MAX_SCROLLBACK_LINES = 100_000` — https://github.com/alacritty/alacritty/blob/master/alacritty/src/config/scrolling.rs
- OSC 133: **unverified**, appears absent.

### `vte` crate (Rust)
- License `Apache-2.0 OR MIT`; depends on `memchr`, `arrayvec` — https://github.com/alacritty/vte/blob/master/Cargo.toml
- Parser: Paul Williams' DEC ANSI state machine, with semantics behind a `Perform` trait — https://github.com/alacritty/vte/blob/master/README.md
- Fast path: in the ground state, `memchr(0x1B)` finds the next ESC, then a bulk `str::from_utf8` validates and dispatches the run — https://github.com/alacritty/vte/blob/master/src/lib.rs (`advance_ground`)

### WezTerm (Rust)
- License MIT — https://github.com/wezterm/wezterm/blob/main/LICENSE.md
- Parser: `vtparse`, the DEC ANSI state machine modified for UTF-8 — https://github.com/wezterm/wezterm/blob/main/vtparse/src/lib.rs
- Renderer: OpenGL (default), WebGpu (Metal, Vulkan or DX12) or Software; Software is used under Windows Remote Desktop — https://wezterm.org/config/lua/config/front_end.html
- Scrollback: in-memory `VecDeque<Line>` — https://github.com/wezterm/wezterm/blob/main/term/src/screen.rs
  - Default `scrollback_lines = 3500` — https://wezterm.org/config/lua/config/scrollback_lines.html
- Shell integration: OSC 133 zones, OSC 7, OSC 1337 — https://wezterm.org/shell-integration.html
- Windows: the 20240203 installer ships its own `conpty.dll` (99,328 bytes, dated 2024-02-03) and `OpenConsole.exe` in `C:\Program Files\WezTerm` (*observed* in the winget install, 2026-09-22). Measured with `fwprobe` (design §8.6): 39 ms p50 key-to-screen and 12.6 MiB/s, and that OpenConsole also slows fwterm, so the bundled host, not only WezTerm, is slow.
- Window title: shows the process (`cmd.exe`), not the title the shell sets with `title` (*observed*, default config).

### Ghostty (Zig)
- License MIT — https://github.com/ghostty-org/ghostty/blob/main/LICENSE
- SIMD parsing:
  - `src/simd/vt.cpp` uses Highway and simdutf to find control sequences and decode UTF-8 up to the next ESC — https://github.com/ghostty-org/ghostty/blob/main/src/simd/vt.cpp
  - First SIMD work: PR #1472 (2024-02-06) — https://github.com/ghostty-org/ghostty/pull/1472
  - SIMD OSC reading: PR #14011 (2026-08-25) — https://github.com/ghostty-org/ghostty/pull/14011
- Renderers: `Metal.zig`, `OpenGL.zig`, `WebGL.zig` — https://github.com/ghostty-org/ghostty/tree/main/src/renderer
- Scrollback:
  - A linked list of page-aligned pages allocated straight from the OS (mmap / VirtualAlloc) — https://github.com/ghostty-org/ghostty/blob/main/src/terminal/PageList.zig
  - LZ4 page compression that decommits resident memory, on main since 2026-07-08 (whether it's in a release is **unverified**) — https://github.com/ghostty-org/ghostty/blob/main/src/terminal/compress.zig
  - The docs describe scrollback as "completely in memory", `scrollback-limit` in bytes, and unlimited scrollback as "a future planned feature" — https://ghostty.org/docs/config/reference
- Shell integration docs: https://ghostty.org/docs/features/shell-integration (which sequences it supports **unverified** here)
- **libghostty-vt:** extracted from Ghostty, announced as "zero-dependency (not even libc)", SIMD parsing, C API not ready as of 2025-09-22 — https://mitchellh.com/writing/libghostty-is-coming

### kitty (C / Python), GPL-3.0: ideas only
- License GPL-3.0 — https://github.com/kovidgoyal/kitty/blob/master/LICENSE
- SIMD escape parser (AVX2 / SSE4.2 / ARM), reported 50–400% faster — https://github.com/kovidgoyal/kitty/issues/7005
- Renderer: OpenGL 3.3 — https://github.com/kovidgoyal/kitty/blob/master/kitty/data-types.h
  - Glyph cache in VRAM; parsing on a separate thread from rendering — https://sw.kovidgoyal.net/kitty/performance/
- Scrollback: allocated on demand in 2048-line segments — https://github.com/kovidgoyal/kitty/blob/master/kitty/history.c
  - Negative `scrollback_lines` means effectively infinite, in RAM — https://sw.kovidgoyal.net/kitty/conf/
- Benchmark (kitty's `kitten __benchmark__`, kitty 0.33, Ryzen 7 PRO 5850U), average MB/s — https://sw.kovidgoyal.net/kitty/performance/

  | Terminal | MB/s |
  | --- | --- |
  | kitty | 134.6 |
  | gnome-terminal | 61.8 |
  | alacritty 0.13.1 | 54.1 |
  | wezterm 20230712 | 48.5 |
  | xterm | 30.7 |
- Shell integration: OSC 133 — https://sw.kovidgoyal.net/kitty/shell-integration/

### Windows Terminal (C++)
- License MIT — https://github.com/microsoft/terminal/blob/main/LICENSE
- ConPTY hosting: Windows Terminal builds `winconpty` in and starts its own `OpenConsole.exe`; the install has `OpenConsole.exe` but no `conpty.dll` (*observed*, 1.24.11911.0). `winconpty` opens the console driver's server handle (`CreateServerHandle`, via `ntdll`) and starts the host with `--headless … --signal … --server …` — https://github.com/microsoft/terminal/blob/main/src/winconpty/winconpty.cpp
  - Outside Windows builds, `conpty.dll` looks for `OpenConsole.exe` beside itself (then an architecture subfolder) and otherwise falls back to `System32\conhost.exe` (`_ConsoleHostPath`, same file).
- Microsoft documents two ways for an app to host consoles: `CreatePseudoConsole` in kernel32 (the built-in host, Windows 10 1809+) — https://learn.microsoft.com/en-us/windows/console/createpseudoconsole — and the `Microsoft.Windows.Console.ConPTY` NuGet package, which "allows applications to host Windows Console sessions" on 10.0.17763+ and contains `conpty.dll` + `OpenConsole.exe` — https://www.nuget.org/packages/Microsoft.Windows.Console.ConPTY . Driving an installed Windows Terminal's OpenConsole from another app is not documented.

### Others that host consoles on Windows
- **node-pty** (Microsoft; the pty library behind VS Code's terminal): a `useConptyDll` option loads a `conpty.dll` shipped beside it instead of the system's — https://github.com/microsoft/node-pty/blob/main/src/windowsPtyAgent.ts . Its README: winpty support removed, Windows 10 1809+ required — https://github.com/microsoft/node-pty/blob/main/README.md
- **winpty** (MIT, before ConPTY): an agent process with a hidden console window polls the console's screen buffer and turns changes into escape codes — https://github.com/rprichard/winpty/blob/master/README.md
- **Wine** (LGPL, so study only): its own `conhost` answers the console driver's requests (`IOCTL_CONDRV_*`) against Wine's emulated driver, not Windows' — https://github.com/wine-mirror/wine/blob/master/programs/conhost/conhost.c
- **ReactOS** console server (GPL): not checked (*unverified*).
- No project outside Microsoft was found driving an installed Windows Terminal's OpenConsole with its own launcher (a short survey, 2026-09-23, not exhaustive).

- Parser: `StateMachine::ProcessString` prints plain runs in bulk, using `FindActionableControlCharacter` (SSE2)
  - https://github.com/microsoft/terminal/blob/main/src/terminal/parser/stateMachine.cpp
  - https://github.com/microsoft/terminal/blob/main/src/types/utils.cpp
- Renderer (AtlasEngine): `BackendD3D` is Direct3D with its own glyph cache; `BackendD2D` is a Direct2D fallback for remote desktop or no GPU — https://github.com/microsoft/terminal/blob/main/src/renderer/atlas/README.md
- Scrollback:
  - Rows in a VirtualAlloc'd buffer committed on demand — https://github.com/microsoft/terminal/blob/main/src/buffer/out/textBuffer.hpp
  - `DEFAULT_HISTORY_SIZE = 9001` — https://github.com/microsoft/terminal/blob/main/src/inc/DefaultSettings.h
  - With `persistedWindowLayout`, the buffer is saved to disk as VT on exit and restored on relaunch (PR #16598, 2024-03-29) — https://github.com/microsoft/terminal/pull/16598
- Shell integration: OSC 133 A/B/C/D, marks on the scrollbar — https://learn.microsoft.com/en-us/windows/terminal/tutorials/shell-integration

### foot (C)
- License MIT — https://codeberg.org/dnkl/foot/src/branch/master/LICENSE
- Renderer: CPU via pixman, no GPU — https://codeberg.org/dnkl/foot/src/branch/master/meson.build
  - Damage tracking plus "scroll damage" (memmove or a mapping trick) — https://codeberg.org/dnkl/foot/wiki/Performance
- Scrollback: ring grid (`offset`/`view`) — https://codeberg.org/dnkl/foot/src/branch/master/terminal.h
- vtebench (2022-05-12, i9-9900), times in ms — https://codeberg.org/dnkl/foot/src/branch/master/doc/benchmark.md

  | Test | foot | Alacritty 0.10.1 |
  | --- | --- | --- |
  | dense cells | 45.46 | 97.45 |
  | unicode | 10.92 | 15.94 |

  A CPU renderer beating a GPU one on throughput is a reminder that the GPU is not the parse bottleneck.
- OSC 133 handler at `osc.c` — https://codeberg.org/dnkl/foot/src/branch/master/osc.c

### Contour (C++), Apache-2.0
- License — https://github.com/contour-terminal/contour/blob/master/LICENSE.txt
- Parser: vt100.net state machine plus a `parseBulkText` fast path — https://github.com/contour-terminal/contour/blob/master/src/vtparser/Parser.hpp
- Renderer: Qt RHI (which GPU APIs **unverified**) — https://github.com/contour-terminal/contour/tree/master/src/contour/display
- Persistent sessions via a daemon; vertical line markers; synchronized output — https://github.com/contour-terminal/contour/blob/master/README.md
  - Scrollback design and whether sessions persist to disk: **unverified**

### Rio (Rust)
- License MIT — https://github.com/raphamorim/rio/blob/main/LICENSE
- Parser `rio-vt` with `memchr` and simdutf — https://github.com/raphamorim/rio/blob/main/rio-vt/Cargo.toml
- Renderer `sugarloaf`: native Metal (`baremetal`) and optional `wgpu` — https://github.com/raphamorim/rio/blob/main/sugarloaf/Cargo.toml
- Scrollback and benchmarks: **unverified**

### Warp (Rust)
- `warpui`/`warpui_core` are MIT; the rest is AGPL-3.0 — https://github.com/warpdotdev/Warp/blob/master/README.md
- Metal renderer with a glyph texture atlas, and "blocks" — https://www.warp.dev/blog/how-warp-works (vtebench chart numbers **unverified**)

### Zed terminal (Rust), GPL-3.0-or-later
- `crates/terminal` license — https://github.com/zed-industries/zed/blob/main/crates/terminal/Cargo.toml
- Uses `alacritty_terminal` from a Zed fork — https://github.com/zed-industries/zed/blob/main/Cargo.toml
- GPUI: Metal on macOS; Linux depends on `gpui_wgpu`; Windows backend **unverified** — https://github.com/zed-industries/zed/tree/main/crates

### xterm.js (TypeScript)
- License MIT — https://github.com/xtermjs/xterm.js/blob/master/LICENSE
- Parser: `TransitionTable` from the vt100.net / Paul Williams state machine — https://github.com/xtermjs/xterm.js/blob/master/src/common/parser/EscapeSequenceParser.ts
- Buffer: `CircularList`, default `scrollback: 1000` — https://github.com/xtermjs/xterm.js/blob/master/src/common/services/OptionsService.ts
- WebGL2 renderer addon; `@xterm/headless` plus a serialize addon for state save/restore — https://github.com/xtermjs/xterm.js/blob/master/README.md

## Cross-cutting findings

### Agent teams want a tmux verb set
- Claude Code runs its agent teams ("teammateMode") in split panes through a backend; the backends are tmux and iTerm2. A Windows Terminal backend is requested and still open (issue opened 2026-02-09; open on 2026-11-08) — https://github.com/anthropics/claude-code/issues/24384
- The issue's own table of what Windows Terminal's `wt.exe` lacks: pane ids, `list-panes`, `send-keys` (its workaround is file-based inboxes). A terminal that wants to host teams needs the tmux verb set itself — same URL.
- Verified on the reference machine (2026-11-08, strings in the installed `claude.exe` under `%APPDATA%\npm\node_modules\@anthropic-ai\claude-code\bin`): `teammateMode`, `TMUX_PANE`, `ITERM_SESSION_ID`, and the tmux verbs `new-session`, `split-window` (a 70 % split; the log line `[TmuxBackend] Created teammate`), `send-keys`, `list-panes`, `kill-pane`, `display-message`, `capture-pane -p`, and also `set-option` (`pane-border-status`, format and style), `select-pane` (`-T` title, `-P` style), `select-layout`, `resize-pane`, `list-windows`, `new-window`, `has-session`, `show-environment -g` and `load-buffer`. A shim must parse all of them, even where its backend treats one as a no-op.
- The exact argv forms (e.g. `split-window -d -t @0 -h -l 70% -P -F '#{pane_id}' -- claude --agent-name …`; tmux is picked whenever `TMUX` is set in the lead's environment; no setting names another program) are in atrium's shim module header, `src/tmux_shim.rs`, read from `claude.exe` 2.1.289 by the atrium session (atrium main `25a0ded`, 2026-11-08, unreleased). On Windows the shim must be a real `tmux.exe`: Claude Code is a native executable there and `CreateProcess` resolves executables only, never `.cmd` shims (same header).
- Claude Code takes `--teammate-mode auto|tmux|in-process` on the command line (hidden from `--help`; a user's setting of the same name is the alternative). `auto` splits panes when `TMUX` is set and runs teammates in-process otherwise. First version known to take the flag: 2.1.50. Source: atrium 0.43.0's changelog and `src/tmux_shim.rs` (`TEAMMATE_MODE_FLAG`), which probe `claude --version` before adding it — https://github.com/nativelite/atrium/blob/main/CHANGELOG.md (private). Verified on the reference machine (2026-11-09): the installed `claude.exe` carries `--teammate-mode <mode>` with the help text "How to spawn teammates" and the value `in-process`.
- How foldwave uses it: design §8.7c, slice 4 (built 2026-11-09, `crates/fwterm/src/team.rs`); the shared verb-parsing crate is §11 row 19 (`nativelite-tmuxproto`, on crates.io).
- Verified on the reference machine (2026-11-09): a windowed (GUI-subsystem) `tmux.exe` prints to a pipe and exits as tmux would, but an interactive PowerShell or cmd does not wait for it unless its output is piped (`tmux -V | more`); Claude Code's backend spawns it with pipes and reads the exit code, so this concerns only a person probing by hand. Inside a pane, Windows' `timeout` ends on any key, so `send-keys` into it ends the program.

### Attention sequences a host renders
- The title: `OSC 0 ; text` (icon name and title) and `OSC 2 ; text` (title), ended by BEL or ST; xterm's title stack (XTWINOPS): `CSI 22 ; 2 t` saves the title, `CSI 23 ; 2 t` restores it, `; 0` means both icon name and title, `; 1` the icon name alone; the stack holds ten. Source: xterm's control sequences document — https://invisible-island.net/xterm/ctlseqs/ctlseqs.html (URL from memory, not fetched this session). atrium 0.43.0 emits `CSI 22;2 t` once, `OSC 2 ; atrium · <name> · <state>` on each change, and `OSC 2 ;` plus `CSI 23;2 t` at exit (`src/attention.rs`, `TITLE_PUSH`, `title_osc`, `TITLE_RESET`; read 2026-11-09).
- A notification: `OSC 9 ; text`, ConEmu's — https://conemu.github.io/en/AnsiEscapeCodes.html (URL from memory, not fetched this session). atrium 0.43.0 sends it for a toast when `notify` is `both` or `toast` (`toast_osc`). What a host does with it is the host's: fwterm shows it in its bar (design §8.7c, slice 2).
- Progress: `OSC 9 ; 4 ; state ; percent`, ConEmu's too, documented by Windows Terminal for its taskbar: states 0 (remove), 1 (normal, green), 2 (error, red), 3 (indeterminate), 4 (paused, yellow) — https://learn.microsoft.com/en-us/windows/terminal/tutorials/progress-bar-sequences (URL from memory, not fetched this session). atrium 0.43.0 sends `9;4;2;0` while anything needs its human and `9;4;0;0` to clear (`progress_osc`; read 2026-11-09), so a host that shows a percent for the error state shows 0 %: fwterm's badge shows the sign alone then.
- On Windows a host sets the taskbar button's state and value through `ITaskbarList3::SetProgressState` / `SetProgressValue` (COM, `CLSID_TaskbarList`; `HrInit` first) — https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-itaskbarlist3; flashes the button with `FlashWindowEx(FLASHW_TRAY)` — https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-flashwindowex; and raises a notification without an AppUserModelID through a notification-area balloon, `Shell_NotifyIconW` with `NIF_INFO` (a tray icon is required; Windows 10 and 11 show the balloon as a toast) — https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-shell_notifyiconw (all three URLs from memory, not fetched this session; the vtable order and struct sizes used in `fwrender/src/win/sys.rs` are from the SDK headers and asserted at compile time where a size is known).
- Verified on the reference machine (2026-11-09): a pane program's `OSC 2` reached the fwterm window's title bar through a pane host (`Process.MainWindowTitle` read it), and pwsh itself sets the title to its own path at start.

### No surveyed terminal pages scrollback to disk while running
- **Windows Terminal:** writes the buffer to disk on exit and restores it (PR #16598).
- **Ghostty:** compresses pages in RAM; unlimited scrollback is "planned".
- **kitty:** can keep unlimited scrollback, but in RAM.
- **Contour:** persistent sessions use a daemon; whether that touches disk is **unverified**.

This is the gap [design §8.4](design.md) (the pane log) targets.

### Every fast parser uses the same trick
Scan for ESC and other control bytes with a vectorized search, bulk-decode the
plain-text run, and enter the state machine only at control bytes:
- Ghostty — Highway + simdutf
- kitty — hand-written SSE4.2 / AVX2 / NEON
- `vte` — memchr + bulk UTF-8 check
- Windows Terminal — SSE2 control-character scan
- Rio — memchr + simdutf

### GPU renderers converge on glyph atlas + damage tracking
Alacritty, Windows Terminal (AtlasEngine), kitty and Warp all do this. Two
projects also keep a CPU or software fallback: WezTerm (Software) and Windows
Terminal (Direct2D), for remote desktop or no GPU.

### vtebench measures only PTY read throughput
- Repo (alacritty org) — https://github.com/alacritty/vtebench
- Its own disclaimer: no frame rate or latency measurement.
- Tests: cursor_motion, dense/light/medium cells, scrolling variants, sync_medium_cells, unicode.
- **Consequence:** useful as a workload inside our M0 harness, not as the harness.

### ConPTY on Windows
- A console host always sits between the terminal and console apps. It runs the Console API calls and renders changes back to the terminal as VT.
  - https://devblogs.microsoft.com/commandline/windows-command-line-introducing-the-windows-pseudo-console-conpty/
  - https://learn.microsoft.com/en-us/windows/console/creating-a-pseudoconsole-session
- **Windows Terminal ships its own OpenConsole** to get newer ConPTY behavior. Its `winconpty` looks for `OpenConsole.exe` next to the module (or in an `x64`/`arm64`/`x86` subfolder) before falling back to `System32\conhost.exe` — https://github.com/microsoft/terminal/blob/main/src/winconpty/winconpty.cpp (`_ConsoleHostPath`)
- OpenConsole is MIT (Windows Terminal repo), so we can bundle it too. Whether to bundle it is decided by measurement: experiment E2 in [design §11](design.md).
- **Measured (E2, 2026-09-22):** OpenConsole 1.24 beats the built-in host on throughput (~3×), latency under load and CPU per byte ([design §11](design.md)). It opens every session with a Device Attributes query (`ESC [ c`) and draws nothing until the terminal answers it.
- **Telemetry in OpenConsole (checked 2026-09-22):**
  - **No networking of its own.** `OpenConsole.exe` from `Microsoft.Windows.Console.ConPTY` 1.24.260710001 imports no network DLL (no `ws2_32`, `winhttp`, `wininet`), and 8 OpenConsole processes under an 8-pane flood owned **0 TCP connections and 0 UDP endpoints** (*measured*, `Get-NetTCPConnection` / `Get-NetUDPEndpoint` polled every 100 ms). It does call `EventRegister` / `EventWriteTransfer`, i.e. ETW.
  - **ETW providers flagged for Windows telemetry.** The `Microsoft.Windows.Console.Host` provider is defined with `TraceLoggingOptionMicrosoftTelemetry()` — https://github.com/microsoft/terminal/blob/main/src/host/tracing.cpp
  - **Few telemetry-keyword events, none per keystroke or per byte.** In the console-host code (not the Windows Terminal UI), a search of `main` finds: `IsLegacyLoaded` (a boolean, only when the legacy console loads) — https://github.com/microsoft/terminal/blob/main/src/host/exe/exemain.cpp — and `ConsoleHandoffSessionStarted` / `Succeeded` / `Failed` (a CLSID, a boolean, an HRESULT; the default-terminal handoff path) — https://github.com/microsoft/terminal/blob/main/src/server/IoDispatchers.cpp. Whether the handoff events can fire on the ConPTY path foldwave uses was **not traced**.
  - **Verbose events carry content but are debug-only.** `CharsTrace` and the input-record events include characters and keys at `WINEVENT_LEVEL_VERBOSE` with a trace keyword (tracing.cpp); they are recorded only by a session that enables that level explicitly.
  - **Whether anything leaves the machine is Windows' decision**, via its own telemetry service and the user's diagnostic-data setting — not OpenConsole's. The built-in `conhost.exe` comes from the same codebase and the same provider, so switching changes nothing here.
  - **Caveats:** the source read was `main`, not the exact 1.24.260710001 tag; active ETW sessions could not be listed without elevation; the Windows Terminal *app* (settings editor, tabs, command palette) has far more telemetry, and foldwave does not use it.

### Shell integration
- **OSC 133** (semantic prompts proposal, Per Bothner): A/N/P prompt start, B/I end, C command start, D command end — https://gitlab.freedesktop.org/Per_Bothner/specifications/-/blob/master/proposals/semantic-prompts.md
- **OSC 633** (VS Code): A/B/C/D, plus E (command line with a nonce) and more; VS Code also accepts OSC 133 A–D — https://code.visualstudio.com/docs/terminal/shell-integration

## The field on 2026-11-16

Input to [`philosophy.md`](philosophy.md). **How these were checked:** the
session could reach only GitHub, so each fact is from a project's own
repository, release notes or discussion, read through a summarising fetcher.
Re-check an exact figure against its URL before quoting it outside this file.
**Unverified** marks a fact seen only in a search summary. Entries above that
this section supersedes are listed at its end; they are left as written.

### What nobody measures

- **Input latency is unmeasured where it matters most.** Ghostty's maintainer
  (2026-01-21): input latency is "the one metric we have never once" reliably
  measured or optimised. In the same thread a user's Typometer run gave Ghostty
  1.2.3 about 24 ms average and Zutty about 7 ms —
  https://github.com/ghostty-org/ghostty/discussions/4837
- **Typometer** injects OS key events and reads back a screen pixel, so it
  leaves out the keyboard, USB polling and display scanout. Its README states
  the compositor floor: Windows' composition adds at least one frame (about
  17 ms at 60 Hz) and quantises results —
  https://raw.githubusercontent.com/pavelfatin/typometer/master/README.md
- **One camera study on Wayland** (240 fps, n = 5, ThinkPad T430, Hyprland),
  average key-light to character: foot 15.0 ms, Alacritty 16.7, kitty 18.3,
  WezTerm 30.8, Ghostty 38.3. Its own throughput ranking (kitty first in
  DOOM-fire, foot first in `cat`) does not match its latency ranking. Its
  memory column: foot 43 MB, Alacritty 75, kitty 91, WezTerm 130, Ghostty 174 —
  https://github.com/vizenc/terminal-benchmark
- kitty ships a 3 ms `input_delay` by default and documents that lower latency
  (`input_delay 0`, `repaint_delay 2`, `sync_to_monitor no`) costs energy —
  https://raw.githubusercontent.com/kovidgoyal/kitty/master/docs/performance.rst
- Windows Terminal's AtlasEngine paces on the DXGI frame-latency waitable
  object (PR #20723, 2026-09-26, fixed a full present queue after display-off)
  — https://github.com/microsoft/terminal/pull/20723
- **Not found for any terminal:** idle wakeups per second, watts, memory per
  pane, or install size, published with a method. kitty uses CPU % while
  scrolling as its energy proxy (performance.rst above).
- **Unverified, not fetched:** Dan Luu's latency table
  (https://danluu.com/term-latency/), Pavel Fatin's article
  (https://pavelfatin.com/typing-with-pleasure/), and Chad Austin's 240 Hz
  camera study on Windows (https://chadaustin.me/2024/02/windows-terminal-latency/:
  conhost about 33 ms, Windows Terminal 1.18 and WezTerm about 67 ms).

### What the benchmarks in use leave out

| Benchmark | Measures | Leaves out | Source |
| --- | --- | --- | --- |
| vtebench | how fast the terminal reads its pty | frames, latency (its own disclaimer) | https://raw.githubusercontent.com/alacritty/vtebench/master/README.md |
| kitty `kitten __benchmark__` | parser MB/s, rendering suppressed by default | everything after the parser | https://raw.githubusercontent.com/kovidgoyal/kitty/master/docs/performance.rst |
| DOOM-fire-zig | frames per second of a full-screen animation; self-described as unscientific | latency, memory, energy | https://raw.githubusercontent.com/const-void/DOOM-fire-zig/master/README.md |
| Ghostty's release figures | replay of about 4 GB of asciinema recordings; lock-hold time per frame | latency (above) | https://raw.githubusercontent.com/ghostty-org/website/main/docs/install/release-notes/1-3-0.mdx |

None measures key-to-photon latency, frame pacing under load, memory or energy.

### Where the others moved

- **Ghostty 1.4.0 (2026-10-27).** Idle scrollback pages are compressed in
  memory (70–90 % less physical memory for text); the limit is in bytes,
  default 50 MB, and may be `unlimited`; still in memory. ASCII parsing
  128 → 725 MB/s on an M4 Max. "The Ghostty GUI has no Windows roadmap anymore";
  `libghostty-vt` reached 1.0 (2026-11-06) and builds on Windows —
  https://raw.githubusercontent.com/ghostty-org/website/main/docs/install/release-notes/1-4-0.mdx
  - Scrollback on disk: marked "Yes" by a collaborator on 2026-04-28, needing
    "an efficient, migratable format"; no release has it —
    https://github.com/ghostty-org/ghostty/discussions/8593
- **kitty 0.50.0 (2026-11-03)** implements the Program Status Protocol, OSC
  7501 (working, finished, failed, blocked on the user), and restores sessions
  with their scrollback after logout. 0.49.0 added an AVX-512 UTF-8 path —
  https://raw.githubusercontent.com/kovidgoyal/kitty/master/docs/changelog.rst
- **Windows Terminal 1.25** (stable): the kitty keyboard protocol, and window
  persistence with or without scrollback. Its ConPTY no longer waits for the
  Device Attributes reply at start (#20536), which E2 above ran into on 1.24.
  1.26 (preview): workspaces, opt-in OSC 777 notifications. No agent features —
  https://github.com/microsoft/terminal/releases/tag/v1.25.2733.0,
  https://github.com/microsoft/terminal/releases/tag/v1.26.2734.0
- **Warp** is open source (UI crates MIT, the rest AGPL-3.0) and calls itself
  "an agentic development environment, born out of the terminal" —
  https://raw.githubusercontent.com/warpdotdev/Warp/master/README.md
- **Contour 0.8.0 (2026-10-23)**: command blocks with exit marks and folding.
  0.9.0 (in development): daemon-first sessions and an MCP server —
  https://raw.githubusercontent.com/contour-terminal/contour/master/metainfo.xml
- **Zed** runs parallel agents as threads, one git worktree each, a thread
  being its own agent, an external one or a terminal —
  https://raw.githubusercontent.com/zed-industries/zed/main/docs/src/ai/parallel-agents.md
- **Wave** is built on Electron —
  https://raw.githubusercontent.com/wavetermdev/waveterm/main/package.json
- **Still true:** no surveyed terminal pages scrollback to disk while running,
  or indexes it. Ghostty compresses in memory; kitty and Windows Terminal save
  at session end; Contour keeps history in a daemon.

### Protocols a terminal is judged on in 2026

| Protocol | Who has it | Source |
| --- | --- | --- |
| Kitty keyboard protocol | Alacritty, foot, Ghostty, iTerm2, Windows Terminal 1.25, Rio, Warp, WezTerm, xterm.js | https://raw.githubusercontent.com/kovidgoyal/kitty/master/docs/keyboard-protocol.rst |
| Synchronized output, mode 2026 | Alacritty, Contour, foot, Ghostty, iTerm2, kitty, mintty, Warp, WezTerm, Windows Terminal, xterm.js | https://raw.githubusercontent.com/contour-terminal/vt-extensions/master/synchronized-output.md |
| In-band resize, mode 2048 | foot, Ghostty, iTerm2, kitty, Contour | https://gist.github.com/rockorager/e695fb2924d36b2bcf1fff4a3704bd83 |
| Program status, OSC 7501 | kitty 0.50.0; libghostty parses it | kitty changelog above |
| Text sizing, OSC 66 | kitty, Contour | https://raw.githubusercontent.com/kovidgoyal/kitty/master/docs/text-sizing-protocol.rst |
| What a modern shell probes (fish) | OSC 133 with click events, OSC 7, 8, 52, kitty keyboard, modes 2004, 1004, 2031, XTVERSION, XTGETTCAP | https://raw.githubusercontent.com/fish-shell/fish-shell/master/doc_src/terminal-compatibility.rst |

Where fwterm stands on each row was audited on 2026-12-06:
[design §8.7d](design.md#87d-what-agent-clis-expect-of-a-terminal-and-what-fwterm-lacks-proposal-2026-12-06).

### Entries above that this supersedes

- Ghostty: compression has shipped; `scrollback-limit` is now
  `scrollback-limit-bytes` and accepts `unlimited`; the C API is released.
- Windows Terminal: stable is 1.25, not the 1.24 observed on the reference
  machine; E2's Device Attributes finding should be re-run on a 1.25
  OpenConsole.
- OSC 9;4: Microsoft's page calls state 4 "Warning" —
  https://raw.githubusercontent.com/MicrosoftDocs/terminal/main/TerminalDocs/tutorials/progress-bar-sequences.md
- Alacritty and OSC 133: its escapes manual does not list it —
  https://raw.githubusercontent.com/alacritty/alacritty/master/extra/man/alacritty-escapes.7.scd

## The field on 2026-12-06

Gathered by a research pass on 2026-12-06 for [design §8.7d](design.md#87d-what-agent-clis-expect-of-a-terminal-and-what-fwterm-lacks-proposal-2026-12-06).
Only the first two rows were re-read by hand; the rest are **as reported by
that pass, unverified** until someone reads the source again.

| What | Who | Source |
| --- | --- | --- |
| Claude Code ≥ 2.1.295 reports working / waiting on you / done through OSC 7501, with nothing to turn on; inside tmux it asks tmux instead | Claude Code | https://code.claude.com/docs/en/terminal-config.md |
| Shift+Enter works without setup in terminals with the kitty keyboard protocol (Claude Code ≥ 2.1.269 for those not named); Windows Terminal before 1.25 and gnome-terminal cannot; desktop notifications only in Ghostty, kitty and iTerm2, "nothing" elsewhere unless `preferredNotifChannel` is `terminal_bell`; a Backspace sent as `^H` is read as Ctrl+Backspace on Windows | Claude Code | same page |
| OSC 7501 specification (rev 0.4, 2026-10-10): idle, working, done, blocked (with a kind and a message), error; an `OSC 7501;?` query; working and blocked end at process exit or OSC 133 A | Rex | https://www.superlogical.com/rex/docs/build/program-status |
| OSC 7501 in Microsoft's Intelligent Terminal; an agents sidebar; tabs that keep running after the window closes | Intelligent Terminal 0.3 | https://devblogs.microsoft.com/commandline/intelligent-terminal-v0-3-33-quality-improvements-across-agents-sidebar-and-sessions/ , https://devblogs.microsoft.com/commandline/intelligent-terminal-v0-3-a-new-way-to-see-and-manage-your-tabs-and-agents/ |
| A failed command hands its context to an agent pane (any ACP agent) | Intelligent Terminal 0.1 | https://devblogs.microsoft.com/commandline/announcing-intelligent-terminal-version-0-1/ |
| Session status per session (OSC 21337), a "Cockpit" window across windows | iTerm2 3.7.0 | https://iterm2.com/downloads/stable/iTerm2-3_7_0.changelog |
| Notification rings on panes, an unread panel and a key for the newest unread, OSC 9/99/777 and a `notify` command for hooks; a sidebar with cwd, branch, PR and ports | cmux | https://raw.githubusercontent.com/manaflow-ai/cmux/HEAD/README.md |
| Badges tied to a process id that clear when it exits | Wave 0.14.2 | https://docs.waveterm.dev/releasenotes |
| Code review with comments sent to the agent; summary mode; PR chips | Warp | https://docs.warp.dev/changelog/2026.md |
| Review scopes (uncommitted, branch, last turn) with inline comments | Codex app | https://developers.openai.com/codex/app/review.md |
| Resume rules (`claude --resume <id>`) and a Program Resume Protocol (OSC 7577) | Rex | https://www.superlogical.com/rex/docs/customize/resume-rules , https://www.superlogical.com/rex/docs/build/program-resume |
| `claude agents --json`, per-session state files, notification hook types for needing input and completing | Claude Code | https://code.claude.com/docs/en/agent-view.md |
| A worktree per agent with setup scripts; per-turn checkpoints; a checks tab | Conductor | https://www.conductor.build/llms-full.txt |
| Notifications only when the terminal is unfocused, by default (so focus reports matter) | Codex CLI | https://developers.openai.com/codex/config-reference.md |

## What a Claude Code session pays for (read 2026-12-28)

Read by hand on 2026-12-28 for
[design §8.7e](design.md#87e-tokens-as-a-resource-and-where-foldwave-ends-and-atrium-begins-proposal-2026-12-28).
Documentation only; none of it was tested.

| What | Source |
| --- | --- |
| The full conversation is sent with every request, and each batch of tool results sends another; the history is re-read at the cached rate | https://code.claude.com/docs/en/costs.md |
| A cache read costs 0.1 of the base input price; 0.05 on Opus 5.5 and 5.6 and Sonnet 5.5 and 5.6; 0.025 on Fable and Mythos 5.1 and 5.2. A five-minute cache write costs 1.25, a one-hour write 2, output 5 | https://platform.claude.com/docs/en/build-with-claude/prompt-caching.md |
| The main conversation's cache lives one hour on a subscription within its plan, five minutes on an API key, a cloud provider or usage credits; subagents get five minutes; each hit resets the timer; `promptCacheTtl` changes it | https://code.claude.com/docs/en/prompt-caching.md |
| A valid command result is inline up to about 30,000 characters, then a file path and a preview; a failing one is inline up to about 10,000, then a head-and-tail excerpt with no file path | https://code.claude.com/docs/en/tools-reference.md |
| `CLAUDE_CODE_SHELL_PREFIX` wraps Bash tool calls, hooks, the status line and stdio MCP servers, passing the whole shell invocation as one argument; "useful for logging or auditing" | https://code.claude.com/docs/en/env-vars.md |
| A `PreToolUse` hook can rewrite a command (`updatedInput`), and permission rules are then evaluated against the rewritten one; `PostToolUse` can replace a result (`updatedToolOutput`); `PostToolUseFailure` can only add context | https://code.claude.com/docs/en/hooks.md |
| A permission rule for a runner that executes its arguments matches whatever follows it, so allowing `devbox run *` also allows `devbox run rm -rf .` | https://code.claude.com/docs/en/permissions.md |
| Sessions are kept as one JSON object a line in `~/.claude/projects/<project>/<session>.jsonl` (or under `CLAUDE_CONFIG_DIR`); the format is internal and changes between versions | https://code.claude.com/docs/en/sessions.md |
| A subagent's session is in `<session>/subagents/agent-<id>.jsonl` | https://code.claude.com/docs/en/sub-agents.md |
| Sessions are deleted after 30 days by default (`cleanupPeriodDays`), except ones started or continued in the desktop app | https://code.claude.com/docs/en/settings-reference.md |
