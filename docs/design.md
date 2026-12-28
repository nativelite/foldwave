# foldwave: an agentic terminal

> **Status:** design, 2026-09-15. Founder decisions are recorded in §11; anything
> not listed there is still a proposal. Numbers marked *measured* were
> measured this session in atrium on the founder's Windows machine. Everything
> else is a target or an assumption and says so. Facts about other projects live
> in [`prior-art.md`](prior-art.md), and about CUDA and GPU compute in
> [`compute.md`](compute.md), each with a source. Competitors across the whole
> suite (atrium + rationale + foldwave) are in
> [competitive-landscape.md](https://github.com/nativelite/ops/blob/main/roadmap/competitive-landscape.md) in nativelite/ops.
>
> A review of foldwave as built on 2026-11-16, and a proposed direction for after
> M5 (what "best" means once the §4 targets are met, experiments E7 to E16, and
> the founder decisions they need), is in [`philosophy.md`](philosophy.md). The
> founder accepted its direction, Linux first (§11 rows 23 and 24); the rest of
> it is a proposal.

## 1. The idea

A terminal built for agentic work: many agents, each producing large, fast,
structured output, watched and steered by one human. It should use the whole
machine in balance, not just one CPU thread:

- **CPU** reads and parses.
- **RAM** holds only what is hot.
- **The SSD** keeps everything.
- **The GPU** draws.

## 2. The problem

Traditional terminals assume one human reading one stream at typing speed.
Agent workloads break those assumptions:

| Failure | Why it happens | What agents do to it |
| --- | --- | --- |
| A flood locks the UI | Read, parse and draw share one loop; a slow stage stalls the rest | A test run, a `cat` of a log or a build prints megabytes in seconds |
| History is capped or eats RAM | Scrollback lives in RAM, sized in lines | An agent session produces hours of output; the part you need scrolled out long ago |
| Search is slow or absent | A linear scan of RAM scrollback, one pane at a time | "Where did any agent hit this error?" spans many panes and hours |
| A crash loses everything | Nothing persists | Long agent runs are exactly when you want a replay |
| No structure | The terminal sees a character grid | Prompts, commands, tool calls, diffs and errors are distinct things to agents |
| One noisy pane degrades all | Shared loop, no per-pane budget | Ten agents at once is the normal case |

atrium already hit several of these (§7), and fixing them there is where this
design comes from.

**What the prior art shows** (verified, [`prior-art.md`](prior-art.md)):

| Solved elsewhere | Still missing |
| --- | --- |
| Fast parsing: vectorized control-byte scans (Ghostty, kitty, Windows Terminal, `vte`) | Every surveyed terminal keeps scrollback in RAM |
| GPU drawing: glyph atlas plus damage tracking (Alacritty, Windows Terminal, kitty, Warp) | Windows Terminal saves the buffer to disk only on exit |
| Shell integration: OSC 133 (WezTerm, kitty, Windows Terminal, foot) | Ghostty compresses pages in RAM and lists unlimited scrollback as planned |

Nothing surveyed pages history to disk while running, indexes it, and queries it
across panes. That is this design's opening.

## 3. Goals and non-goals

**Goals (v1)**
- Sustain many panes of heavy output without dropping keys or frames the human is
  watching.
- History that is effectively unbounded, on disk, searchable across panes, and
  survives a crash.
- Structure: commands, outputs and agent events as addressable blocks.
- Balanced use of CPU, RAM, SSD and GPU, adapting to the machine it runs on.
- Every performance claim measured, per [standards/performance.md](https://github.com/nativelite/ops/blob/main/standards/performance.md).

**Non-goals (v1)**
- Replacing the shell or the agent CLIs. Like atrium, we host the user's own
  unmodified tools (the policy guardrails in [agent-terminal-suite.md](https://github.com/nativelite/ops/blob/main/roadmap/agent-terminal-suite.md) apply
  unchanged).
- Remote/SSH multiplexing, tabs-as-a-service, a plugin marketplace.
- Being a general-purpose GUI toolkit.

## 4. Targets (confirmed by the founder, 2026-09-15)

Reference machine (founder, confirmed 2026-09-16) — the four resources foldwave
is built to use together:

| Resource | Part |
| --- | --- |
| CPU | 16 logical cores |
| RAM | 64 GB |
| SSD | **Samsung 990 PRO 1 TB NVMe, drive `E:`** — the log lives here |
| GPU | NVIDIA RTX 3070, 8 GB |

The machine has other drives; they are not part of the target configuration and
no target is stated against them. Every target gets a reproducible benchmark
before it is claimed.

| Area | Target |
| --- | --- |
| Input latency | key echo p50 < 1 ms, p99 < 5 ms over the shell's own latency, **while** other panes flood — **measured against the full composed pipeline** (§8.0): p50 0.08 ms, p99 0.68 ms at target, +0.03 ms p99 even at 12.5× target |
| Throughput | 16 panes each emitting 1 GB/min without falling behind, visible panes ≥ 60 fps |
| Idle | ~0% CPU, no busy polling, GPU idle when nothing changes |
| History | 100 GB per session on disk; open, jump to any line, and search in < 1 s |
| Memory | a fixed, machine-derived RAM budget per pane; RAM never grows with history — **built and measured** (2026-09-29): a 1,024th of physical RAM per pane (16–256 MiB; 64 MiB here), half of it the history's byte cap; a pane host peaks at 33–43 MiB on 290-column lines coloured cell by cell, flat with 10,000 or 100,000 lines of history (§8.8) |
| Crash | after a crash or kill, every pane's history up to the last flush replays — **measured** (E6, §8.0): 9 kills, every log an exact prefix, no torn tail; **in fwterm** (2026-09-29): 16 flooding panes killed 6 times, 96 of 96 logs exact prefixes |
| Fault isolation | a crash in one part doesn't take the ship down: an agent, a pane, a parser, the indexer, the AI server or the GPU device each fail alone. The failed part restarts or rebuilds from its log within 2 s (target), and every other pane keeps running |

Where atrium stands today (*measured*, Windows, release, output timestamped on a
reader thread): key echo p50 0.4–0.6 ms against 0.1 ms for bare `cmd`, idle CPU
1–2% of a core. atrium keeps no history on disk, and nothing like the
throughput target has been measured.

### 4.1 Measured ceilings on the reference machine

*Measured 2026-09-15/16 (SSD row re-measured 2026-09-21), release builds, M0 harness and direct probes, against
the §4 aggregate target of 273 MiB/s (16 panes at 1 GB/min each). These are what
each leg does in isolation, so a plan for using them together starts from facts.*

| Leg | Ceiling | vs target |
| --- | --- | --- |
| **RAM** — `memcpy`, 1 core | 23,235 MiB/s | 85× |
| **CPU** — `vterm` full emulation, 16 threads (E4, quiet machine, 2026-09-22, span tokenizer) | **1,828.3 MiB/s**; 1,158.2 on the 6 P-cores alone, 214.0 on one P-core | **6.7×** |
| **SSD (E:)** — unbuffered write-through, 1 MiB appends, one write in flight (`fwbench disk`, 2026-09-21/22) | ≈1,800 MiB/s sustained past the SLC cache (p99 ≈1.1 ms); 4,295 MiB/s held across a 16 GiB burst inside it | **6.6×** |
| **GPU** — RTX 3070 (E1, 2026-09-24, [`compute.md`](compute.md)) | rendering unaffected by LLM inference at 92–96 % GPU and 7.3 of 8 GB VRAM; bulk scans up to 325 GiB/s, harmless in launches of ≥ 4 MiB, doubling frame p99 at 1 MiB | not a leg the §4 target leans on |
| *transport:* headless pipe, 16 panes | ≥ 1854 MiB/s | 6.8× (a floor, §8.9) |
| *transport:* ConPTY via the built-in `conhost.exe`, 16 panes | 139–145 MiB/s | **0.51× — misses** |
| *transport:* ConPTY via OpenConsole 1.24 (E2, 2026-09-22), 16 panes | **433–444 MiB/s** | **1.6×** |

**What this says about the architecture:**

- **The §4 targets are reachable with room to spare.** With agents headless,
  every leg clears 273 MiB/s: the SSD by 6.6× (sustained), the CPU by 6.7×.
  ConPTY misses outright.
- **There is no single binding leg any more.** After the span tokenizer
  (`nativelite-ansi` 0.4.0, `nativelite-vterm` 0.5.3), the three working legs
  land within 3 % of each other: CPU 1,828 MiB/s, SSD ≈1,800 sustained, pipe
  transport ≥ 1,854. RAM is never a constraint. A plan that needs more than
  ~1.8 GiB/s has to move *every* leg, not one.
  - Three earlier framings were wrong and are recorded so they are not
    repeated: "CPU and SSD are the binding pair" (from the discredited
    479 MiB/s SSD figure, corrected 2026-09-21); the first E4 run's low CPU
    numbers, taken while a browser used ~1.1 cores (corrected 2026-09-22); and
    "CPU parsing is the binding leg", true only while the tokenizer allocated
    a token per token (corrected the same day, below).
- **This quantifies §8.7b's index-construction offload.** 723 MiB/s is *parsing
  alone*, with all 16 threads busy. A background indexer would compete for
  exactly those cores. Moving it to a GPU measured at 0% utilization is now the
  only place that work can go without taking cores from parsing.
- **Parsing scales sublinearly:** 111 MiB/s on one thread, 723 on sixteen — 6.5×
  for 16× the threads, per-thread falling from 111 to 45 MiB/s. Budget cores
  accordingly; do not assume linear fan-out.
- **The SSD is not a binding leg; the earlier 479 MiB/s was an artifact.** The
  first probe (2026-09-16: buffered append, `fsync` every 16 MiB) reported
  479 MiB/s and was wrongly treated as the drive's ceiling. `fwbench disk`
  measures the log writer's own pattern: unbuffered write-through
  (`FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH`, each write durable when it
  returns, no page cache, no flush). Measured on E: on 2026-09-21, release build,
  machine quiet, 2 GiB per pattern, 3 runs per cell, p50/p90/p99 over every
  write (2,048 samples at 1 MiB):

  | pattern | SLC cache fresh | sustained, cache exhausted (≈140 GiB written) |
  | --- | --- | --- |
  | buffered + `fsync`/16 MiB (control) | 1,345 MiB/s, fsync p50 5.9 ms | — |
  | write-through, 1 MiB, qd1 | **3,477 MiB/s**, p99 0.77 ms | **1,670–1,820 MiB/s**, p50 0.5 ms, p99 ≈1.1 ms |
  | write-through, 1 MiB, qd8–32 | 4,581 MiB/s at qd8 | 1,890–2,050 MiB/s, **p99 17–470 ms** |
  | write-through, 256 KiB, qd1 | 2,100–2,300 MiB/s | 1,370–1,630 MiB/s, p99 0.33 ms |
  | write-through, 4 MiB, qd1 | — | 1,480–2,150 MiB/s, p99 ≈2.5 ms |

  What this means:
  - **One write in flight is the right design.** Once the cache is gone, qd1
    gets within ≈10 % of the deepest queue. Deeper queues add almost no
    throughput and multiply tail latency 15–400×. The log writer needs no I/O
    queue.
  - **Plan on the sustained figure, not the cache figure.** 1,750 MiB/s is
    6.4× the target. The SLC figures hold only for bursts of a few tens of GiB.
  - **The trap: NTFS compression.** `E:\` has the NTFS *compressed* attribute
    set, and new directories inherit it, twice catching this harness out. On a
    compressed directory the same code measured 47–61 MiB/s (qd1), 89–108
    (qd8) and 100–143 (control); an independent .NET write-through probe
    agreed at 51 MiB/s. Compression costs **≈35× on durable writes**. Whether
    the 2026-09-16 probe hit the same attribute was **not verified**.
  - **Compression costs reads too** (`fwbench read`, 2026-09-22, 4 GiB probe,
    48 GiB written first to evict the page cache, so the reads are cold):

    | Pass | Compressed | Uncompressed |
    | --- | --- | --- |
    | cold, unbuffered | **535.4 MiB/s** (p50 2.41 ms) | **2,406.2 MiB/s** (p50 0.37 ms) |
    | warm, buffered | 8,522.9 (served from RAM) | 2,287.8 |
    | CPU seconds per GiB | 0.08 | 0.07 |

    So a compressed log reads back **4.5× slower** and with a **6.5× worse
    per-read latency** — history replay, search and checkpoint rebuilds all pay
    it. The CPU cost is small; the throughput cost is not. Warm figures are
    RAM, not the drive, and are reported only as a ceiling.
  - **What compression buys on this drive, measured with `compact /s`:**
    SteamLibrary 414.9 → 400.6 GB (3 %), XboxGames 286.1 → 283.3 (1 %),
    WindowsApps 284.4 → 281.6 (1 %), `E:\ai` 85.1 → 70.6 (17 %). Game and
    store content is already compressed, so squeezing it again returns almost
    nothing. **Verdict: the log directory must be uncompressed, and the
    drive-wide attribute is a bad trade** — ~30 GB saved on a 914 GB drive
    against 35× writes and 4.5× reads. The log writer should still refuse, or
    warn, on a compressed directory; `fwbench read` reads the attribute the
    same way (`FILE_ATTRIBUTE_COMPRESSED`).
  - **§8.0 is now stale.** It is built on ingest being SSD-bound at 479 MiB/s,
    and that is no longer true. The SSD has more headroom than any leg except
    RAM, and CPU parsing (723 MiB/s) is the binding leg. To be revised with the
    founder.
- **Ignore buffered write figures.** Every drive tested reported ≈3.6 GB/s
  buffered, because that is the OS page cache, not the device. Only durable
  (`fsync`) figures are real.
- **These are ceilings measured alone; how they compose is §8.0.** Used naively
  they do not add up. The pattern that keeps parsing off the ingest path — and
  the core budget that follows from it — is derived there.

## 5. Principles

1. **Nothing slow on the input or render path.** Every blocking source gets its
   own thread and wakes the loop the moment something arrives. (Learned in atrium,
   measured: screen writes, size queries and a file scan each froze or delayed
   the loop.)
2. **Bounded queues; skip ahead, never replay.** When a consumer falls behind,
   drop and resync from the source of truth. Replaying stale frames made a
   resumed terminal scroll old output for 5+ seconds (*measured*).
3. **The log is the truth; RAM is a cache; the screen is a view.** Any pane's
   screen can be rebuilt from its log plus a checkpoint.
4. **Adapt to the machine.** Budgets come from what is free, not from constants
   (atrium's memory guard and compile pool are the pattern).
5. **Measure against the baseline**, with timestamps taken where data arrives
   (a harness that sleeps adds its own latency: we measured 1.6 ms "bare cmd"
   that was really 0.1 ms).
6. **One concern per package.** The engine is a set of crates, each useful alone.

## 6. Build vs. reuse

**Founder direction (2026-09-15):** don't reinvent the wheel where it isn't
needed, but question whether the existing way is the best way. Take inspiration
from good open-source projects and make it our own. Much of the prior art is
genuinely open source, and AI makes studying, porting and optimizing it cheap.

The binding rule is now in [standards/zero-dependency.md](https://github.com/nativelite/ops/blob/main/standards/zero-dependency.md) ("Reusing open-source
work"):
- **Inspiration is the default:** study the design, write our own code. No
  licence notice is needed.
- **Copying or closely translating substantial code** keeps the original
  notice. MIT requires it too, so a `THIRD-PARTY-NOTICES.md` entry is the cost.

How that fits the org's non-negotiables:

- **Zero third-party *runtime dependencies* still holds.** Reuse is inspiration
  or porting into our own crate, never a crates.io dependency. The shipped
  artifact stays nativelite code plus std.
- **Licenses decide what is reusable.** Our libraries are MIT.
  - MIT code ports cleanly, with attribution: Ghostty, WezTerm, Windows
    Terminal, foot, Rio, xterm.js, and `vte`, which is dual MIT/Apache.
  - Apache-2.0-only code (Alacritty, Contour) keeps its own terms and NOTICE
    wherever it lands, so a crate built from it isn't pure MIT.
  - GPL/AGPL code (kitty, Zed's terminal crate, most of Warp) is for reading
    ideas only, never copying.
  - Per-project licenses, with sources, are in [`prior-art.md`](prior-art.md).
- **Reused code must also be rewritten on std.** The fastest parsers get their
  speed from dependencies: Highway and simdutf (Ghostty), memchr (`vte`, Rio). We
  port the technique, not the dependency.
- **Every component gets a short decision record** before it is built:

  | Question | Answer required |
  | --- | --- |
  | What exists? | The best 1–3 implementations, with license and source |
  | Is it the best way? | Measured or reasoned weakness for *our* workload (many panes, huge history, agents) |
  | Decision | **Inspiration** (our own code, the default), **port** (keeps the source's notice), **port and improve** (say what), or **reimplement** (say why reuse loses) |
  | Proof | The benchmark or test that shows the decision was right |

The rule is in [standards/zero-dependency.md](https://github.com/nativelite/ops/blob/main/standards/zero-dependency.md) ("Reusing open-source work"),
added on the founder's direction (§11).

## 7. What we start from

Org crates, all zero-dependency and already in production in atrium:

| Crate | Gives us | Gap for this design |
| --- | --- | --- |
| `pty-rs` | ConPTY/POSIX pty, `spawn_suspended`, blocking `PtyReader` for reader threads | none known for v1 |
| `rawterm-rs` | raw input, `Terminal::input()` for an input thread, `size()` from any thread | a GUI terminal takes input from its window instead; still useful for the TUI host |
| `ansi-rs` | VT parser, `Screen` grid, screen diff | the parser is byte-at-a-time; `Cell` stores `char` plus a full `Style` per cell |
| `vterm-rs` | VT100 emulator over `ansi::Screen` | **no scrollback**; synchronized output copies the whole screen per update |
| `uwidth` | grapheme and width tables | none known |
| `agsess`, `abus` | agent session status, board + bus | the block/event layer builds on these |
| atrium | resource governance (session job/cgroup, memory guard, compile pool), event-driven loop, non-blocking screen queue | it renders through a host terminal; this design owns its window |

Lessons carried over from atrium (each *measured* this session):

| Lesson | Measured |
| --- | --- |
| The agent-status refresh walked all history every second | 12% idle CPU, 170 ms p90 key echo; fixed to 1.4% / 7.5 ms |
| Per-pane timed reads | 65 ms key echo median at 8 panes; event-driven readers brought it to ~0.5 ms |
| A terminal that stops reading froze the loop | on Windows the size query blocked 63 s |
| Windows console input stalls with its output | when the host stops draining output, keys stop too, so a Windows design must keep ConPTY output drained at all times |
| Paused spawn into a job | a pane's children can't escape the memory limit |

## 8. Architecture

```text
            ┌──────────────── resource governor (budgets, pressure, frame pacing) ───────────────┐
            │                                                                                      │
 agent CLI ─► pty reader thread ─► parse worker ─► pane state (RAM: screen + hot tail)
  (per pane)        │                   │                 │
                    │                   │                 ├─► renderer (GPU): glyph atlas, damaged rows only
                    ▼                   ▼                 │
              pane log (SSD) ◄── block/semantic marks     └─► search / block queries
              append-only raw bytes, line index, checkpoints
                    │
                    └─► indexer (background): full-text + marks, across panes
```

### 8.0 How the four legs compose

*§4.1 measures each leg **alone**. This section is the pattern that uses them
**together**: what runs where, what is allowed to block what, and what the whole
thing costs at the §4 target of 273 MiB/s (16 panes, 17.1 MiB/s each). Every
constant below is a measured §4.1 number; everything derived from them is marked
**derived**, and every assumption is marked **unmeasured**. Nothing here has been
measured in composition yet — experiments E4 and E5 below are exactly that.*

**The invariant the rest of this section falls out of:**

> **The log is the truth. Screens, indexes and frames are caches of it.**

A screen can be rebuilt from a checkpoint plus log bytes. An index can be rebuilt
by re-reading segments. A frame can be drawn again. None of the three is
load-bearing for correctness, so each may be delayed, degraded or dropped
independently — and **no derived stage may ever block ingest.** That single rule
is what turns four legs into a pipeline instead of a chain.

**1. The ingest path is two legs, and neither of them is the CPU.**

A byte is safe once it is in RAM and on its way to the log. Parsing is not on
that path (§8.1: raw bytes are logged *before* parsing), so the ingest ceiling is
the slowest of the legs that *are* on it:

| Ingest leg | Ceiling | vs 273 MiB/s |
| --- | --- | --- |
| headless pipe transport | ≥ 1854 MiB/s | 6.8× |
| RAM, one copy into a slab | 23,235 MiB/s | 85× |
| **SSD, unbuffered write-through appends** | **≈1,800 MiB/s sustained** (4,295 inside the SLC cache) | **6.6×** |

**Ingest is SSD-bound at ≈1,800 MiB/s, 6.6× the target.** Parsing does not
appear in the bound at all: it is not on the path. *(Until 2026-09-21 this read
"SSD-bound at 479 MiB/s"; that figure was a buffered-plus-`fsync` probe, and a
compressed directory, not the drive — §4.1.)*

E5 then ran the whole pipeline rather than reasoning about it: **16 panes
logging, parsing and scanning at once reached 1,312–2,429 MiB/s**, and at the
target rate the machine was ~92 % idle. The composition holds.

**2. Fan-out is free, so every consumer reads the same bytes.**

Parsing, log writing, indexing and rendering all read the *same* slab; nothing is
copied twice. Three concurrent consumers at target cost 819 MiB/s of read
bandwidth — **3.5 % of a single core's memcpy rate** (**derived**). RAM is not a
stage in the pipeline, it is the place the other three legs meet, and adding a
consumer is nearly free. RAM is the only leg with orders of magnitude to spare
(85×), and this is what we spend that headroom on.

**3. The CPU parses what is *observed*, not what *arrives*.**

§8.2 already says hidden panes keep no live screen. Priced out, that is the
largest single lever in the design (**derived**, 16 panes at target, 4 visible):

| Panes | Bytes/s | Work | CPU |
| --- | --- | --- | --- |
| 4 visible | 68.3 MiB/s | full VT parse | **a third of a core** at the measured 208–214 MiB/s single-thread rate (E4, span tokenizer) |
| 12 hidden | 204.8 MiB/s | structural scan only — line starts, marks | ~12–14 % of a core at the measured 1.4–1.75 GiB/s scan (E4, 2026-09-21) |

**foldwave never parses 273 MiB/s, so the parse ceiling never binds.** We parse
the visible fraction, which at 4 visible panes fits in a third of a core rather
than the 1.3 cores that full-parsing every pane would demand. E5 measured the
whole composed load at **≈1.3 of 16 cores** at target — §8.0's predicted ≈3 was
pessimistic by about 2×.

**4. Checkpoint interval is the knob between pane-switch latency and write
amplification.**

The cost of not parsing a hidden pane is paid when someone looks at it: rebuild
from the last checkpoint by replaying log bytes. For checkpoint interval `I` and
the measured single-thread parse rate `p` = 208 MiB/s (E4, span tokenizer),
rebuild ≈ `I / p`, so holding a pane switch to one 60 Hz frame gives
(**derived**):

`I ≤ 16 ms × 208 MiB/s` → **checkpoint every ≈3.3 MiB of pane output**, which at
17.1 MiB/s per pane is one checkpoint per ≈104 ms.

That is paid for in log traffic: at an **unmeasured** checkpoint size of 200 KiB
it is 11 % write amplification, taking the log from 273 to ≈303 MiB/s — still
inside the 479 MiB/s ceiling. Both constants in that trade are unmeasured, so the
governor (§8.8) owns the interval and adapts it. The formula, not the number, is
the design.

**5. The GPU is never on the ingest path.**

Everything placed on the GPU in §8.7b — index construction, bulk scans, damage
passes — is re-derivable from the log and latency-tolerant. So a GPU stall (TDR,
contention with rendering, a driver reset, §8.8a) degrades search or a frame; it
can never stall ingest or lose a byte. This is a placement *rule*, not just a
list: **work moves to the GPU only if losing the GPU entirely would cost nothing
but time.**

**6. The composed budget at the §4 target.**

Every stage on its own threads and its own queue, nothing ever waiting on a
device it does not own (**derived** — and the thing E5 exists to check):

| Stage | Threads | Cost at 273 MiB/s |
| --- | --- | --- |
| pane readers | 16, blocking | a few % of one core in total (the copy is 1.2 %; syscall overhead **unmeasured**) |
| log writer | per pane | 2.3 % of pane time (E5, measured) |
| parse, visible panes | 1–2 | 3.2 % of pane time, ~68 MiB/s (E5) |
| structural scan, hidden panes | shared | 2.0 % of pane time (E5) |
| renderer | 1 | GPU-bound |
| indexer | GPU, or deferred | 0 on the CPU when offloaded (E1) |

**Predicted ≈3 of 16 logical cores at full target load; E5 measured ≈1.3.**
That is §8.7b's rule — *foldwave adds near-zero CPU to a machine the agents have
already taken* — now measured rather than derived: at the target rate the
composed pipeline leaves the machine ~92 % idle.

**7. Backpressure is a choice of which cache to let go stale.**

The shed order in §8.8 is not a list of tricks, it is this invariant applied.
Each step drops a *cache*, never the truth, in increasing order of what the user
notices: hidden-pane screens, then index construction, then background frame
rates, then flush cadence, then parse workers. Ingest and the focused pane's
input are never traded — the first is correctness, the second is the product.

**What this was, before E5.** The composition above was arithmetic over six
numbers measured in isolation; E5 (below) has since run it. Legs that do not interfere on paper routinely interfere in
practice: the page cache, the memory controller and the Windows scheduler all get
a vote. Two experiments settle it, and E4 feeds E5's parameters.

**Experiment E4: the parse budget (part of M0).** §4.1 measured parsing at 1
thread and at 16; §8.0 interpolates between them.

| Step | Measure |
| --- | --- |
| Scaling curve | full VT parse at 1, 2, 4, 6, 8, 12, 16 threads — locate the knee, since the budget above assumes near-single-thread efficiency at 1–2 threads |
| Structural scan | the hidden-pane path (line starts + marks, no state machine) in MiB/s per core — assumed ≥1 GiB/s above, never measured |
| Checkpoint | serialized screen + parser state: its size in bytes, and the wall time to rebuild a screen from a checkpoint plus `I` bytes of log |

Output: the real constants behind points 3 and 4, and therefore whether one core
really does cover visible-pane parsing.

**E4 result (re-measured 2026-09-22 on a quiet machine; supersedes the
2026-09-21 run).** Release build, `fwbench parse` and `fwbench gpu`, 64 MiB of
the harness's agent-like output per pane, fed 64 KiB at a time, 5 timed reps
after a warm-up. Core placement was set with `start /affinity`: `0x555` is one
thread per P-core, `0xFFF` P-cores plus their hyper-threads, `0xFFFF`
everything.

*Machine state.* The founder closed the browser and paused Google Drive first.
The noisy-run guard (`crates/fwbench/src/noise.rs`) reported **0.16–0.27 cores** used outside fwbench
during these runs, of which **0.09–0.14 was the Claude Code session driving
them**; the rest was Samsung Magician, the Intel graphics service, Windows
Terminal and Google Drive at 0.01–0.04 each. The first run of these same
benchmarks, on 2026-09-21, was taken while a browser burned ~1.1 cores, and it
measured **25–50 % low**. Those numbers are gone; these replace them.

*The split, one thread on a P-core:*

| Stage | Median MiB/s | Share of full emulation time |
| --- | --- | --- |
| `vterm` full emulation (tokenize + apply to screen) | **208.2** | 100 % |
| `ansi::Parser::feed` tokenize, one heap token per token | 307.1 | 68 % |
| `ansi::Parser::feed_with` tokenize, borrowed spans | 858.6 | 24 % |
| The state machine alone ([`fsm.rs`](../crates/fwbench/src/fsm.rs) table) | 555.7 | 37 % |
| All 11 start states in lockstep (enumerative, no shortcut) | 389.9 | 53 % |
| Structural scan, hidden-pane path (lines + OSC 133) | 1,833.4 | 11 % |

*(Measured after `vterm` adopted spans. The convergence table below is the
earlier run of the same day; it is deterministic and unaffected.)*

- **Removing per-token allocation was worth 1.76× on full emulation, and it
  shipped.** `nativelite-ansi` 0.4.0 added `Parser::feed_with`: the same state
  machine handing a closure borrowed events (text runs point into the caller's
  buffer, sequence payloads into reused scratch), plus `Utf8Decoder` for
  consumers that want `str`. `nativelite-vterm` 0.5.3 consumes it.
  - Emulation **120.6 → 208–212 MiB/s**; on six P-cores 623.8 → 1,158.2; on
    all 16 logical CPUs 924.8 → **1,828.3**.
  - Tokenizing alone is 858.6 MiB/s with spans against 307.1 with owned
    tokens, and beats the bare table-driven machine (555.7) because a text run
    costs nothing per byte beyond its range check.
  - The owned `feed` got faster too (192.5 → 307.1): it is now a thin adapter
    over the same machine, and sequence scratch is reused rather than
    reallocated.
  - Neither crate's public API changed. `vterm`'s 60 behaviour tests and
    atrium's 812 tests pass untouched, so atrium inherits the speedup without
    a code change.
- **Screen apply is now the larger half: ≈76 % of emulation time** (208.2 of a
  possible 858.6 if tokenizing were free). The next parser-side win is
  therefore in `Screen`, not in tokenizing — or in not applying at all, which
  is what §8.0's hidden-pane path already does.
- **The hidden-pane scan runs at 1.8 GiB/s per core,** comfortably above the
  ≥1 GiB/s the §8.0 budget assumed.
- **Core placement matters more than any tuning here:** the same single thread
  measured 125.5 MiB/s on a P-core, 100.4 on CPU 0 (which also takes the
  machine's interrupts) and 55.4 on an E-core.

*Scaling, full emulation, one pane per thread, aggregate median MiB/s:*

| Threads | P-cores only (`0x555`) | P + HT (`0xFFF`) | All 16 (`0xFFFF`) |
| --- | --- | --- | --- |
| 1 | 125.5 | 125.6 | 127.2 |
| 2 | 232.1 | 232.2 | 229.8 |
| 4 | **436.3** | 411.4 | 412.4 |
| 6 | **623.8** | 544.3 | 544.5 |
| 8 | — | 628.8 | 666.6 |
| 12 | — | 743.0 | 801.4 |
| 16 | — | — | **924.8** |

- **Parsing clears the §4 target on two P-cores** (232 MiB/s ≈ 0.85× target)
  and beats it on four (436 MiB/s, 1.6×). The whole machine reaches
  **924.8 MiB/s, 3.4× target** — above the 723 MiB/s §4.1 recorded on
  2026-09-16 and 51 % above the noisy 2026-09-21 run.
- **Six threads pinned to the six P-cores (623.8) beat eight threads spread
  over P-cores and hyper-threads (628.8) at three quarters of the thread
  count,** and beat six unpinned threads by 15 %. Pin parser threads to
  P-cores, then spill.
- **Hyper-threads and E-cores earn their keep only once the P-cores are full:**
  12 threads add 128 MiB/s over 8, and 16 add 123 over 12, against ~110 MiB/s
  for each of the first four P-core threads.
- Scaling is smooth and monotonic in every column, unlike the noisy run.
  Per-thread efficiency falls from 125.5 (1 thread) to 104.0 (6 P-cores) to
  57.8 (all 16).

*The GPU fit.* The workload was sampled at 10,000 chunk boundaries. From each
of the 11 start states, the table counts the bytes needed to reach the state
the true (ground) trajectory is in, within a 64 KiB chunk. These figures are
deterministic and unchanged from the 2026-09-21 run.

| Start state | Converged | p50 / p99 / max bytes | Never |
| --- | --- | --- | --- |
| Ground, UTF-8 (3 states) | 100 % | 0–1 / 1 / 1 | 0 |
| Escape | 98.6 % | 1 / 6 / 8 | 141 |
| EscapeIntermediate | 100 % | 1 / 6 / 8 | 0 |
| Csi | 100 % | 1 / 10 / 18 | 0 |
| Osc, OscEsc, Str, StrEsc | 0 % | — | 10,000 |

In the true stream, 96.56 % of byte offsets are in ground, 2.46 % in CSI and
0.98 % in escape. None fall in a string, because the workload contains no OSC
or DCS strings.

- **Parallel tokenizing fits.** Every non-string start state rejoins ground
  within 18 bytes. A chunk parsed from an unknown state therefore costs one
  pass plus at most 18 bytes of extra work per state.
- **The exception is string states**, and the fix is cheap. A string absorbs
  plain text until BEL or `ESC \`, so it never converges. The 141 escape
  misses are the same case: the byte after the boundary was `]`, `P`, `X`,
  `^` or `_`, which opens a string. Carry a "string open" flag through each
  chunk with a terminator scan (1.8 GiB/s), then parse each chunk from ground.
  The enumerative lockstep, which needs no convergence shortcut at all, still
  runs at 383.3 MiB/s, 68 % of the single trajectory.
- **Transfer is not the obstacle.** `fwbench gpu` (RTX 3070, PCIe 4.0 x16, CUDA
  Driver API, 2 s warm-up, 200 copies per cell):

  | Copy | Pinned host memory | Pageable |
  | --- | --- | --- |
  | 64 KiB | 4.9 GiB/s, 12 µs p50 | 4.0 GiB/s |
  | 1 MiB | 18.5 GiB/s H2D, 20.1 D2H, 53 µs p50 | 10.9 / 8.8 GiB/s |
  | 16 MiB | 22.5 / 24.2 GiB/s | 11.7 / 9.9 GiB/s |
  | 64 MiB | 22.6 / 24.3 GiB/s | 10.1 GiB/s |

  At the §4 target, 273 MiB/s in 1 MiB pinned batches keeps the link busy
  ≈1.4 % of the time, and a 1 MiB copy (53 µs) costs 0.6 % of parsing that MiB
  on one P-core (≈8.1 ms). §8.7b's "transfer alone would exceed the parse
  cost" is wrong for throughput by more than 100×.

**What E4 says.** Tokenizing is data-parallel enough for a GPU and cheap to
ship to it, but the CPU is no longer short of headroom: 924.8 MiB/s is 3.4×
the target, and a non-allocating tokenizer should lift the per-core figure
further. So the GPU case now rests on *giving cores back to the agents*
(§8.7b's actual goal), not on reaching the target. Applying tokens to the
screen (≈40 %) stays sequential per pane on the CPU. Still unmeasured: a real
GPU tokenizer kernel end to end (the next spike), and checkpoint size and
rebuild time (`vterm` has no checkpoint yet).

**Experiment E5: the composed pipeline (part of M0).** The first measurement of
the legs *running together* instead of one at a time.

| Step | Measure |
| --- | --- |
| Composed rate | read + log + parse + scan concurrently, 16 panes, flat out and paced at the target: where it breaks, and which leg breaks first |
| Interference | each leg's solo rate re-measured while the others run — how much of §4.1 survives composition |
| **One log stream or sixteen** | §8.4 specifies a log *per pane*, but the 479 MiB/s optimum was measured on **one** sequential stream with a single `fsync` cadence. Sixteen interleaved streams with sixteen cadences is unmeasured and may be far worse. Measure both; if a single device-level log with pane-tagged records wins, §8.4 changes, and per-pane line indexes and checkpoints stay separate files |
| Latency under load | key-echo p50/p99 and pane-switch time while all of the above runs, against the §4 targets |

**E5 result (measured 2026-09-22, quiet machine, release build, `fwbench
compose`).** 16 panes, 4 visible and 12 hidden, agent-like bytes pushed through
log → parse-or-scan concurrently, logs on E:, 1 MiB write-through writes. The
sources are pre-generated, so this measures the pipeline and not the generator
([`flood`](../crates/fwbench/src/flood.rs) covers the transport leg).

*Composed rate, flat out:*

| Log layout | 16 × 256 MiB (4 GiB) | 16 × 1 GiB (16 GiB) | 16 × 2 GiB (32 GiB) |
| --- | --- | --- | --- |
| none (control) | 2,859.1 MiB/s | — | — |
| one file per pane | 1,724.2 | 2,429.5 / 1,312.2 | 2,163.4 |
| one device-level log | 2,092.5 | 2,135.9 / 1,431.7 | 1,464.6 |

- **The composed pipeline clears the §4 target by 5–9×.** Every run with a
  durable log landed between 1,312 and 2,429 MiB/s against 273 MiB/s. §8.0's
  arithmetic said ingest would be the bound; composition did not break it.
- **Logging is what the pipeline spends its time on** — 43–80 % of pane time
  with a log, against 72 % on parsing and 28 % on scanning with logging off.
- **The legs survive composition.** With logging off, a visible pane parsed at
  179.7–187.9 MiB/s while 15 other panes ran, against 208–214 MiB/s solo
  (E4): **≈87 % survives**. Hidden panes scanned at 1,284–1,519 MiB/s each
  against 1,833 solo (≈75 %).

*At the §4 target rate (paced to 273 MiB/s aggregate, 16 × 256 MiB):*

| Log layout | achieved | log write p50 / p99 | pane time working |
| --- | --- | --- | --- |
| one file per pane | 272.7 MiB/s | 0.93 ms / 5.52 ms | **8.1 %** |
| one device-level log | 272.7 MiB/s | 1.15 ms / 11.15 ms | 7.0 % |

- **At the target the machine is ~92 % idle.** The whole composed load — 16
  panes logging durably, 4 parsed, 12 scanned — costs **≈1.3 of 16 logical
  cores**, against §8.0's predicted ≈3. §8.0's budget was pessimistic by
  about 2×.

*One log or sixteen (§8.4's open question):* **no decisive winner, and drive
state matters more than layout.** Running both twice in alternating order, the
first run of a pair beat the second whichever layout it used (per-pane 2,429
then single 2,136 with the SLC cache fresh; single 1,432 then per-pane 1,312
once it was exhausted). The spread between layouts, ≤ 21 %, is inside the
spread the drive's own cache state produces, so this experiment cannot
separate them on throughput.

- **Per-pane logs do win on write latency at the target rate** (p99 5.52 ms
  against 11.15 ms), which is the figure the §4 latency target cares about,
  because a device-level log serializes every pane's append through one
  handle.
- **Decision: keep §8.4's log per pane.** It is not measurably slower, it has
  the better tail, and it keeps retention, per-pane indexes and checkpoints
  simple. Revisit only with a protocol that preconditions the drive between
  runs.
- The device-level variant carries one [`SECTOR`] header per write to keep
  payloads aligned (0.4 % at 1 MiB writes); that overhead is not what decides
  the comparison.

**Latency under the composed load (measured 2026-09-22, `fwbench compose
--echo`).** E5's last row. Key echo through `cmd` (ConPTY, 25 ms between
keys) was measured idle, then again while the full pipeline ran in the same
process: 16 panes logging to E:, 4 parsed, 12 scanned.

| Load | Keys | Idle p50 / p99 | Under load p50 / p99 | Added p50 / p99 |
| --- | --- | --- | --- | --- |
| paced at the 273 MiB/s target | 1,000 | 0.13 / 4.37 ms | **0.08 / 0.68 ms** | −0.05 / −3.68 ms |
| flat out, 3,405 MiB/s (12.5× target) | 600 | 0.15 / 0.88 ms | **0.10 / 0.90 ms** | −0.06 / +0.03 ms |
| paced at target, four 200-key runs | 200 each | p99 0.71–4.40 ms | p99 0.60–0.97 ms | p99 −3.75 to +0.26 ms |
| flat out, two 200-key runs | 200 each | p99 0.69–1.61 ms | p99 1.09–6.20 ms | p99 +0.40 / +4.59 ms |

- **The composed pipeline does not touch input latency.** At the target rate
  a key echoes in 0.08 ms at the median and 0.68 ms at p99 — against §4's
  limits of 1 ms and 5 ms *over* the shell's own latency — and even running
  flat out at 12.5× the target the added p99 is 0.03 ms. Every run, all ten,
  met both limits. Not one key was lost.
- **p99 needs more than 200 samples.** At 200 keys p99 is the second-worst
  keystroke, and the idle baseline alone swung 0.69–4.40 ms between runs. One
  200-key flat-out run showed +4.59 ms; the 600-key run under heavier load
  showed +0.03 ms. The 600- and 1,000-key rows are the result; the 200-key
  rows show the spread.
- **The idle tail is often worse than the loaded one** (4.37 ms idle vs 0.68
  loaded at 1,000 keys). The likely cause is CPU power states — an idle core
  sleeps deeper and wakes slower, a loaded one stays awake — but that is
  **unverified**. If it holds, foldwave's worst input latency is on a quiet
  machine, not a busy one.
- **What this is not:** foldwave's own input path, which does not exist yet.
  It is a real shell behind ConPTY, echoing while the pipeline competes for
  the same machine and the same process. Pane-switch time is E6's rebuild
  figure (15.2–15.6 ms from 3.3 MiB).

**E6 result: crash and replay (measured 2026-09-22, `fwbench replay`).** §4
promises that after a crash "every pane's history up to the last flush
replays"; nothing had tested it. The harness spawns a writer that appends a
*seeded* stream to a log on E: (unbuffered write-through, §8.4's pattern),
kills it with `TerminateProcess` — no unwinding, no flush, no destructors —
then checks the file byte for byte against the stream that produced it and
rebuilds a screen from it.

| Kills | Appends | Durable after the kill | Log an exact prefix? | Torn tail |
| --- | --- | --- | --- | --- |
| 9, from 20 ms to 1.5 s of writing | 256 KiB and 1 MiB | 44 MiB – 4.8 GiB | **yes, every time** | **none, every time** |

- **Write-through delivers what it promises.** A killed writer leaves whole
  appends or nothing: no partial record, no reordering, no corruption at the
  tail. That is the property the log's crash story rests on, and it is now
  measured rather than assumed.
- **Replaying the log runs at 186–220 MiB/s**, the `vterm` emulation rate, as
  expected: replay *is* parsing.
- **A pane rebuild from 3.3 MiB of log takes 15.2–15.6 ms**, inside a 60 Hz
  frame (16.7 ms) but with only ~9 % to spare. §8.0's checkpoint formula is
  confirmed (3.3 MiB / 15.2 ms = 217 MiB/s, the measured parse rate), but the
  interval it produces has no margin. **Proposal: checkpoint every ≈2 MiB**
  (≈10 ms rebuild, 40 % margin) until the governor tunes it from measured
  rebuild latency.
- **What this does not test: power loss.** `TerminateProcess` kills the
  process, not the drive. Write-through with no buffering asks the device to
  persist each write before returning, but the 990 PRO is a consumer drive
  with no power-loss protection, so a real power cut could still lose what sat
  in its volatile cache. Testing that needs hardware we do not have.
- **Concurrent, in fwterm itself (2026-09-29, `fwbench logcheck`).** 16
  isolated panes, pipe lane, each running `fwbench --emit` (4 GiB), logging
  to E:; fwterm killed with `TerminateProcess` after 2, 3, 5, 10, 12 and 20 s.
  `fwbench logcheck` reads every pane's generations in order and compares
  them byte for byte with the seeded stream.

  | Kill after | Durable | Exact prefixes |
  | --- | --- | --- |
  | 2 s | 5.0 GiB | 16 of 16 |
  | 3 s | 2.1 GiB | 16 of 16 |
  | 5 s | 5.3 GiB | 16 of 16 |
  | 10 s | 11.0 GiB | 16 of 16 |
  | 12 s | 12.6 GiB | 16 of 16 |
  | 20 s | 17.1 GiB | 16 of 16 |

  Every log is an exact prefix, across generation roll-overs (up to 5 per
  pane). The pane hosts outlived the window: they left only when they
  noticed their pipe had broken, and kept flooding meanwhile. Each host is
  now in a kill-on-close job the window owns, so the window's death ends
  them however it dies. They still take 0.1 s (a 2 s flood) to 3 s (20 s) to
  go: a process cannot finish terminating while its write-through writes
  are in flight, and the disk queue is deep by then. Before the job,
  2.7–9.3 s. Durable totals above include what hosts wrote in that time.
- **Still untested:** replay of a device-level log, which would have to
  demultiplex pane-tagged records; it matters only if §8.4's per-pane
  decision is revisited.

**What E5 settles.** §8.0 is no longer a proposal with arithmetic behind it:
the legs compose, the pipeline runs 5–9× the target flat out, and at the target
it leaves ~92 % of the machine idle. Two things it does not cover: key-echo
latency and pane-switch time under this load (the `combined` mode measures echo
against a flood, but not against the full ingest pipeline), and a log that
survives a crash — E5 writes durably but never reads back or replays.

### 8.1 I/O (CPU)
- One blocking reader thread per pane (`PtyReader`), a bounded inbox, one wake
  signal to the core. This is atrium's `events.rs`, proven.
- Raw bytes are appended to the pane log **before** parsing, so a parser bug or
  a crash never loses output.

### 8.2 Parsing (CPU)
- A VT state machine with a **fast path for plain text**: find the next escape
  or control byte a word or block at a time, and copy printable runs in bulk.
  Portable SIMD is not in stable std, so candidates are word-at-a-time (SWAR)
  tricks in plain Rust, and `std::arch` intrinsics behind runtime feature
  detection. Decide by benchmark.
- This is the technique every fast parser in the survey converges on:
  - scan for ESC/C0 bytes vectorized
  - bulk-decode the plain-text run
  - enter the state machine only at control bytes

  Sources in `prior-art.md`. Ours must do it on std alone.
- Parsing runs on worker threads, never the render thread. kitty does the same
  (parsing on a separate thread from rendering).
- **Hidden panes don't need a live screen.** They log and index; their screen is
  rebuilt from the last checkpoint plus the log tail when shown. This is the
  largest single saving with many agents.
  *Built differently (2026-09-24, §8.8):* an unparsed pane takes no
  checkpoints, so its emulator is kept frozen and fed the log when shown.
- Prior art to evaluate for port-or-improve: see `prior-art.md` (parsers).

### 8.3 Memory model (RAM)
- Per pane: the visible screen plus a **hot tail** of recent lines, sized by a
  budget from the governor.
- Compact line storage: text as UTF-8 bytes plus runs of attributes (not a
  full style per cell); wide characters and graphemes handled with `uwidth`.
  Built for the history (M4, 2026-09-24): each style is stored inline in its
  run, not interned in a per-pane table.
- Older lines live only in the log; scrolling back pages them in (§8.4).
- Budget: a share of *available* memory, adjusted under pressure (the memguard
  pattern).

### 8.4 Storage (SSD)
Per pane, an append-only log, in segments. **One log per pane was decided by
E5 (§8.0) on 2026-09-22.** Sixteen panes logging at
once measured within 21 % of a single device-level log either way, a spread
smaller than the drive's own cache state produces between runs, so throughput
does not separate them. Per-pane logs win the tail that matters — at the §4
target rate, write p99 5.52 ms against 11.15 ms, because a device-level log
serializes every pane's append through one handle — and they keep retention,
per-pane indexes and checkpoints simple.


| Part | Content |
| --- | --- |
| data segments | raw pty bytes as received, fixed-size segments (e.g. 64 MiB) |
| line index | byte offset and timestamp of every 64th line start (sparse — see below), for jump-to-line in one lookup plus a scan of at most 63 lines |
| checkpoints | periodic serialized screen + parser state, so rebuilding a view replays at most one interval |
| marks | semantic boundaries: prompt, command, output, exit code, agent events (§8.7) |

**`panelog` on-disk format (proposal, 2026-09-22, M1).** Nothing in §11
fixes these details; the numbers are what M1 builds and then measures.

- **Why the line index is sparse.** An offset and timestamp for *every* line
  (16 bytes) does not fit the §4 history target: agent output averages about
  40 bytes a line, so 100 GB is ~2.5 billion lines and a ~40 GB index. One
  entry per 64 lines is ~625 MB for 100 GB. Jump-to-line becomes one index
  read plus a forward scan of at most 63 lines (a few KiB) — microseconds,
  against a 1 s target. 64 is a parameter; the governor may change it.
- **Records, never rewritten.** Each flush appends one *record* to the
  current segment: a 64-byte header (magic, pane id, record sequence number,
  logical start offset, payload length, CRC-32C of the payload, CRC-32C of the
  header), then the payload, padded to a 4 KiB sector boundary so every write
  stays unbuffered write-through (§8.4 above, E6). Nothing is ever overwritten,
  so a crash can only lose the record being written, never an earlier one.
  - Padding costs up to 4 KiB a flush: 0.4 % for a full 1 MiB record, and
    about 80 KiB/s for a pane flushing a trickle every 50 ms.
  - CRC-32C is our own ~30 lines (std has none), checked on recovery.
- **Segments of 64 MiB of payload**, one file each, plus two small side files
  per segment: a *record map* (16 bytes per record: logical start → file
  offset) and the *sparse line index*. Both are rebuildable from the segment
  alone, so they are written buffered, not durably.
- **Recovery** opens the maps, then scans forward from the last mapped record
  through the segment tail, accepting records whose magic, sequence number and
  both CRCs check out, and stops at the first that does not. Everything before
  it is the durable log; nothing after it is trusted. A missing or short map
  or index is rebuilt by the same scan.
- **Checkpoints, marks, search and compression are later M1 slices**; the
  first slice is append, flush, crash-safe recovery, jump-to-line and range
  reads, with the §4 history target measured headless on E:.

**`panelog`, first M1 slice (built and measured 2026-09-22).**
[`nativelite/panelog-rs`](https://github.com/nativelite/panelog-rs) (private,
MIT, std only, no `unsafe`): records of a 64-byte header (CRC-32C of header and
payload) plus payload, padded to 4 KiB and written unbuffered write-through,
never rewritten; 64 MiB segments; per-segment record maps and a **sparse line
index** (one entry per 64 lines) as rebuildable caches. Recovery keeps exactly
the records that validate, cuts a torn tail and rebuilds maps and index;
`Reader::verify` re-checks every payload for corruption at rest.

- **Why sparse:** an offset and timestamp for every line is ~40 GB of index for
  100 GB of agent output (~40–50 bytes a line); one entry per 64 lines is
  ~625 MB. A jump is one index read plus a scan of fewer than 64 lines.
- **§4 history target, measured on E: (`fwbench history`, quiet machine):**

  | Log size | Open | Jump to a random line p50 / p99 / max | Write | On-disk overhead |
  | --- | --- | --- | --- | --- |
  | 16 GiB, 338 M lines, 1,000 jumps | 40.0 ms | 0.085 / 0.172 / 0.832 ms | 777 MiB/s | 0.51 % |
  | **100 GB (93.1 GiB), 1.97 G lines, 2,000 jumps** | **277.6 ms** | **0.112 / 0.238 / 1.377 ms** | 675 MiB/s | 0.51 % |

  Open and jump-to-any-line are met with more than three orders of magnitude to
  spare. Search, the third part of the target, is a later slice.
- **Write rate is CPU-bound on one thread** (CRC-32C, newline scan, copy into
  the staging record) at 675–777 MiB/s, below the drive's ≈1,800 MiB/s. That is
  2.5× the per-machine ingest target already, and one pane never needs it;
  hardware CRC and a SWAR newline scan are the obvious levers if it ever
  matters.
- **Checkpoints (built and measured 2026-09-22).** `vterm` gained
  `Term::checkpoint` / `Term::restore` (the whole emulator state; taken only
  between sequences, so the tokenizer never needs saving; 24x80 ≈ 20 KB, save
  23 µs, restore 63 µs), and `panelog` stores them beside the log
  (`Writer::checkpoint`, `Reader::checkpoint_before`). A pane is rebuilt by
  restoring the nearest checkpoint and replaying the log after it.
  `fwbench history --checkpoint-mib N`, 8 GiB of agent output on E:, 1,000
  rebuilds at random lines of a 24x80 pane:

  | Checkpoint every | Rebuild p50 / p90 / p99 | Worst | Disk overhead |
  | --- | --- | --- | --- |
  | 2 MiB | 5.59 / 9.90 / 13.98 ms | 20.54 ms | 1.08 % |
  | **1 MiB** | **3.09 / 5.04 / 6.94 ms** | **9.11 ms** | 1.65 % |

  **Proposal: checkpoint every 1 MiB of pane output.** Every one of 1,000
  rebuilds then fit inside one 60 Hz frame (16.7 ms); at 2 MiB the tail
  overshoots. The difference costs 0.6 % more disk. This supersedes §8.0's
  arithmetic figure (3.3 MiB) and E6's ~2 MiB proposal: measured end to end,
  the tail needs the smaller interval.
- **Search (built and measured 2026-09-22).** Each 1 MiB block of log carries
  a 2^16-bit trigram signature (0.78 % of the data); a query reads only blocks
  whose signature, with the next block's, holds every trigram of the needle,
  and scans those on all cores, newest first, up to a limit. Tested against a
  brute-force scan, including a match straddling a block boundary.
  `fwbench history`, 100 GB (93.1 GiB, 1.97 G lines) on E:, eight marker
  lines planted through the log:

  | Query | Matches | Time (repeat) |
  | --- | --- | --- |
  | rare: one planted marker | 1 | **400 ms** (422) |
  | absent: must consider every block | 0 | **498 ms** (395) |
  | common word, first 1,000 | 1,000 | 236 ms (118) |
  | common word, any case, first 100 | 100 | 115 ms (113) |

  **The §4 history target is met at 100 GB: open 299–433 ms, jump to any line
  0.1–0.3 ms, search ≤ 0.5 s.** Costs: 1.29 % disk overhead in total, and the
  write rate falls to 363–388 MiB/s because signatures are built at ingest —
  still more than 20× what one pane needs. Limits, stated in the API: matching
  is on raw bytes (a colour change mid-word hides that match), and needles
  under three bytes scan everything.
- **Marks (built and measured 2026-09-22).** `ansi::MarkScanner` finds OSC
  133 / 633 shell marks (prompt `A`, command `B`, output `C`, end `D` with its
  exit code) in the raw stream with no parser or screen, across any chunk
  split. `panelog` stores each as a 32-byte CRC'd entry in `marks.bin`, sorted
  by offset (`Writer::mark`), and finds them by binary search with positioned
  reads (`Reader::marks_in`, `Reader::last_mark_before`), so millions of marks
  are never loaded. Like the other side files, a damaged tail is dropped on
  open. `fwbench history`, 16 GiB on E:, a shell command cycle every 256 KiB
  of output, one command in 50 failing:

  | Query | Result |
  | --- | --- |
  | marks stored (65,536 commands) | 262,143 |
  | find the last failed command | **0.176 ms**, the planted offset |
  | list the marks in the last GiB | 16,384 marks in 25.5 ms |

  Scanning on the writer thread costs ≈12 % of the write rate with
  checkpoints off (386 → 339 MiB/s, 4 GiB A/B) and ≈5 % with 1 MiB
  checkpoints on (131 → 125 MiB/s, where feeding `vterm` dominates). Without
  checkpoints the writer stays above the 273 MiB/s per-machine target; with
  them it does not on one thread, so checkpointing has to run off the writer
  thread, as the §8.0 budget already gives every stage its own threads. The
  16 GiB run was on a noisy machine (0.37 cores busy elsewhere). The lookups are far from any limit; the write-rate costs
  are A/B on the same machine and state.
- Still to come in M1: compression of cold segments. This is a proposal, not
  something §4 needs, since the history target is met uncompressed.

- Writes are batched and flushed on a cadence and at checkpoints; the governor
  watches write latency.
- Cold segments may be compressed (std has no compressor: a small LZ-family
  codec would be its own crate; decide by measurement whether it pays).
- Reads for scrolling go through a page cache sized by the RAM budget (explicit
  reads first; memory-mapping needs our own FFI and is a measured decision).
- Crash safety: append-only, and the index and checkpoints are rebuildable from
  data segments.
- **Flush cadence has a sharp optimum, measured on E: (Samsung 990 PRO).**
  Sustained 256 KiB appends with a periodic `fsync`, 2 GiB written:

  | Flush every | Sustained | fsync p50 | p90 | p99 |
  | --- | --- | --- | --- | --- |
  | 4 MiB | 190 MiB/s | 7.8 ms | 10.2 ms | 709 ms |
  | 16 MiB | 479 MiB/s | 26.7 ms | 31.4 ms | 47.3 ms |
  | 64 MiB | 445 MiB/s | 115 ms | 153 ms | 162 ms |
  | 256 MiB | 126 MiB/s | 417 ms | 12,760 ms | 12,760 ms |

  **This whole table is superseded** (2026-09-21): it prices a
  buffered-plus-`fsync` loop, which is not how the log writer works. Unbuffered
  write-through appends need no flush cadence at all and sustain ≈1,800 MiB/s
  with a write p99 of ≈1.1 ms (§4.1). It is kept because the shape is still
  instructive — both directions off a flush optimum are bad, and the slow
  direction is catastrophic (a 256 MiB cadence stalls 12.7 s at the tail, a
  visibly frozen pane).
  - **The log writer uses unbuffered write-through, not a flush cadence.** Each
    append is durable when it returns, so there is no window to tune and no
    `fsync` stall to hide.
  - **Write latency still must never block a pane.** At the target rate E5
    measured a log-write p50 of 0.93 ms and p99 of 5.52 ms per pane — well
    under the flush figures above, but still far above the input-latency
    target, so the log writer stays asynchronous to the reader and "the
    history up to the last flush replays" (§4) is what that buys.
- **On other machines, where the log lives is a measured decision.** The
  reference configuration fixes it to E: (§4), but elsewhere the log writer
  probes candidate locations for durable write latency at startup, picks,
  records which it chose and surfaces it. Never assume the working directory is
  fast: a spinning disk measured on this same machine gave a 26.5 ms fsync p50
  and 124 MiB/s durable, which would miss the §4 target on storage alone.

**Where logs live and how much is kept (founder decisions 2026-09-24, built in
M4, [`logstore.rs`](../crates/fwterm/src/logstore.rs)).**

- **Every pane logs by default.** The root is `--log DIR`, else
  `FOLDWAVE_LOG_DIR`, else `log_dir` in `%LOCALAPPDATA%\foldwave\fwterm.conf`,
  else `%LOCALAPPDATA%\foldwave\logs` (the OS's place). `--no-log` turns it
  off.
- **Suggest the fastest drive.** `fwterm --choose-log-drive` writes 128 MiB
  durably to each fixed drive, prints MiB/s, p99 and free space, and saves the
  fastest drive with room for the cap as `log_dir`. Since 2026-09-29 fwterm's
  first run (M5, §11 row 16) makes the same measurement in the window. Only drives on a disk are offered (2026-09-30, `resmon::volume::fixed`: a drive letter whose device is a disk partition): Google Drive for desktop mounts a virtual G: that calls itself fixed, which the founder's first run listed as a drive that could not be written; the
  banner still suggests the command while logs sit in the default place
  (the first run skipped). First run on the reference machine: C: 215 MiB/s
  (too full), D: 134, E: 451 (p99 2.8 ms), so E: was chosen.
- **A size cap, oldest first.** One budget across every pane and run, default
  10 GiB (`--log-cap N`, `log_cap_gib`). A pane's log is a chain of
  *generations*, each a complete panelog that starts with a checkpoint at its
  offset 0, so it rebuilds screens on its own. A generation rolls over at a
  checkpoint once it holds a thirty-second of the budget (16–256 MiB).
  Retention deletes whole generations, oldest first, every 2 s and whenever
  one fills, and never a live pane's current one. panelog itself is unchanged.
- **Never fill the drive.** The budget is the smaller of the cap and what the
  volume can spare above a reserve of a tenth of it (2–20 GiB), counting the
  logs' own bytes as reusable. When the volume sets the budget, each new pane
  opens with a yellow warning: "C:\ is almost full (15.0 GB free). Old logs
  will be overwritten to protect system integrity." Below one generation per
  pane, each pane's newest generation is all that stays.
- **Runs share the root safely.** Each run is a session folder holding a
  `live.lock` opened without sharing; a lock that can be deleted belongs to a
  run that has ended, whose generations may go. Only folders fwterm named are
  ever entered or removed.
- **Measured** (pipe lane, `fwbench --emit`, E:, noisy Remote Desktop
  machine, so relative numbers only):
  - 3 GiB with a 1 GiB cap: 95 generations of 32 MiB rolled over and the logs
    stayed at 1,025–1,086 MiB (sampled every 0.5 s). With the 2 s timer alone
    they overshot to 1,458 MiB, hence the wake-up on roll-over.
  - 4 GiB, 3 alternating rounds, wall time including window start and exit:
    16.1–16.2 s without logging, 17.1–18.1 s with it (6–11 %).

### 8.5 Search and queries (CPU + SSD)

*Cross-pane search, first slice, built 2026-09-24*
([`find.rs`](../crates/fwterm/src/find.rs)):

- Ctrl+Shift+F opens a search bar over the window's bottom row, so no pane
  resizes. Enter searches every open pane's log, all its generations, on a
  background thread, through panelog's indexed search (ASCII case ignored).
  Hits come newest first. Enter and Shift+Enter step through them; Esc
  returns every pane to its live view.
- A hit focuses its pane (unzooming if needed) and shows the log rebuilt a
  little past the hit's line, with the match highlighted on the rebuilt
  screen. Line numbers match the log view's (tested across two
  generations). The bar shows `3/120 in pane 2:` and the line, cleaned of
  escape sequences.
- Checked in a window: two panes, 200 lines of memory history. `zebra42`,
  echoed in pane 1 and then pushed 1,000 lines out of memory, was found
  while pane 2 had focus. Pane 1 showed it rebuilt from its log,
  highlighted, as `1/2`; the second hit is the command line that printed it.
- **§4 history target, measured inside fwterm (2026-09-25).** 16 pipe-lane
  panes each wrote a marker, then 6.4 GiB of `fwbench --emit`. That is
  104.5 GiB of logs in 416 generations, written in ~110 s (≈ 1 GiB/s with
  logging and GPU indexing on; 99.6 % of 104,794 signature blocks built on
  the GPU). Then searched from the bar:

  | Search | Hits | Time, first cut | Time, after the two fixes |
  | --- | --- | --- | --- |
  | the marker, the oldest line in every pane | 16 | 3,247 ms | **277 ms** |
  | a string that is nowhere | 0 | 2,538 ms | **238 ms** |

  - The first cut missed the 1 s target for two reasons:
    - it searched panes one after another;
    - 0.9 % of signatures (921 blocks) were missing, so opening each
      generation rebuilt them on the CPU first. They were built on the GPU
      but arrived after their generation rolled over.
  - The fixes: every pane is searched at once, and a rolled-over generation
    keeps its writer for up to 2 s to take its late signatures (1 of
    104,795 then missing).
  - The hit shows its pane rebuilt from the log, the marker highlighted.
    Opening and rebuilding that view was not separately timed here (panelog:
    jump to any line p99 0.24 ms at 100 GB, rebuild p99 6.9 ms).
- Panes closed earlier in the session are searched too (2026-09-27): a
  session keeps every pane's log folder (pane ids are never reused), so the
  search walks them all (`Session::pane_dirs`). A closed pane's hit shows in
  the focused pane, rebuilt from that closed pane's log, and the bar says
  "in closed pane N".
- Panes without a log (`--no-log`) are searched in what memory holds (their
  history and screen, 2026-09-27; `find::search_lines`): a hit scrolls the
  pane to put its line a third of the way down, the match highlighted.
- Regular expressions (2026-09-27; founder: a module in fwterm): a query
  written `/pattern/` ([`find_re.rs`](../crates/fwterm/src/find_re.rs), no
  dependencies). A Pike VM, so matching is linear in the line and no pattern
  backtracks exponentially; ASCII case folded as text search does; the
  leftmost non-empty match. A literal of three or more characters the pattern
  requires goes to the log's index first, and the regex checks only those
  lines (up to 20,000 per generation, newest first). A pattern with no such
  literal reads lines newest first for at most 5 s, every pane at once, and
  the bar says it stopped early. A bad pattern shows its error in the bar.
  - Measured 2026-09-27 on 104.0 GiB of logs (16 panes, 416 generations,
    `search_benchmark`, release, 5 runs each, all panes at once): text
    `zqx-marker-7` median 284.5 ms (p90 302.1, 16 hits); absent text 275.1
    (287.3); `/zqx-marker-\d/` 286.8 (296.5, 16 hits); `/absent-needle-\d{3}/`
    287.4 (296.6); `/\d{9}x/` (no literal) stops at the 5 s deadline. So a
    regex with a literal meets the < 1 s target like text; one without cannot
    at this size. The earlier 238–277 ms for text was a different run
    through the window.
- A background indexer over data segments: an n-gram (e.g. trigram) index per
  segment for substring search, and a marks index for structure.
- Queries run across panes and time: "errors in any pane in the last hour",
  "every command agent X ran". Results link to log positions and blocks.

### 8.6 Rendering (GPU)
- A glyph atlas (rasterize each glyph once) and batched, instanced draws of
  visible cells; redraw only damaged rows; no frame when nothing changed.
- The renderer reads pane state and the page cache; it never waits on I/O or
  parsing. Background panes render at reduced rates; hidden panes don't render.
- **Decided (founder, 2026-09-15): our own GPU bindings, not `wgpu`.** wgpu
  wasn't designed around agentic workloads, and it's a dependency.
- **Recommended backend order, for Windows first with portability built in**
  (founder: "lay the ground for easy use, stick to compatible systems"):
  1. **Vulkan first.** One binding renders on Windows *and* Linux, on NVIDIA,
     AMD and Intel, and the same binding gives vendor-neutral **GPU compute**
     (§8.7a). The Vulkan loader ships with GPU drivers (measured locally:
     `vulkan-1.dll` 1.4.341 alongside the NVIDIA driver).
  2. **CPU fallback from day one.** Vulkan is often missing under remote
     desktop and in VMs, and the fallback doubles as the correctness reference.
  3. **Metal for macOS later.** macOS has no native Vulkan, and a translation
     layer would be a third-party dependency.
  4. **Direct3D 11 only if the M3 spike shows Vulkan-on-Windows falls short**
     (driver quirks, remote desktop). Windows Terminal chose Direct3D with a
     Direct2D fallback, and that choice is worth studying.
- All backends sit behind one small draw interface (upload glyph atlas, draw
  instanced cells, present), so a new platform is a backend, not a rewrite.
- Font rasterization follows §6: inspiration from permissive rasterizers, our
  own code.
- A CPU fallback (software rendering into a window bitmap) keeps it usable
  without a GPU and is the correctness reference for the GPU path. Windows
  Terminal (Direct2D) and WezTerm (Software) both keep one for remote desktop.
- Don't assume the GPU wins throughput: foot renders on the CPU and beat a GPU
  terminal on vtebench (sources in `prior-art.md`). The GPU buys smooth frames
  and large grids; parsing and storage decide throughput.

**M3 renderer spike (built and measured 2026-09-22).** `crates/fwrender`
(MIT, std only):
- **Frame:** turns a `vterm` screen into 16-byte cell instances and marks only
  the rows that changed.
- **Atlas:** a glyph atlas of 8-bit coverage, rasterized once per glyph.
- **CPU renderer:** redraws damaged rows only. It is both the fallback and the
  reference.
- **Vulkan backend:** hand-bound. `vulkan-1.dll` is loaded at run time, and the
  shaders are SPIR-V generated by our own code, with no compiler and no
  validation layer on the machine. One instanced draw covers the grid; only
  damaged rows and new glyphs are uploaded.
- **Win32 window.**
- **Our own glyph rasterizer (2026-09-22):** the new package
  [`nativelite/glyphs-rs`](https://github.com/nativelite/glyphs-rs) (private,
  MIT, std only) reads TrueType fonts and `.ttc` collections, and rasterizes
  outlines with an exact-area coverage rasterizer, written from our own
  derivation of the technique stb_truetype and font-rs use. It covers `cmap`
  formats 4 and 12, simple and composite glyphs, and `OS/2`/`hhea` metrics.
  `fwrender::FontRasterizer` draws each glyph straight into its cell at the
  exact pen position. It has regular, bold, italic and bold italic faces, and
  falls back to MS Gothic, Malgun Gothic and Segoe UI Symbol for characters
  Consolas lacks (CJK is centred across its two cells). It is now the default;
  GDI stays behind `fwbench render --gdi`.
  - **Against GDI** (`fwbench glyphs`, Consolas 16 px, printable ASCII regular
    and bold, 20 rounds, n = 3,760 each): the same 9x19 cell. Ours takes 2.3–2.5
    µs per glyph at p50 against GDI's 4.3; at p99, 8.4–8.8 µs against GDI's
    6.2–22 µs over two noisy runs. Each glyph is rasterized once into the
    atlas, so this is not a hot path.
  - **Coverage differs from GDI by 20.4 of 255** per pixel on average. The
    first run showed 55.7: Consolas's `hhea` puts a line gap after the
    ascender, which placed our baseline 3 px above GDI's. Cells now follow
    Windows' `OS/2` metrics, as GDI does. What remains is **hinting**: GDI
    snaps Consolas's stems and cap height to whole pixels, and we draw the
    true outline, so small text is softer.
  - **Sharpening without hinting (2026-09-22), a switch:**
    `fwrender::Sharpening`, on by default, and `Sharpening::OFF` (or
    `fwbench render --no-sharpen`) for the raw outline. There are three
    cheap steps:
    - **vertical fit** (`glyphs::VerticalFit`): baseline, x-height and cap
      height land on whole pixel rows;
    - **stem align:** each glyph moves by under half a pixel so its left edge
      sits on a pixel column;
    - **stem snap:** the glyph is drawn again, shifted right by what the
      font's stem (the width of `|`) lacks of a whole pixel, so vertical
      strokes become whole pixels wide with both edges on columns.

    A gamma curve on coverage was also measured. `fwbench glyphs`, Consolas
    16 px, printable ASCII regular and bold, 20 rounds, n = 3,760 each:

    | Glyphs | Per glyph p50 / p99 | Grey share of ink (lower is crisper) | Mean difference from GDI |
    | --- | --- | --- | --- |
    | ours, raw (`OFF`) | 2.1 / 7.8 µs | 70.7 % | 20.4 |
    | + vertical fit | 2.2 / 8.1 µs | 68.5 % | 20.5 |
    | + stem align | 2.2 / 8.0 µs | 66.0 % | 19.1 |
    | + gamma 0.65 (no snap) | 2.2 / 8.1 µs | 63.8 % | 18.0 |
    | **+ stem snap (the default)** | **4.1 / 15.9 µs** | **39.6 %** | 19.9 |
    | GDI, hinted | 4.3 / 5.0 µs | 32.1 % | 0 |

    Stem width is what made unhinted text look soft. At 16 px Consolas's
    stems are ~1.2 px, one solid column plus a grey one, and GDI's hinting
    rounds them to 2 px. Snapping them cuts the grey share almost to GDI's,
    for one extra outline pass: the same median cost per glyph as GDI, paid
    once per glyph since the atlas keeps it. Side by side
    ([full sheet](img/m3-glyphs-compare.png): raw, the steps as in the table,
    GDI last; [4x zoom](img/m3-glyphs-zoom.png): raw, default, GDI), the
    default looks as clean as GDI and slightly heavier where three stems
    share the 9 px `m`. The remaining difference from GDI is weight and
    placement, not blur. Full TrueType hinting (running the fonts' own
    programs) is not needed on this evidence.
  - **Box drawing in code (2026-09-28):** `fwrender` draws box-drawing lines
    (U+2500–257F), block elements and shades (U+2580–259F), braille
    (U+2800–28FF) and the powerline arrows (U+E0B0–E0B3) itself, sized to
    the cell, instead of taking them from the font, so frames join edge to
    edge in every font and at every size. Lines are whole-pixel rectangles
    (light `max(1, (w+4)/8)` px, heavy twice that, double two light lines
    one light width apart, with each corner and T meeting its own line);
    arcs, diagonals and arrows go through `glyphs::Canvas` (anti-aliased).
    The weight of each arm comes from a table generated from the Unicode
    character names (`tools/gen_boxdraw.py`; `dev.py check` fails if it is
    stale). Checked with pixel tests and a rendered sample sheet in
    JetBrains Mono at 18 and 13 px.
  - **Not yet:** CFF/OTF fonts, colour emoji, and looking fonts up by family
    name (Consolas's files are named directly for now).

**Correctness:** the Vulkan output equals the CPU reference **pixel for pixel**
(largest channel difference 0) on the RTX 3070. The test covers colours,
reverse, bold, dim, underline, strike, wide glyphs, the cursor, margins, a
one-row update and a resize.

`fwbench render`:
- **Setup:** one pane of agent output fed into `vterm` on its own thread, in a
  real window. Latency is measured from bytes arriving at the emulator to the
  frame that shows them being presented; the display's scan-out comes on top.
- **Warm-up:** device and swapchain creation and one warm-up frame happen
  before the clock.
- **Pacing:** frames are capped at the display's 164 Hz. Vulkan's FIFO did not
  pace to the display on this machine, so we pace frames ourselves, with a
  high-resolution waitable timer; the default ~15.6 ms timer tick had held a
  164 fps cap to 65 fps.
- **Runs:** 8 s each, on a noisy machine (0.45–1.1 cores busy elsewhere).
  Compare the backends to each other, not to absolute budgets.

| Window, output | Backend | fps | Render + present p50 (p99) | Output to present p50 / p90 / p99 |
| --- | --- | --- | --- | --- |
| 1600x900 (177x47), 17 MiB/s | CPU | 121 | 1.64 ms (3.4) | 5.81 / 9.05 / 10.70 ms |
| 1600x900, 17 MiB/s | **Vulkan, Fifo** | 151 | **0.11 ms** (0.33) | **3.56 / 6.22 / 6.93 ms** |
| 1600x900, flat out | CPU | 117 | 1.75 ms (4.2) | 6.25 / 9.80 / 12.28 ms |
| 1600x900, flat out | **Vulkan, Mailbox** | 150 | **0.19 ms** (0.50) | **3.33 / 6.31 / 6.93 ms** |
| 2560x1400 (284x73), flat out | CPU | 92 | 4.0 ms (8.2) | 10.21 / 14.51 / 18.32 ms |
| 2560x1400, flat out | **Vulkan, Mailbox** | 148 | **0.21 ms** (0.45) | **3.94 / 6.46 / 7.16 ms** |

In every run, a 3 s idle phase drew **0 frames**. The process's idle CPU read
0–1.6 % of a core, an upper bound: it includes the process snapshots taken to
measure it.

- **Throughput is not the renderer's.** Flat out, the pane consumed
  163–178 MiB/s at 1600x900 and 136–138 MiB/s at 2560x1400, the same on
  either backend. That is `vterm`'s single-core rate (§4.1), which falls as
  the grid widens. §8.6's caution holds: the GPU does not change throughput.
- **What the GPU buys is headroom and a flat frame cost.** Per frame, Vulkan
  costs ~0.1–0.2 ms of CPU at any window size. The CPU renderer costs 1.6 ms
  at 1600x900 and 4 ms at 2560x1400, which is 27–66 % of a core at the
  display's rate. The CPU renderer also cannot hold 164 fps at the larger size.
  Drawing on every change without a cap, Vulkan reached 2,500–5,300 fps and the
  CPU renderer ~650 fps at 1600x900.
- **Latency:** once a frame is paced, output reaches the screen in 3.3–3.9 ms
  p50 and ≤ 7.2 ms p99 on Vulkan. That is about half a 164 Hz frame of waiting
  plus under 0.5 ms of work.
- **Found on the way: a `vterm` scroll region costs 8.6×.** 64 MiB at 177x47
  ran at 182 MiB/s with the full screen scrolling and at 21 MiB/s with
  `DECSTBM` set to all but the last row: the scroll moves every cell of the
  region instead of rotating the ring. TUIs with a status line use scroll
  regions. **Fixed 2026-09-22** (ansi-rs 926580e): `Screen` now reaches rows
  through a row map, so any region scrolls by rotating row indices; the same
  probe runs 176–177 MiB/s with the region and 173–177 without.
- **Result for decision 4:** Vulkan on Windows did not fall short, so the spike
  gave no reason for D3D11. **The founder confirmed Vulkan first on
  2026-09-22 (§11).**
- **Against other terminals (measured 2026-09-22).** Two new tools:
  - `crates/fwterm`: a minimal foldwave terminal. It runs one real shell
    through ConPTY, with `vterm`, our glyphs and Vulkan, and handles keys,
    resize and query replies. It has no scrollback or configuration yet.
  - `crates/fwprobe`: measures any terminal from the outside, the same way
    for all.
    - **Latency:** it launches the terminal running `cmd`, sizes and raises
      the window, types a character with `SendInput`, and reads the echo
      region with `BitBlt` until the pixels change (the Typometer method). The
      prompt forces a steady cursor, keystrokes are 60–140 ms apart, and each
      terminal gets 200 samples.
    - **Throughput:** the terminal runs `fwprobe emit`, which writes 32 MiB of
      agent-like output with raw `WriteFile` and times it from the inside.
      Three runs each.

  Every terminal ran in its default configuration, at a 1200x760 window on
  the reference machine. It was **not a quiet machine** (other Claude
  sessions, a browser).

  **Key press to pixels on screen** (includes the console host, the terminal
  and the desktop compositor):

  | Terminal | Console host | p50 / p90 / p99 | min / max | n |
  | --- | --- | --- | --- | --- |
  | **fwterm** (Vulkan) | built-in conhost | **6.90 / 11.60 / 13.46 ms** | 1.59 / 14.54 | 200 |
  | fwterm (Vulkan) | OpenConsole 1.24 (Microsoft's ConPTY package) | 7.87 / 12.24 / 15.13 ms | 1.96 / 15.47 | 200 |
  | Alacritty 0.17.0 | built-in conhost | 7.22 / 12.40 / 14.27 ms | 1.66 / 16.08 | 200 |
  | Windows Terminal 1.24 | its OpenConsole | 8.48 / 12.03 / 13.77 ms | 2.33 / 14.24 | 200 |
  | fwterm (Vulkan) | WezTerm's bundled OpenConsole (2024) | 21.60 / 27.81 / 32.47 ms | 11.42 / 34.64 | 200 |
  | WezTerm 20240203 | its bundled OpenConsole (2024) | 39.19 / 44.67 / 48.62 ms | 26.24 / 74.61 | 200 |

  - **The instrument resolves ~6.1 ms, not better.** A GDI read of the screen
    waits for the compositor's next frame (165 Hz → 6.06 ms; measured read cost
    6.04–6.12 ms in every run), so every sample is quantized to compositor
    frames.
  - **fwterm, Alacritty and Windows Terminal are therefore tied** at about one
    to two compositor frames. fwterm had the lowest p50 and p99, but by less
    than one frame. This supports "as fast as the fastest", not "faster".
  - **The console host dominates.** WezTerm's bundled 2024 OpenConsole adds
    ~15 ms even under fwterm, and WezTerm itself is slowest.
  - **What the probe cannot see:** our in-process measure — output arrival
    to present, p99 ≤ 7.2 ms (above) — is below this instrument's resolution.
    To separate terminals by less than a frame needs a photodiode, or the
    compositor's own frame statistics.

  **Output throughput** (32 MiB, 3 runs, median):

  | Terminal | Console host | MiB/s (runs) |
  | --- | --- | --- |
  | Windows Terminal 1.24 | its OpenConsole | **115.2** (91.8, 115.2, 119.5) |
  | fwterm | OpenConsole 1.24 | 82.9 (82.2, 82.9, 84.0) |
  | fwterm | built-in conhost | 14.9 (12.9, 14.9, 14.9) |
  | WezTerm 20240203 | its bundled OpenConsole (2024) | 12.6 (12.6, 12.6, 12.6) |
  | Alacritty 0.17.0 | built-in conhost | did not finish: 1 MiB at 17.6 MiB/s, but 8 and 32 MiB stalled past 120–200 s; cause not investigated |

  - **The console host sets the ceiling.** fwterm moved 14.9 MiB/s through
    conhost, and 15.9 with `vterm` switched off entirely (a one-off
    experiment), so the host is the limit there, not our code. That matches
    M0: 139 MiB/s across 16 conhost panes is ~8.7 per pane.
  - **On the same modern host, fwterm reaches 83 MiB/s against Windows
    Terminal's 115.** The remaining gap is ours to find. Candidates: the
    reader hands 64 KiB chunks to `vterm` under a lock the renderer also
    takes; the pane lock contention seen in `fwbench render`; and how fast
    we drain the pipe. Not yet profiled.
  - **This makes the §11 row 6 decision concrete:** running on the built-in
    host costs fwterm ~5.5× in throughput. Decided 2026-09-23: ship
    Microsoft's ConPTY package, and use pipes for agents.
- **The pipe lane (built and measured 2026-09-23).** `fwterm --pipe` starts
  the program with no console (`CREATE_NO_WINDOW`). Its stdout and stderr
  reach the emulator through plain pipes, with bare LF turned into CR LF as a
  tty would. Same `fwprobe throughput`, 3 runs each:

  | fwterm lane | MiB/s (runs) |
  | --- | --- |
  | **pipe, 256 MiB** | **173.1** (172.2, 173.1, 173.3) |
  | pipe, 32 MiB | 169.8 (159.4, 169.8, 170.5) |
  | pipe, emulation switched off (one-off experiment, 1 GiB) | 1,249 (1,238, 1,249, 1,258) |
  | console, OpenConsole 1.24 | 82.9 |
  | console, built-in conhost | 14.9 |

  - **The pipe lane is 1.5× Windows Terminal (115.2) and 11.6× fwterm on
    conhost** for the same output.
  - **The limit is now our emulator, not the transport.** One pane's full
    emulation (a full-screen scroll per line) runs at ~173 MiB/s on one core,
    and without it the same path moves 1,249 MiB/s. 173 MiB/s is already ~10×
    the §4 per-pane need (17.1 MiB/s); per-pane emulation speed is the next
    lever for single floods, alongside §8.0's cheaper path for panes nobody
    is looking at.
  - **Other terminals have no pipe lane:** they run every program under a
    console. This is foldwave's structural advantage for agent output, not a
    tuning win.
- **The emulator gap, profiled and narrowed (2026-09-23).** Stage by stage on
  64 MiB of agent output through `vterm` at 177x47 (1.32 M lines of ~52 bytes;
  `profile_vterm_stages` in `fwbench`, reproducible):

  | Stage | Before | After |
  | --- | --- | --- |
  | Parser (`feed_with`) | 79 ms | 84 ms (unchanged; noise) |
  | + UTF-8 decode | +44 ms | +26 ms: std's validator takes the longest valid prefix in one call |
  | Clearing the row each scroll brings in | **~165 ms** | **~7 ms**: rows clear lazily (written length + blank per row) |
  | Text into cells, the rest | ~60 ms | ~80 → less with `Screen::write_ascii` (no scratch cells) |
  | **`Term::feed` total** | **347 ms, 188 MiB/s** | **198 ms, 330 MiB/s (1.75×)** |

  End to end in fwterm (`fwprobe throughput`, 3 runs): pipe lane
  173.1 → 254.6 MiB/s; console lane on OpenConsole 1.24 82.9 → 102.5 MiB/s,
  against Windows Terminal's 115.2 on the same host.

  **Second pass, the same day:**
  - **The pipe lane's CR-LF copy was its whole overhead.** It is replaced by
    `vterm`'s new line mode (LNM, `CSI 20 h`): a line feed also returns to
    column 0, so no byte is rewritten. Pipe lane 254.6 → 325.8 MiB/s, level
    with `vterm` alone.
  - **The parser skips plain text a word at a time** (a SWAR test for C0 and
    DEL over 8 bytes): `feed_with` 777 → 2,168 MiB/s.
  - **`vterm`'s ASCII check on text runs** is now std's word-wide `is_ascii`,
    since the parser never passes controls in text.

  | | Start of the day | Now |
  | --- | --- | --- |
  | `vterm` `Term::feed`, 64 MiB at 177x47 | 188 MiB/s | **570 MiB/s (3.0×)** |
  | fwterm pipe lane, 256 MiB | 173.1 MiB/s | **543.0 MiB/s** (526.6, 543.0, 551.2) |
  | fwterm console lane, OpenConsole 1.24, 32 MiB | 82.9 MiB/s | **120.4 MiB/s** (120.0, 120.4, 121.2) |
  | Windows Terminal 1.24, 32 MiB (re-measured with the above) | 115.2 MiB/s | 118.1 MiB/s (116.0, 118.1, 119.6) |

  - **The console lane now matches Windows Terminal** on the same console
    host (120.4 against 118.1, within run-to-run noise), so that lane is
    host-bound again.
  - **The pipe lane is 4.6× Windows Terminal.** That pane now spends ~115 ms
    per 64 MiB emulating: parser ~30, UTF-8 decode ~28, the rest in `vterm`
    and the screen.
- **Third pass: ASCII skips the decoder, and 16 panes at once (2026-09-23).**
  - With no partial character held (`ansi::Utf8Decoder::is_idle`), plain
    ASCII text goes straight to the cells: `vterm` 570 → **631 MiB/s** (3.4×
    this morning's 188).
  - **One pane, pipe lane, 1 GiB:** 613.8 MiB/s on Vulkan (609.4, 613.8,
    617.0), 618.8 on the CPU backend. That is ~3 % below `vterm` alone, so the
    renderer's 165 Hz snapshot of the pane costs next to nothing, and the
    backend does not matter for throughput.
  - **Sixteen panes at once, pipe lane, measured end to end:** 16 fwterm
    windows on screen, each fed 1 GiB of agent output by its own emitter,
    with full emulation and drawing on every pane. Launched together, their
    emits overlap: finishing times within 0.15–0.16 s of each other.

    | Run | Combined (sum of concurrent panes) | Per pane | Wall clock, window launch included |
    | --- | --- | --- | --- |
    | 1 | 4,371 MiB/s | 270–279 MiB/s | ≥ 2,875 MiB/s |
    | 2 | 4,420 MiB/s | 273–285 MiB/s | ≥ 2,913 MiB/s |
    | 3 | 4,646 MiB/s | 284–297 MiB/s | ≥ 3,099 MiB/s |

    **Median 4.42 GB/s: 16× the §4 target of 273 MiB/s, and each pane ~16×
    its 17.1 MiB/s share**, on a noisy machine. The machine's 16 logical cores
    are shared by 16 emitters, 16 readers and 16 renderers, so this is the
    whole system under load, not a transport ceiling.
- **Frame rate and the console lane under the 16-pane load (2026-09-23).**
  `fwterm --stats` records every frame drawn while output flows.
  - **The display in use sets the pace.** The first 16-pane runs drew a steady
    ~31 fps per pane: the founder was connected through Remote Desktop, and
    the session's display ("Microsoft Remote Display Adapter") runs at 32 Hz,
    so fwterm correctly paced to it. It was not a bug. A normal-priority
    render thread also waited scheduler slices with every core busy (worst
    gap 115 ms); the UI thread now runs above normal
    (`fwrender::win::raise_thread_priority`), and the worst gap became 38 ms.
    The reader also steps aside for the renderer's lock, as `fwbench render`
    already did.
  - **Sixteen panes flooding at 4.22 GB/s combined, paced at 165 fps (the
    local display's rate, forced with `--max-fps 165`): every pane drew
    139.6–141.7 fps.** Frame gaps: median 7.0 ms, p99 8.6–10.3 ms, worst
    10.9–29.5 ms. **§4's ≥ 60 fps for visible panes is met 2.3×** under the
    full load. Measured through a remote session, so this is what the loop
    sustains, not what that session's 32 Hz display showed.
  - **Console lane, 16 panes at once, on Microsoft's OpenConsole 1.24**
    (`fwprobe throughput`, 256 MiB each):

    | 16 panes | Combined | Per pane | Emit times |
    | --- | --- | --- | --- |
    | **fwterm** | **842 MiB/s** (≥ 596 counting window launch) | 51.8–54.4 MiB/s | 4.70–4.94 s |
    | Windows Terminal 1.24 | 456 MiB/s (≥ 337) | 26.4–31.6 MiB/s | 8.11–9.69 s |

    **1.85× Windows Terminal on the same console host.** A shorter 64 MiB run
    gave 1,006 against 700. At one pane the two tie (120.4 against 118.1).
    Under load fwterm's cheaper emulation and rendering leave more of the
    machine to the console hosts. Both clear the §4 target (273 MiB/s).
  - **Latency while 16 panes flood: measured coarsely (2026-09-23, founder's
    call to run it through Remote Desktop).** `fwprobe latency`, 200 samples
    each, all four on the same 32 Hz remote display, so every screen read
    cost ~31 ms (one frame) and every sample is quantized to it:

    | Terminal | p50 / p90 / p99 | min / max |
    | --- | --- | --- |
    | fwterm, idle | 22.07 / 33.89 / 38.25 ms | 2.24 / 39.20 |
    | fwterm, 16 pipe-lane panes flooding | 23.08 / 33.34 / 37.12 ms | 4.49 / 37.25 |
    | Windows Terminal, idle | 23.82 / 36.12 / 42.60 ms | 1.91 / 42.65 |
    | Windows Terminal, same load | 23.24 / 33.59 / 36.73 ms | 4.48 / 37.34 |

    - **The load moved nothing by even one display frame.** fwterm under 16
      flooding panes is within 1 ms of idle, far inside this instrument's
      ~31 ms step; no sample was missed. fwterm and Windows Terminal are tied.
    - **This cannot confirm §4's p99 < 5 ms.** That needs the local 164 Hz
      display (~6 ms resolution) or a 240 fps camera on keyboard and screen
      (~4 ms, end to end including the display).
    - **Founder call (2026-09-23): tying or beating Windows Terminal on
      key-to-screen latency, with no degradation under load, is the bar for
      now.** A difference this small is not visible to a person typing. The
      p99 < 5 ms check on the local display or a 240 fps camera stays
      available, but it is not blocking.

**Composing a pane into the frame, cheaper (2026-10-16).** The frame
resolved every cell of every visible pane on every frame through
`Screen::cell` (a row-map and written-count lookup each) and found each
non-blank glyph's atlas slot through a `HashMap` with std's SipHash. Now a
row is fetched once as a slice (`ansi::Screen::row_cells`), and printable
ASCII in the four style combinations is looked up in a direct table; other
characters and wide glyphs still use the map. Measured with
`cargo test --release -p nativelite-fwrender frame::bench -- --ignored --nocapture`
on a 47x177 pane with the test rasterizer, medians over 1,000-2,000 frames,
**on a Linux VM (not the reference machine)**: a frame with every row new
167 → 66 µs; one cell changed 175 → 74; nothing changed 174 → 73. The
remaining cost is per cell (two palette resolves, the cursor and highlight
checks, the instance compare), so 16 panes at 130 fps compose in ~14 % of a
core instead of ~35 %. Not yet done: skipping rows the emulator did not
touch, which the mirror knows exactly and a local `Term` only as a whole.

### 8.7 The agent layer
- **Blocks:** prompt, command, output and exit status from shell-integration
  marks (OSC 133 family), plus agent events from a side channel (atrium's bus is
  the starting point), stored as marks in the log.
  - *First slice, built 2026-09-24* ([`blocks.rs`](../crates/fwterm/src/blocks.rs)).
    Both console hosts pass OSC 133 through (checked: the built-in conhost
    and OpenConsole 1.24 each delivered `D A B` per prompt). Each pane's
    reader finds marks with `ansi::MarkScanner`, feeds the emulator up to
    each one to learn the output line it falls on, and keeps the pane's
    blocks. It also stores every mark in the pane's log (`panelog` marks; checked:
    12 marks from four prompts, each offset at its `ESC ] 133`).
  - fwterm sets up cmd.exe itself, through `PROMPT` (`D`, `A`, the prompt, `B`;
    cmd cannot mark output start or report an exit code, so a command's output
    is taken to start on the line after it). `--shell-integration off` stops
    that. PowerShell (7 and 5.1) is set up too (built 2026-12-28, at the
    founder's ask): an interactive one (no script or command of its own on
    its command line) starts with `-NoExit -Command`
    [`pwsh_prompt.ps1`](../crates/fwterm/src/pwsh_prompt.ps1), which runs
    after the profile and wraps its prompt with `D;<exit code>`, OSC 7 for
    a drive directory, `A` and `B`, keeps the last command's status for the
    profile's prompt, and names the window after the directory unless the
    profile named it. Checked in a hidden window: a `cd` into a folder with
    a space came back in `session.txt`, and the log held the title, `D;0`,
    the OSC 7 and `A`/`B` per prompt. Bash and others mark themselves when
    their profile says to (the README gives bash's).
  - Keys: Ctrl+Up / Ctrl+Down put the previous or next prompt at the top of
    the view. Ctrl+Shift+O selects a command's output: the one at the top of
    the view, or the latest with output at the live view, without the blank
    lines a shell leaves before its next prompt. Checked in a window: after a
    40-line command and a one-line command, Ctrl+Shift+O copied exactly
    `second`; two Ctrl+Up then Ctrl+Shift+O copied exactly `out 1`..`out 40`.
  - Exit codes (2026-09-27; how they look is a proposal, not a founder
    decision): a failed command (nonzero code) shows a red `exit N` at the
    right end of its command line, drawn only over blank cells so it never
    covers output, and not in full-screen programs. Successful commands show
    nothing. cmd sends no exit codes, so its panes show none; PowerShell and
    shells that send `133;D;<code>` do.
  - Commands run while a pane is hidden and shed become blocks when it is
    shown (2026-09-27): catch-up scans the output it replays from the log for
    marks and makes blocks of them as the live reader does (`feed_marked`),
    so Ctrl+Up, Ctrl+Shift+O and exit codes cover them.
  - Ctrl+Up past the oldest prompt memory holds continues in the logs
    (2026-09-27): the prompt marks each generation keeps (`Deep::prev_prompt`
    / `next_prompt`, across generations) put the prompt at the top of the view
    rebuilt from the log; Ctrl+Up / Ctrl+Down keep stepping there. Lines line
    up approximately, as scrolling back into the log does.
  - Folding (2026-09-27; keys and look chosen by the founder): Ctrl+Shift+[
    folds the command Ctrl+Shift+O would select (at the top of the view, or
    the latest at the live view) to one dim line, `▸ 1,234 lines folded`;
    the command line above it keeps its `exit N` (the founder's sketch put
    the code on the folded line). Ctrl+Shift+] unfolds (the latest at the
    live view, else the one at the top). Folds are per pane and change only
    what is drawn ([`fold.rs`](../crates/fwterm/src/fold.rs)): copy and
    search see every line. At the live view the prompt stays at the bottom
    and older lines show above a fold; scrolled back, the view keeps its top.
    Clicks and selections map through the folded rows; a fold a selection
    reaches is highlighted whole. Not in full-screen programs or the view
    rebuilt from the log; folds of lines memory no longer holds are dropped.
  - Not yet: exit codes in the view rebuilt from the log.
  - *Agent decisions, first slice (built 2026-09-30,
    [`agents.rs`](../crates/fwterm/src/agents.rs)).* atrium hosts its agents
    in its own full-screen window, inside one of fwterm's panes, so an
    agent has no fwterm pane of its own and nothing can be written into
    atrium's screen. What surfaces is what needs the human: a
    `decision_needed` event on atrium's bus that is not yet answered
    (founder, 2026-09-30: atrium keeps its own event log and bus view).
    No change to atrium and no channel opened: atrium already keeps each
    running session's bus beside its session snapshot
    (`%LOCALAPPDATA%\atrium\sessions\<project>\<pid>-<started ms>.bus.json`,
    or under `ATRIUM_STATE_DIR`), rewritten at most every 5 s, the snapshot
    every 15 s as a heartbeat. A thread in the window looks every 2 s while an
    atrium runs (every 10 s while none does: every 2 s cost an idle window
    1-1.5 ms of CPU a second, the cold folder listing; idle, 1 pane, 4
    alternating 60 s runs: 0.13-0.29 % of one core before this slice,
    0.08-0.34 % with it, means 0.20 % and 0.24 %) for
    sessions with a fresh heartbeat (60 s, atrium's own staleness), finds
    the pane each atrium runs under by walking the process tree up to a
    pane's root process (`resmon::sys::process_links`, one Toolhelp
    snapshot; read again only for a new session or when the panes change),
    and reads the open decisions with atrium's own bus code (`abus`,
    `pending_decisions`), each file again only when it changed. The
    instrument strip then reads `DECISIONS n · CTRL+SHIFT+J › <who>: <topic>:
    <message>` (the key before the message, so a long message is what is cut;
    with several panes, which of fwterm's), a decision leaves when atrium
    marks it answered, and Ctrl+Shift+J focuses the pane of the newest not
    yet looked at (zooming to it if another is zoomed), then cycles. Without
    the strip, the bottom row shows `AGENT ›` instead. Checked in a window with
    a real atrium 0.37.2 (`--allow-ctl`, a scratch `ATRIUM_STATE_DIR`):
    `atrium ctl bus pub deploy --decision` typed into its shell showed in the
    strip within about 9 s, matching atrium's own "1 decision needs you",
    and `bus resolve` cleared it; with two panes each running atrium, the
    one raised in the first read `(fwterm pane 1)`. Ctrl+Shift+J's choice is
    unit-tested; the key itself needs real input and was not pressed. Not in
    this slice: decisions in the pane log (atrium keeps its own), other
    events (a failed or finished agent), per-agent status, and an atrium
    nested inside another atrium's pane, which keeps no session file.
  - *Presences, and finished or failed agents (built 2026-10-16; not yet
    checked in a window, which needs the reference machine: the drawing and
    the keys below are type-checked for Windows and every pure piece is
    unit-tested).* The founder's background-agents idea, first cut. The
    watcher now reads each live atrium's snapshot too (`panes[].role`, the
    agents atrium lists) and, from its bus, the latest `status=` each agent
    posted (atrium's fleet rules have agents post `status=done`; `blocked`
    and `failed` are read as failed, `done` and `completed` as finished,
    any other word as working). The strip shows `AGENTS 1 ●●◆  3 ✓✗`: one
    glyph per agent, by fwterm pane, working (plain), waiting on a decision
    (red ◆), finished (green ✓), failed (red ✗), so an agent behind a zoomed
    pane is still present. What needs the human is now an *ask* of three
    kinds: a decision (as before), an agent that finished, an agent that
    failed; the strip's line names it (`dev_2 finished: work: commit=abc ·
    item=A (fwterm pane 3)`) and Ctrl+Shift+J focuses its pane, newest not
    yet looked at first, then cycles. `DECISIONS n` still counts decisions
    only. No animation yet (the founder's sketch had a small animated
    presence): a presence changes only when its agent's status does, so an
    idle window still draws nothing. Open: the glyphs and the status
    vocabulary are a proposal; an atrium nested inside another atrium's
    pane keeps no session file and is not seen; a `status=` word in a pane
    other than its agent's is not placed.
  - *The activity ribbon (built 2026-10-16, same caveat;
    [`ribbon.rs`](../crates/fwterm/src/ribbon.rs)).* One column at each
    pane's right edge (`place_panes` keeps it; the program sees one column
    fewer), mapping the lines the pane holds in memory onto the pane's rows:
    a cell per run of lines, `━` in the accent colour where a command
    started, `█` in the error colour where one failed, and the view's lines
    on the surface colour, so sixteen panes read at a glance: which is
    flooding, where the failures are, where you are looking. It is drawn
    from the pane's blocks, so it costs one pass over them per frame of
    that pane and nothing when the pane is not drawn; blank while a
    full-screen program draws. `ribbon = off` (settings file or sheet)
    hides it. The view's band follows the view that is drawn: a search hit
    (2026-10-23) is placed by the hit's line, as the log view is by its
    depth, both approximate where lines wrap (§8.4), and a view beyond what
    memory holds, or of another pane's log, has no band. Open: a click on
    the ribbon jumping the view to those lines (today it hits no pane);
    output rate as brightness.
- **Status:** agent session state from transcripts (`agsess`), shown per pane.
- **Resource accounting per pane:** CPU, memory, disk and GPU share, and the
  job/cgroup limits and compile pool from atrium.
- **Views:** fold blocks, diff-aware rendering, jump between an agent's commands,
  cross-pane query results (§8.5).
- **The control plane, Claude Code's teams and other terminals:** §8.7c
  (proposal, 2026-11-08): how fwterm fits atrium's next release.
- **Background agents (founder idea, 2026-09-24; proposal, not designed).** In
  a multi-agent flow, panes you are not working with can be hidden, not just
  zoomed past. A hidden agent is shown as a small animated presence, and only
  the messages you need to know about pop up: it needs input, it failed, it
  finished. A key brings one into focus, e.g. a prefix chord like Ctrl+A then
  M. It builds on hidden-pane shedding (§8.8): a hidden agent costs only its
  log, plus a scan for the events worth surfacing (marks, §8.4, and agent
  events, above). Open: which events count as "need to know", the chord and
  prefix scheme, and what the animation shows.

### 8.7a GPU compute (CUDA and alternatives)
Details, sources and licensing are in [`compute.md`](compute.md).

**Founder direction (2026-09-15):** use the GPU wherever it helps, balancing
SSD, RAM, GPU and CPU. The operating rule that makes this safe: **every GPU path
has a CPU path and a benchmark**, and the governor (§8.8) routes work to
whichever wins on this machine right now.

Candidates, each proven by benchmark before it ships:

| Candidate | Primary backend |
| --- | --- |
| Rendering | Vulkan (§8.6) |
| Local AI: summaries, error clustering, embeddings for semantic search, explaining a failed block | out-of-process model server |
| Bulk scans over history the index can't answer: substring, regex, highlighting | Vulkan compute (vendor-neutral), CUDA optional |
| **Index construction** over log segments (trigram build), continuous and batchable | Vulkan compute, CUDA optional |
| Compressing and decompressing cold log segments | our own compute kernels, measured against CPU |
| Colour and highlight passes over large visible regions, and diff rendering | Vulkan compute |
| Image output in panes (sixel/kitty-style images) | decode and scale on the GPU |

- **Local AI over agent output** is the best fit: summarize floods, cluster
  errors, semantic search, explain a failing block.
  - It runs in a local model server the user runs (llama.cpp's `llama-server` or
    Ollama, both MIT, both HTTP).
  - The terminal talks HTTP and links no CUDA, so it stays zero-dependency and
    vendor-neutral.
- **Bulk GPU search** is a spike, not a plan.
  - Published GPU regex speedups exclude transfer time.
  - The index answers most queries on the CPU.
  - GPU scanning stays only if an end-to-end benchmark (transfer included)
    beats a multithreaded CPU scan.
- **Index construction is the strongest new candidate** (added 2026-09-15).
  - **Trial result (2026-09-24): it passes.** `fwbench gpuindex`: panelog's
    signatures (one bit per case-folded trigram per 1 MiB block) built by a
    hand-written PTX kernel, one CTA per block, the bitmap in shared memory,
    against a CPU build that mirrors panelog's writer. The GPU's signatures
    equal panelog's on-disk `search.sig` bit for bit (tested). 1 GiB of
    agent-like output, 3 runs, quiet machine:

    | Build | GiB/s | CPU-s per GiB |
    | --- | --- | --- |
    | CPU, 1 thread | 0.75–0.76 | 1.30–1.31 |
    | CPU, 16 threads | 6.08–6.23 | 2.34–2.42 |
    | GPU, 4 MiB per launch | 3.26–3.35 | 0.31 |
    | GPU, 16 MiB per launch | 6.88–6.91 | 0.14–0.16 |
    | GPU, 64 MiB per launch | 13.66–13.82 | 0.08 |

    The GPU figures include the upload and the signatures' download; CPU
    seconds are read at Windows' 15.6 ms tick, so the GPU's are approximate.
    With the indexer running flat out beside a 3 GiB flood through fwterm,
    frames were unchanged at every batch size: gap p99 7.03–7.19 ms against
    7.05–7.17 without it, and the flood took as long. At the §4 target
    (273 MiB/s) a one-thread CPU build costs ~0.35 of a core; the GPU build
    ~0.02.
  - **Shipped in fwterm (2026-09-24).** panelog gained deferred signatures
    (`Writer::defer_signatures`, `add_signature`, `signature`; panelog
    02c346c). Each pane's logger cuts its output into 1 MiB blocks
    (`indexer::BlockStager`) and hands them to one GPU indexer thread shared by
    every pane, never waiting: when its 128-block queue is full, or for a
    generation's first block (nothing before it), the logger builds the
    signature itself, as before. The indexer waits up to 400 ms to gather 32
    blocks from any panes, builds them in one launch (the kernel takes a
    stride, so blocks from different panes share it), and uses a context that
    sleeps rather than spins while the GPU works. Signatures come back to each
    logger and are stored in block order. `--gpu-index off` turns it off;
    without CUDA it is off.
    - Measured (pipe lane, logs on E:, 3 alternating rounds, noisy machine):
      one pane, 4 GiB: 4.98–5.26 CPU-s per GiB against 5.76–6.02 without
      (about −13 %), same throughput. 16 panes, 512 MiB each: 8.64–9.06
      against 9.84–10.51 (−13 to −15 %), 830–846 MiB/s against 783–849.
      99.6 % of blocks were built on the GPU. Frames at 16 panes were noisy
      either way (gap p99 15–39 ms without, 32–37 with; fps 117–127 against
      116–118), with no difference clear of that noise.
    - A first cut launched every 4 blocks and saved only 4–8 %: small
      launches cost the CPU more (0.31 CPU-s/GiB at 4 MiB, 0.08 at 64 MiB), and
      a spinning context burned a core while waiting.
    - Checked on real logs: every GPU-built signature equals panelog's own
      rebuild of it, byte for byte (227 of 227 and 254 of 254 entries in two
      generations). Signatures still in flight when a generation rolls over or
      its pane closes (28 of 255 in one generation) are rebuilt by panelog
      when that log is opened: that work is deferred, not lost, and paid only
      if the log is read.
    - `fwcuda` is NVIDIA-only; Vulkan compute remains the vendor-neutral path.
  - The indexer trigram-indexes every byte of every pane's log, continuously, at
    the §4 throughput target — a steady multi-core load landing exactly when the
    agents have already taken the CPU (§8.7b).
  - It is bulk, batchable and latency-tolerant: nothing waits on it, so a
    transfer hop costs nothing the user can feel. That is the opposite of the
    bulk-search case, where transfer decides the answer.
  - Same rule as everything else here: it ships only if an end-to-end benchmark
    beats the multithreaded CPU build while leaving frame time inside §4
    (experiment E3, §8.7b).
- **If GPU scanning is kept:** CUDA through the Driver API (`nvcuda.dll` /
  `libcuda.so`, both installed with the driver) with prebuilt kernels, so
  nothing NVIDIA is redistributed. Vulkan compute for AMD/Intel, Metal on macOS,
  and a CPU fallback everywhere.
- **Out:** GPUDirect Storage (Linux datacenter only), DirectStorage
  (proprietary redistributable, not peer-to-peer; [`compute.md`](compute.md)),
  nvCOMP (proprietary), and CUDA for input or rendering. VT *tokenizing*
  became a GPU candidate on 2026-09-21 (E4, §8.7b); applying tokens to the
  screen stays on the CPU.
- **Rule:** CUDA is one optional backend, detected at runtime, never required.

### 8.7b Work placement: what can and cannot move off the CPU

**Founder observation (2026-09-15):** the CPU sits at 80–99% while the GPU
reads 0–4%. The instinct is right — the silicon is idle — but offload has to
be aimed at work that is genuinely GPU-shaped, and most of what pins the CPU on
an agentic machine is not.

*Measured while writing this section (reference machine, 2026-09-15):*
`nvidia-smi` reported **0% GPU utilization and 1975 MiB of 8192 MiB used**, while
two runaway `find / -iname ... -path *tree-sitter-rust*` processes left over from
an earlier agent session had burned **6.85 and 6.82 CPU-hours** since 10:39,
pinning 2 of 16 logical cores and thrashing the filesystem. The machine was not
CPU-bound by work a GPU could absorb; it was CPU-bound by a bug that nothing
surfaced. That is an argument for per-pane resource accounting (§8.7), not for
GPU compute.

| Work | Placement | Why |
| --- | --- | --- |
| Agent processes, compilers, test runs (`rustc`, `node`, `pytest`) | **CPU, permanently** | Not ours to move, and not data-parallel. Nothing offloads `rustc` to a GPU. Our duty is to *not add* to the load (§8.8) and to make runaway work visible (§8.7) |
| Local AI over agent output | **GPU, out of process** | The largest genuine CPU→GPU transfer available: on the GPU it costs ~0 CPU, on the CPU it would take 8–16 threads |
| Index construction over log segments | **GPU, shipped in fwterm (2026-09-24)** | panelog's search signatures, built by a PTX kernel through `fwcuda`: 13.8 GiB/s at 64 MiB per launch, uploads and downloads included, against 6.1 GiB/s on all 16 CPU threads, at 0.08 CPU-s per GiB against 2.39, and frames unchanged. Details below and in [`compute.md`](compute.md) |
| Bulk unindexed scans | **GPU spike, measure** | Transfer-bound below a threshold; see [`compute.md`](compute.md) |
| Damage/diff and colour passes over large visible regions | **GPU, small win** | Data-parallel but small next to the rows above |
| Glyph rasterization | **CPU, cached** | One cost per glyph, then it lives in the atlas. Only a large CJK font load makes it interesting |
| Cold-segment compression | **CPU first** | [`compute.md`](compute.md) verdict; revisit only if measured |
| VT parsing | **Split (reopened 2026-09-21 on E4 data):** tokenizing is a **GPU candidate**; applying tokens to the screen stays **CPU** | Was "CPU, decided" because the parser is sequential and "transfer alone would exceed the parse cost". E4 measured both claims. Non-string start states converge within 18 bytes, so chunks parse in parallel (strings are handled by a terminator scan). A 1 MiB pinned copy costs 0.6 % of parsing that MiB. Screen apply (≈38 % of emulation time) is sequential per pane and stays on the CPU. Ships only if a GPU tokenizer kernel beats the CPU end to end (next spike) |
| Line-index / newline scanning | **CPU, decided** | Data-parallel, but CPU SIMD does it at tens of GB/s — PCIe transfer would dominate |
| Input handling | **CPU, decided** | Already sub-millisecond; any GPU hop makes it worse |

**The rule this yields:** the goal is not to raise GPU utilization. It is that
**foldwave adds near-zero CPU to a machine the agents have already taken.** GPU
offload is one way to get there. Not doing the work at all (hidden panes keep no
live screen, §8.2) and backing off under pressure (§8.8) are the others, and
they are cheaper.

Every row marked *measure* follows the §8.7a rule: a CPU path, a GPU path, and a
benchmark that picks between them on this machine, right now.

**Experiment E3: CPU attribution (part of M0).** Where does the CPU actually go
during a representative agentic session on the reference machine?

| Step | Measure |
| --- | --- |
| Baseline | A representative session (N agents building, testing, emitting output), CPU time attributed per process tree: agents, compilers, shells, and foldwave itself |
| foldwave internals | Within foldwave, CPU split by stage: pty read, parse, log write, index build, render, governor |
| Under flood | The same during the §4 throughput load, to find which stage grows fastest |
| Offload trial | Index construction moved to the GPU: CPU seconds returned, and the frame-time cost measured against E1's contention numbers ([`compute.md`](compute.md)) |

Output: a table saying what share of a pinned CPU foldwave is responsible for,
and which stage is worth moving. Until E3 runs, the *measure* rows above stay
proposals.

**E3 first run (2026-09-27): the terminal is ~0.5 % of a real session.**
An atrium fleet of 8 Claude Code agents (sonnet, automode), each in a
throwaway worktree of a nativelite package (panelog, vterm, ansi, pty, glyphs,
uwidth, json, otp), ran its package's `python dev.py check`, checked the README
against the source and wrote notes (all 8 checks passed; ~5 min each run).
Run A: fwterm (defaults: pane host, logs) hosts `atrium fleet up`. Run B: a
Windows Terminal window hosts it. CPU is each process's growth over the run,
sampled every 5 s; machine busy from `GetSystemTimes`; 16 logical CPUs.

| | A: in fwterm | B: in Windows Terminal |
| --- | --- | --- |
| wall, machine busy | 309 s, 2,590 CPU-s (52 %) | 324 s, 2,483 CPU-s (48 %) |
| agents (claude + node) | 290 CPU-s (11.2 %) | 274 (11.0 %) |
| atrium (draws the 8 panes) | 60 (2.3 %) | 56 (2.3 %) |
| **outer terminal** | **fwterm 14.7 (0.6 %): window 9.0, pane host 5.7** | **Windows Terminal 13.5 (0.5 %)** |
| shells, console hosts | 57, 28 | 50, 50 |
| Microsoft Defender (`MsMpEng`) | not separated (see below) | 355 (14.3 %) |
| short-lived processes between samples (builds, one-shot tools) | not separated | ~1,054 (~42 %) |

- fwterm costs what Windows Terminal costs for this session, about 0.05 of a
  core, and 5.5 % of what the agents themselves use. Its frames followed
  atrium's output: 5,729 frames over 290 s. The GPU indexer signed nothing:
  the pane host signs its own log (§8.8a), and the log grew by well under
  1 MiB/s.
- So in a real agentic session no foldwave stage is worth moving for CPU: the
  whole terminal is ~0.5 % of the busy machine. The §8.7b *measure* rows
  matter under floods (§4 throughput), not here, and E3's per-stage split
  inside fwterm is moot at this share; it is not measured.
- What does load the machine: builds and one-shot tools (~42 %, mostly
  between samples), Defender scanning the worktrees and build output (~14 %),
  the agents (~11 %), background services (`svchost`, a vendor
  `GameManagerService3` at 138 CPU-s, `PresentMonService` at 68).
- atrium's own drawing is ~4× the outer terminal's; that is atrium's cost,
  relevant when it adopts the engine crates (M2).
- Limits: one run each, on the founder's machine with its services running;
  the recorder's own WMI polling shows as `WmiPrvSE` (~42 CPU-s in B). Run A's
  "other" row was spoiled by the idle process (pid 0), which the recorder then
  excluded, so A's Defender and short-lived rows are not separated; the rows
  shown for A are unaffected.

### 8.7c The control plane: atrium's next release, Claude Code's teams, other terminals

*Proposal, 2026-11-08. Nothing here is a founder decision; the open ones are
listed at the end.* The founder's direction (2026-11-08): atrium's next release
builds out its control plane and its reach into other terminals, and foldwave
integrates with that release exactly, rather than around it.

**What atrium 0.41.0 ships** (read 2026-11-08 at atrium `50717aa`; the atrium
session working on the release confirmed the list; paths are in the atrium repo).

- One control channel per atrium process, bound only under `--allow-ctl`: on
  Windows the named pipe `\\.\pipe\atrium-ctl-<pid>` (`src/ipc/sys_windows.rs:289`),
  same-user only; one JSON line request and one JSON line reply per connection,
  drained from atrium's run loop with no thread (`src/ipc.rs:1-21`). Reads need no
  token; a write needs the caller's `ATRIUM_TOKEN` (`src/ctl.rs:21-31`).
- Every pane atrium spawns gets `ATRIUM_CTL` (the endpoint), `ATRIUM_PANE` (its id)
  and `ATRIUM_TOKEN` (a per-pane capability), added to the environment it inherits
  (`src/pane_spawn.rs:177-197`).
- Verbs (`src/ctl/request.rs:49-95`; table in `docs/control-plane.md:44-69`):
  spawn, list, send, status, kill, respawn, audit; board set / get / list / del /
  claim / release; bus pub / sub / unsub / feed / resolve / topics; and the mod
  protocol hello, report, whoami, inbox, answer, ask, asked, who. Text reaches an
  agent as a bracketed paste typed once the pane is idle, or, with atrium's
  Claude Code mod installed, through the engine's own prompt queue (the mod polls
  `ctl inbox` every 1.5 s, `mod/hooks/ctl.ts:54`).
- The bus and board (`nativelite-abus` 0.2.1) live in the broker process: a ring
  of 512 events of two kinds (`fyi`, `decision_needed`), flushed every 5 s to the
  sidecar fwterm reads today (§8.7). Nothing talks between two atriums, two
  terminals or two machines; a nested atrium is capped by its parent's session
  registry (`src/main.rs:189-245`) and that is all.
- Status comes from files, never from the screen: `agsess` tails each agent's own
  session log, and a mod's `report` is instant. atrium emits OSC 8, OSC 52 and the
  alternate screen, and no title, OSC 7, OSC 9 or BEL (`src/filter.rs`,
  `src/screen.rs:38-40`).

**What atrium 0.42.0 and 0.43.0 shipped, both on 2026-11-08** (tags `v0.42.0`,
`v0.43.0`; `CHANGELOG.md`; read 2026-11-09).

- Title and "needs you" (0.43.0, `src/attention.rs`, atrium issue #19; the
  plan of 2026-09-18): the host's title becomes `atrium · <name> · <state>`
  (`? builder needs you · 2 working`, `● 3 working`, `○ idle`), written only
  when it changes, the host's own title pushed at startup and popped at exit
  with the XTWINOPS title stack (`ESC[22;2t` / `ESC[23;2t`); a pane newly
  waiting on approval (per pane, 30 s cooldown) or a decision newly addressed
  to the human rings: `BEL`, an `OSC 9` toast (`ESC]9;<text>BEL`; the module
  header names fwterm as a host that shows it) and the progress state `OSC
  9;4;2;0` while anything needs you, `9;4;0;0` after. `notify` = `both`
  (default), `bell`, `toast`, `off`. Emitted for every host, not keyed on
  `TERM_PROGRAM`. Children's own OSC 0/1/2 titles are stripped.
- Claude Code's agent teams as atrium panes (0.42.0) through the
  `tmux`-compatible shim ([prior-art](prior-art.md#agent-teams-want-a-tmux-verb-set)),
  a `teams` key (`show` or `off`), and in 0.43.0 the shim's protocol half moved
  to `nativelite-tmuxproto` (§11 row 19). A claude pane that carries `TMUX` is
  launched with `--teammate-mode auto` (split panes inside tmux, in-process
  otherwise) when the claude is 2.1.50 or newer and the user passed no
  `--teammate-mode` of their own; the option is hidden from `claude --help`.
- Certainty status for a claude pane without the mod (0.43.0, issue #16):
  the pane is launched with `--settings <atrium's hooks file>` whose hooks run
  `atrium ctl report status=…` on prompt submit, tool use, permission request,
  stop and session end, so the yellow border lands within a tick.
- The token-free ctl reads are a documented, stable surface for a host
  terminal (0.43.0, issue #20; `docs/control-plane.md`, "Reading the control
  plane from a host"): replies are additive-only, `ok` is always present and
  `{"ok":false,"err":"<text>"}` is the only failure shape, pane ids are stable
  for the session, status words are the agsess vocabulary, the sidecars stay
  as the fallback, and `list` names the answering atrium's version so a host
  keys its expectations on it. Wire-golden tests pin the shapes.

**Still planned on atrium's side.** The model's
own messaging (`SendMessage`, `ListAgents`) routed through ctl (`PLAN-mod.md`
R6); approvals routed to wherever the human is (R10); any Claude Code on the
machine joining a broker as a remote pane (R18). The ctl doorbell and the held
inbox connection (issue #15) are built since 2026-11-09 on `nativelite-ipc`
0.2.0's `bind_waking` and `park` (row 20) and atrium's `e8770c7`, where the
ctl endpoint binds waking and `inbox --wait` is held up to 60 s; unreleased on
atrium's side as of that day.

- Further out (`.atrium-dev/ROADMAP.md:64-73`, "Own-terminal, Phase 2 +
  cross-terminal coordination"): a headless daemon that owns the ptys, the Job
  Object, the pane buffers and the bus and board, with a reattachable front end,
  staged as one shared same-user broker, then addressing, then presence and
  discovery, then cross-machine. atrium's own notes name foldwave as where real
  isolation would come from (`HANDOFF.md:97`).

**Where fwterm stands.** §8.7's watcher reads the sidecars every 2 s and finds
atrium's pane by walking the process tree. A pane gets no identity from fwterm
(the only variable set on a child is the log banner,
[`main.rs:3767`](../crates/fwterm/src/main.rs)), and fwterm understands OSC
133/633 marks and nothing else: no title, no OSC 9, nothing on BEL (`find.rs:95`
and `ansi::marks` see 0x07 only as an OSC terminator). So today atrium cannot
tell it is inside fwterm, cannot ask for attention except through a file fwterm
happens to poll, and Claude Code's agent teams have no backend in fwterm at all,
as they have none in Windows Terminal.

**The fit, in four slices (proposal).** Each is small, verifiable alone, and
none needs a change in atrium 0.41; the first three fit atrium's next release as
planned.

1. *Pane identity.* Every pane fwterm spawns gets `TERM_PROGRAM=foldwave`,
   `TERM_PROGRAM_VERSION`, `FOLDWAVE_PANE` (the pane's id, stable for the
   window's life, `main.rs:5476`) and `FOLDWAVE_WINDOW` (the window's pid).
   atrium adds its variables to the inherited environment, so an agent two
   levels down still sees them. No runtime cost. *Built 2026-11-09*
   (`pane_identity` in [`main.rs`](../crates/fwterm/src/main.rs), set in both
   lanes before the shell's own prompt marks; a pane host gets the window's
   pid as `--host-window` and its pane's id as `--host-id`, so the four read
   the same through a host). Checked for real: `fwterm --pipe -- cmd /c set >
   file`, isolated and `--no-isolate`, each wrote the four variables and the
   window closed with its shell.
2. *Attention.* fwterm renders what atrium's title plan emits, and more of it
   than Windows Terminal does: `OSC 0/2` becomes the pane's title (in the strip
   beside the AGENTS glyphs, and the window title follows the focused pane),
   with the XTWINOPS title stack (`ESC[22;2t` saves, `ESC[23;2t` restores),
   which atrium uses to give the title back at exit;
   `OSC 9;4` sets a progress badge on the pane and the taskbar button's state
   (`ITaskbarList3`); BEL flashes the pane's focus brackets once and raises an
   ask the way a decision does, so Ctrl+Shift+J reaches it; an `OSC 9` toast
   shows in fwterm's own bar (the FIND / PASTE bar style) for a few seconds, and
   as a Windows notification only if the founder wants one (that needs an
   AppUserModelID, so it belongs with packaging). This serves any program, not
   only atrium: a long build's `printf '\a'` becomes an ask. All of it is
   change-gated and per pane, so idle cost stays where it is.
   *Built 2026-11-09.* `nativelite-vterm` 0.5.6 reports what a program says
   rather than draws (`Notice`: `Title` from `OSC 0`/`2` and the XTWINOPS
   stack `CSI 22;2 t` / `23;2 t`, `Bell`, `Toast` from `OSC 9`, `Progress`
   from `OSC 9;4`); fwterm keeps them per pane (`attention.rs`), a pane host
   sends them to the window on its wire (`FromHost::Notice`), and a catch-up
   from the log keeps only the title it ends on, so replayed bells stay
   silent. Shown: the focused pane's title after FOCUS in the strip and as
   the window's title; a bell colours the pane's brackets in the error
   colour for 400 ms, flashes the taskbar button when the window is in the
   background (`FlashWindowEx`) and, in a pane without the focus, raises an
   ask (`pane 2 rang: <title>`) that Ctrl+Shift+J reaches and that clears
   when the pane is looked at; a toast shows on the bottom row for 6 s as
   ` PANE 2 › text` (the newest of any pane; the search and paste bars come
   first) and, with `notify = windows`, also as a Windows notification (row
   21); progress draws a badge over the pane's top right corner (` 40% `,
   ` ! 40% `, ` ... `, ` || 40% `; atrium's needs-you, `9;4;2;0`, is ` ! `)
   and sets the taskbar button through `ITaskbarList3` (an error anywhere
   wins, then indeterminate, then paused, else the focused pane's percent,
   else the slowest pane's). `notify = bar|windows|off` in the settings file
   and the sheet's Attention section. Checked in a window on 2026-11-09
   through a pane host: the title bar followed the program's `OSC 2` and the
   window closed with it; the badge, the flash, the toast bar and the
   taskbar state are unit-tested, not window-checked, and neither is the
   Windows notification. Idle cost not re-measured: the frame's addition is
   one uncontended lock per pane and a few comparisons, and nothing else
   runs unless a notice arrived or one is on show.
3. *fwterm as a ctl client.* When a pane's process tree holds an atrium started
   with `--allow-ctl`, the watcher reads `\\.\pipe\atrium-ctl-<pid>` instead of
   the sidecar: `list` for the roster (role, depth, status), `bus feed --since`
   for events and decisions, `board list` when the strip wants captions (the
   pipe's name for a known pid is `atrium::ipc::address_for(pid)` in atrium
   0.43.0; in the shared crate it is `nlipc::address("atrium", pid)`). Reads
   need no token, so atrium does not change, and the sidecar stays as the
   fallback for an atrium without `--allow-ctl`. Gains: status is atrium's own
   (agsess, or a mod's report) instead of fwterm's reading of a `status=` word;
   captions, context share and cost become available to the strip; latency drops
   from the 5 s flush plus the 2 s poll to the poll alone. Same 2 s cadence, one
   connection per request, so the idle cost measured in §8.7 should not move;
   to be re-measured.
   *Built 2026-11-09* (`ctl.rs`; the watcher in `agents.rs`). Each look at a
   live session asks its atrium `list` over `nativelite-ipc` (`request`, one
   connection, one line each way) after `endpoint_exists` says a server holds
   the name (0.2.1; the crate's client otherwise retries a missing name for
   its 30 s deadline, which is right for `atrium ctl` and wrong for a probe);
   an atrium that does not answer is asked again after five looks, and the
   sidecar carries on meanwhile. From `list`: the roles come from the live
   tree (the snapshot file is rewritten only every 15 s), and atrium's own
   reading of each agent joins the bus's: `waiting-approval` shows as
   waiting, `errored` as failed, `ended` as finished; an open decision and a
   `status=` end word on the bus still win, `working`, `waiting-prompt` and
   `idle` say nothing the strip shows. Building it found that a host's
   token-free `bus feed` answered empty (the server served a caller-less
   request as the operator, who subscribes to nothing); atrium fixed it the
   same hour for 0.45.1 (ask 5 below), so for an atrium whose `list` says
   0.45.1 or later the look also asks `bus feed` (the whole bus every time,
   since a decision's `resolved` flips on an event already read) and takes
   the open decisions and status words from the reply as it took them from
   the sidecar; older atriums keep the sidecar. Captions (`status <id>`'s
   `doing`) are not read yet: one request per agent, and nothing shows them.
   Cost: 2.5 ms of wall time per request against an in-process listener
   polled every 1 ms (the server's tick, not CPU; `ctl::tests`), one or two
   requests per live session per 2 s look; with no atrium running nothing is
   asked, so the idle numbers in §8.7 stand. Not yet checked against a live
   `--allow-ctl` atrium in a window; the feed path needs an atrium 0.45.1 (released 2026-11-09).
4. *Claude Code's teams in fwterm panes.* A `tmux` shim over a host channel:
   fwterm binds `nlipc::address("foldwave", pid)` with `bind_waking`, so a
   shim's request wakes the window's loop instead of waiting for a tick
   (`nativelite-ipc` 0.2.0; atrium's framing and same-user rule; a per-pane
   `FOLDWAVE_TOKEN`), and a small `tmux.exe` in a directory fwterm
   prepends to each pane's PATH answers the verbs Claude Code uses
   ([prior-art](prior-art.md#agent-teams-want-a-tmux-verb-set)): `-V`,
   `new-session`, `split-window` (a 70 % split, printing the new pane's id),
   `send-keys`, `list-panes`, `kill-pane`, `display-message -p`,
   `capture-pane -p`. fwterm sets `TMUX` and `TMUX_PANE` in its panes so the
   detection passes. `capture-pane` is a read of the pane's lines from memory or
   its log, which fwterm already serves to its own views (§8.4); `split-window`
   is `place_panes` with a command, a cwd and an environment, and the new pane
   does not take focus when the call carried `-d`, which Claude Code always
   passes (tmuxproto 0.2.0's `focus` flag), sits beside the pane `-t %N` named
   (0.3.0's `beside`; Claude Code's second and later teammates target an
   existing teammate's pane) and takes the `-l` size when one is given
   (0.3.0's `size`, raw `70%` or `20`; fwterm's split tree keeps a ratio per
   node, `layout.rs`, 0.5 today, so the first teammate's 70 % split can be
   honoured where atrium's equal-share grid ignores it); `send-keys` writes to
   the pane's pty. Result: a Claude Code lead in any fwterm pane spawns its
   teammates as fwterm panes, each logged, searchable and present in the strip,
   with no atrium running. When atrium is the broker, atrium's shim must win
   inside its panes (it prepends its own directory and owns the trust ladder),
   and atrium's `spawn` could ask fwterm's channel for a real pane instead of
   tiling one on its own screen; that is the first thing the two programs agree
   on, below.
   *Built 2026-11-09* (`team.rs`). The window binds `nlipc::address("foldwave",
   pid)` with `bind_waking` and polls it in its loop (and, since the doorbell
   rings on connect before the line lands, looks again every 5 ms for 150 ms
   after a wake that showed nothing). Every pane is born with
   `TMUX=<endpoint>,<window pid>,0`, `TMUX_PANE=%<pane>`, a 128-bit
   `FOLDWAVE_TOKEN`, `CLAUDE_CODE_TMUX_TRUECOLOR=1` and a `PATH` led by
   `%LOCALAPPDATA%\foldwave\shim`, where `tmux.exe` is a hard link (or copy)
   of fwterm itself, refreshed when fwterm changes; a pane host gets the token
   and the shim path on its command line. Started under the name `tmux` (or as
   `fwterm --tmux-shim …`), fwterm parses and answers with
   `nativelite-tmuxproto` 0.3 (0.4 since 2026-12-06, built against unchanged;
   **not built:** its `respawn-pane` and placeholder split, which Claude Code
   2.1.325 and later use to start a teammate, so fwterm still refuses the
   respawn and a team from those versions does not start in its panes) and a
   `Broker` of one JSON line each way to the window: `list` (every pane with its parent, role and title; the crate
   narrows it to the caller and its children), `spawn` (a split of the pane
   `-t %N` names if the caller may see it, else of the caller; across or
   down by the pane's aspect; the target keeps `1 - l` of the room for `-l
   70%`, `layout::split_with`; no focus for `-d`; the pane's parent is the
   caller and its role the `--agent-name`), `kill` and `send` (text then
   Enter), the last two only inside the caller's subtree. A request whose
   token is not its pane's is refused; `capture-pane` is refused by the
   crate. A claude started as a pane's program gets `--teammate-mode auto`
   when the installed Claude Code is 2.1.50 or later (probed once with
   `claude --version`) and the user passed no mode; one typed into a shell
   needs `teammateMode: auto` in Claude Code's settings, since fwterm cannot
   add flags to what a shell runs. Checked in a window on 2026-11-09 with a
   pane script issuing Claude Code's own argv: `-V` → `tmux 3.5a-fwterm`;
   `split-window -d -t @0 -h -l 70% -P -F '#{pane_id}' -- …` → `%1` in
   26 ms, beside the lead, the lead keeping the keyboard; `split-window -d
   -t %1 -v …` → `%2` beside the teammate; `list-panes` → `%0 %1 %2`;
   `display-message -p '#{session_name}:#{window_id}.#{pane_id}'` →
   `foldwave:@0.%0`; `send-keys`, `kill-pane` (then `%0 %2`, then `%0`);
   `capture-pane` exit 1. Not yet run with a real Claude Code lead and a team
   task (that is the founder's beta check, or an atrium fleet); the shim
   speaks the verbs and values read from `claude.exe` 2.1.289. Two things to
   know: fwterm is a windowed program, so a shell that runs `tmux` by hand
   does not wait for it unless its output is piped (Claude Code always pipes
   and reads the exit code; `tmux -V | more` from cmd shows it), and typing
   into a pane whose program waits on a key (`timeout`) ends that wait.

**With atrium's daemon (later; atrium decides its shape first).** When `atriumd`
exists, fwterm is the reattachable front end atrium's roadmap wants: it attaches
over the broker's pipe, every daemon pane becomes an fwterm pane (drawn on the
GPU, logged, searched), and the strip reads the one shared bus for every fwterm
window on the machine, so an ask raised in another window is one Ctrl+Shift+J
away. That is what "cross-terminal" means for the human at the keyboard. fwterm
already streams panes from a process it shares no memory with (the pane host
wire, [`wire.rs`](../crates/fwterm/src/wire.rs): row diffs over a pipe, §8.8a);
the daemon's pane stream and fwterm's host wire should be one format, or
trivially mapped, decided together before either side builds. Approvals routed
to the focused pane (atrium's R10) land in fwterm as a bar with y / n / always
keys, answered back over the channel.

**What foldwave asks of atrium's release**, and what the atrium session
answered the same day (facts checked by it at atrium `8011dd9`; it stressed
that the commitments are the founder's call, raised to them, and nothing below
is a promise to build).

1. Keep the pipe name `\\.\pipe\atrium-ctl-<pid>` and the token-free reads
   stable, and document them as the surface a host terminal reads. *Answer:*
   the pipe name is current; the token-free verbs are exactly `list`, `status`,
   `audit`, `board get`, `board list`, `bus feed`, `bus topics`
   (`src/ctl/request.rs:140-166`, `Cmd::is_read_only`). At the time they
   carried no stability promise. **Done in 0.43.0** (issue #20): the promise
   above, with the sidecar as the documented fallback. Slice 3 builds on it.
2. Emit the title and needs-you sequences when `TERM_PROGRAM=foldwave` exactly
   as for Windows Terminal; fwterm renders all four, the toast included.
   *Answer:* not built at the time; on a build-or-retire list. **Built in
   0.43.0** (issue #19), and emitted for every host, so no keying was needed.
   Slice 2 renders exactly those sequences, the title stack included.
3. Pass the host's `FOLDWAVE_*`, `TERM_PROGRAM*` and `TMUX*` variables through
   to its panes unchanged, and prepend its own `tmux` shim directory so atrium's
   shim is the one its agents find. *Answer:* passthrough holds today
   (`pane_base_env` is additive and nothing clears the environment in
   `pane_spawn.rs` or `spawn.rs`); the shim and any PATH prepend did not exist
   yet. **Shipped in 0.42.0**: atrium prepends its shim directory in claude
   panes of ctl sessions with `teams = show`, so inside atrium its shim wins,
   as the founder decided (§11 row 19).
4. In the daemon design, make "the host supplies the pane" a first-class
   option: `spawn` asks `FOLDWAVE_CTL` when it is set, and the pane stream
   format is agreed with foldwave. *Answer:* no current plan in atrium; the
   proposal stays here for the founder to pick up.
5. (Slice 3, 2026-11-09.) Serve a host's token-free `bus feed` as the whole
   bus: served as the operator, who subscribes to nothing, it answered
   empty, so the documented host read gave a host nothing. *Answer:* fixed on
   atrium's main the same hour and shipped as 0.45.1 (2026-11-09): with no caller the feed is every
   event past `since`, oldest first, each with its `kind` and `resolved`
   (open decisions are `decision_needed` and not `resolved`); the host-read
   section of `control-plane.md` gains the bullet and an e2e pins it. fwterm
   keys on `list`'s `atrium` being 0.45.1 or later.
6. (Slice 3.) A way to learn that nobody holds an endpoint without waiting:
   `nativelite-ipc`'s `request` retries a missing name for its 30 s deadline.
   *Answer:* `nativelite-ipc` 0.2.1 adds `endpoint_exists(addr)`, one system
   call that connects nothing (`WaitNamedPipeW` with no wait; a stat of the
   socket file on unix); fwterm uses it before every read.

**State of atrium's side** (first from the atrium session at main `f180ef5`
on the evening of 2026-11-08, then re-read from the repo on 2026-11-09 at
`289349e`, the 0.43.0 release, again at `58bc786` on its main, and at
`5b4f89e`, the 0.45.0 release, on 2026-11-09; issue numbers are on
`nativelite/atrium`).

- 0.42.0 and 0.43.0 both shipped on 2026-11-08 (what each holds is above).
  0.44.0 (2026-11-08) carries #15 (the ctl doorbell, `inbox --wait`), #17
  (`spawn --here --beside`, the shim's `-t %N`), `--no-focus` and the bench
  scenario; 0.45.0 (2026-11-09) proportional splits (`spawn --here --size`,
  the shim honours `-l`, so the first teammate's 70 % holds), a Rust floor of
  1.81, and a dead ctl channel said once on the bar. 0.45.1 (2026-11-09, 07:21 UTC): a caller-less `bus feed` is the whole bus
  (ask 5).
- #13, the shared tmux verb crate (§11 row 19): done. `nativelite-tmuxproto`
  0.1.0, 0.2.0 and 0.3.0 are all on crates.io (the last two went up on
  2026-11-09); atrium's main depends on 0.3 by version and path, the org
  convention. The parsing, the `#{…}` expansion, the
  POSIX-sh word split (so no shell is needed, Windows included) and the
  `Broker` trait a backend implements all live there.
- #16 (certainty status through settings hooks), #19 (attention) and #20 (the
  stable host-read surface): closed, in 0.43.0. #17 (teams follow-ups) shipped in
  0.44.0 (`c1641ca`: `ctl spawn --here --beside <pane>`, and the shim honours
  `split-window -t %N`; `-l` was accepted and ignored there, and 0.45.0
  honours it as `--size`), as did #21's bench scenario (`c80897e`, eight
  tiled panes plus ctl polls, `ATRIUM_BENCH_BIN`).
- #14, `nativelite-ipc` (§11 row 20): done on 2026-11-09, `nativelite-ipc`
  0.1.0, on crates.io the same day; atrium's `src/ipc.rs` is now a facade
  over it. The API is in row 20. #15 (the ctl doorbell and a held inbox
  connection) is built: `nativelite-ipc` 0.2.0 (`bind_waking`, `park`; row 20)
  and atrium `e8770c7` on main, where the ctl endpoint binds waking and
  `inbox --wait` is held until a delivery lands or 60 s pass, and the Claude
  Code mod keeps one `inbox --wait` open in place of its 1.5 s poll.
  Shipped in atrium 0.44.0; 0.2.0 and 0.2.1 (`9848234`, `endpoint_exists`;
  ask 6) are on crates.io (2026-11-09).
- The pipe name and the token-free verb list are unchanged since the morning.
  The `teams` key (`show` or `off`, config and per fleet): the shim's directory
  is prepended only for claude panes in ctl sessions with `teams = show`.

**Values fwterm's shim matches** (so a Claude Code lead moves between hosts
without surprises; from atrium's shim, read against `claude.exe` 2.1.289):
`TMUX=<endpoint>,<host pid>,0` (Claude Code reads the first field as the socket
and may hand it back as `-S <path>`, so the shim accepts and ignores `-S`, `-L`
and `-f`); `TMUX_PANE=%<pane id>`; pane ids `%N`, one window `@0`;
`#{session_name}` is the host's name (atrium uses `atrium`, fwterm would use
`foldwave`), and Claude Code validates `display-message -p
'#{session_name}:#{window_id}.#{pane_id}'` against
`^[A-Za-z0-9_.-]{1,64}:@?\d+\.%?\d+$`; `tmux -V` prints `tmux 3.5a-<host>`
(major 2 or more required); `CLAUDE_CODE_TMUX_TRUECOLOR=1` set beside, or
Claude Code drops to 256 colours. PATH: atrium prepends
`%LOCALAPPDATA%\atrium\shim`, holding a `tmux.exe` that is a hard link or copy
of its own binary, refreshed when the binary changes; fwterm would do the same
under its own folder. The teammate's argv arrives as one sh-quoted string after
`--`, and its role is its `--agent-name`. A claude launched into a pane that
carries `TMUX` gets `--teammate-mode auto` appended when it is 2.1.50 or newer
and the user passed no `--teammate-mode` (atrium 0.43.0 does this; fwterm's
shim does the same, or Claude Code's teams stay in-process). `capture-pane` is
refused by the shared crate itself (exit 1), and its reason settles the
question raised earlier here: a host should never hand one pane the text of
another, since a teammate could read its lead's screen. fwterm follows the
crate; its own views keep reading the pane's log for the human, which is a
different thing.

**Decided (founder, 2026-11-08; §11 rows 19 and 20).** Both shims are built
and share one small crate for the tmux verb parsing, atrium's shim inside
atrium's panes and fwterm's everywhere else. atrium's `ipc` module moves to a
shared `nativelite-ipc` crate after atrium 0.42.0 ships, and fwterm's host
channel and ctl client build on that crate.

**Also decided (founder, 2026-11-08 evening; §11 rows 21 and 22):** Windows
notifications too, if a zero-dependency route is clean (the bar toast ships
regardless), and the slice order above stands, slices 1 and 2 starting now.

**Still open for the founder.** Nothing on the crates: `nativelite-tmuxproto`
0.1.0 to 0.3.0 and `nativelite-ipc` 0.1.0 and 0.2.0 are all on crates.io as
of 2026-11-09 (fwterm depends on both by version and path, the org
convention; `nativelite-ipc` 0.2.1 went up on 2026-11-09 too). atrium 0.45.1,
the host's whole-bus feed, shipped the same morning. Nothing waits; all four
slices are built (2026-11-09). What remains is the founder's check in a window
(§10 M5 status) and, later, the daemon front end on atrium's timetable.

### 8.7d What agent CLIs expect of a terminal, and what fwterm lacks (proposal, 2026-12-06)

*Proposal. The founder asked for "what could be done" to make foldwave the
best terminal for agentic and futuristic work, and said to write it up and
begin (2026-12-06). [`philosophy.md`](philosophy.md) already covers
speed and efficiency, so this section covers what it does not: the protocols
agent CLIs rely on, an agent layer that works without atrium, and the
workspace basics fwterm is missing. The field this is judged against is in
[prior-art](prior-art.md#the-field-on-2026-12-06).*

**The audit (2026-12-06, read from the code; nothing here measured).** fwterm
builds on `ansi` 0.4.1 and `vterm` 0.5.6. vterm's `osc()` keeps OSC 0, 2 and
9 and drops every other OSC (`vterm-rs/src/term.rs:287-303`). Its `csi()`
ignores every `>`, `<` and `=` sequence, and every `?` sequence other than
`h`/`l` (`term.rs:676-688`). DCS and APC strings are dropped. The only
queries answered are DA1 and the cursor position (`fwbench::terminal::Watcher`,
used by the pane reader, `main.rs:3665-3678`).

| Area | Status | What is missing |
| --- | --- | --- |
| Keys | **broken for agent CLIs** | `key_bytes` (`main.rs:787-802`) has no modified forms, so Shift+Enter sends what Enter sends, and Ctrl/Shift/Alt+arrows send what the plain arrows send. F1-F12 are not sent at all. Alt+letter sends nothing (the window drops `WM_SYSCHAR`). No kitty keyboard protocol |
| Feature queries | no | DA2, XTVERSION, XTGETTCAP, DECRQM and OSC 10/11/12 get no reply. A program cannot learn that fwterm supports synchronized output (it does) or whether the background is dark |
| OSC 8 links, URL click | no | Dropped. `ansi`'s `Cell` carries only a character and a style |
| OSC 52 clipboard | no | Dropped |
| OSC 7 cwd | no | Dropped. A split starts in the shell's home, not where the pane was |
| Focus reports (?1004) | no | The window layer has no focus event |
| OSC 7501 program status | no | Dropped. See below |
| OSC 133 | partial | A, B, C, D and D's exit code are read. `aid=`, `cl=` and click events are not |
| OSC 9, 9;4, titles and the title stack | yes | Built in §8.7c slice 2 |
| Synchronized output (2026), bracketed paste, alternate screen, SGR mouse | yes | 2026 is not reported to DECRQM. Only the left button and the wheel are reported to programs, and motion without a button is not |
| Graphics (kitty, sixel, iTerm2), grapheme clusters, colour emoji, cursor shapes, styled and coloured underlines, colon-form truecolor | no | Zero-width joiners and VS16 are dropped (`term.rs:551-560`). Emoji draw as grey coverage |

**OSC 7501 is the single most valuable addition.** Claude Code's terminal
page (re-read 2026-12-06) says that a terminal implementing the Program Status
Protocol "can show whether each interactive Claude Code session is working,
waiting on you, or done", that there is "nothing to turn on in Claude Code",
and that it needs v2.1.295 or later
(https://code.claude.com/docs/en/terminal-config.md). The same page says
Claude Code sends a desktop notification only to Ghostty, kitty and iTerm2
and "nothing" to other terminals by default, so without 7501 fwterm learns
nothing from a Claude Code pane unless an atrium runs it. With 7501 the
strip's agent glyphs, the ribbon and Ctrl+Shift+J (§8.7) work for every
Claude Code pane and any other program that speaks the protocol. Atrium's
bus stays the richer source where it exists.

**Proposed work, in order.** Each item is its own slice with its own tests,
and each is checked in a window before it is called done.

| # | Slice | Touches | Done when |
| --- | --- | --- | --- |
| W1 | **Keys an agent CLI can read.** Modified arrows, Home/End/PgUp/PgDn and F1-F12 in xterm's form (`CSI 1;<mod>A`, `CSI 15;<mod>~`); Alt+key as ESC plus the key; the kitty keyboard protocol (flags pushed, popped, set and queried per screen; the disambiguate flag at least, so Shift+Enter is `CSI 13;2u`); a pure `keys` module that encodes, unit-tested against kitty's tables | fwrender (Alt characters and modifier state per event), vterm (the flag stack, carried over the wire for pane hosts), fwterm | Claude Code inserts a newline on Shift+Enter in a pane on Windows and on Linux; vim and a shell still get what they got before for the unmodified keys |
| W2 | **Answer the probes.** DA2, XTVERSION (`fwterm <version>`), DECRQM for the modes vterm keeps (2026 among them), OSC 10/11/12 queries from the theme, the kitty `CSI ? u` query (the 7501 `?` query moved to W3, see below) | the reply path the pane reader already has; vterm for mode state | each query, sent from inside a pane, gets the documented reply (a test per query, and a probe script in a window) |
| W3 | **OSC 7501 into the agent layer.** Answer the `OSC 7501 ; ?` query (`OSC 7501 ; ? ST`), then each pane's last status (idle, working, done, blocked with its kind and message, error) becomes an agent glyph and, for blocked, done and error, an ask; a status ends when its process exits or at the next OSC 133 A, as the specification says | vterm (`Notice::Status`), wire, `agents.rs`, the strip | a real Claude Code ≥ 2.1.295 in a pane shows working, then waiting on you, then done, without atrium |
| W4 | **Links, clipboard, cwd, focus.** OSC 8 per cell and plain URL matching, opened with Ctrl+click; OSC 52 set (query refused by default, since it would hand the clipboard to any program); OSC 7, with new splits starting in the pane's directory; focus reports | ansi (a link id per cell), vterm, fwrender (a focus event), fwterm | each checked in a window, and the hidden-pane and pane-host paths carry the new state |

**ConPTY is transparent to all of this (probed 2026-12-06).** OpenConsole sits
between fwterm and every Windows program, so a probe checked what the bundled
package (1.24.260710001, through its `conpty.dll`) does with each piece. A
pseudoconsole was opened with `nativelite-pty`, the probe answered OpenConsole's
DA1 and cursor queries, and `node` (24.13.0) was the program. On output, every
sequence came through byte for byte, in order: `OSC 7501;?` and
`OSC 7501;working`, OSC 8, OSC 52, OSC 7, `CSI > 1 u`, `CSI ? u`, `CSI > c`,
`CSI > q`, `CSI ? 2026 $ p` and `OSC 11;?`. On input, a Node program in raw
mode received exactly what was written: `CSI 13;2u`, `ESC CR`,
`CSI 27;2;13~`, `CSI 1;2A` and `ESC x` all arrived unchanged. A
win32-input-mode Shift+Enter (`CSI 13;28;13;1;16;1_`, which OpenConsole asks
for with `?9001h`) arrived as a plain `\r`, the same as Enter, so that route
does not help Node programs. So fwterm encodes keys and answers queries in plain
VT, the same way on Windows as on Linux, and the bundled ConPTY needs no
upgrade for W1 to W4. One question is left for W2: whether a reply fwterm
writes reaches a program that is reading it as a reply, rather than as typed
input. It arrives as typed input, and that is how every terminal on Windows
answers.

**W1, built 2026-12-07.** [`keys.rs`](../crates/fwterm/src/keys.rs) encodes
a key by the modes the program asked for, and
[`keymode.rs`](../crates/fwterm/src/keymode.rs) reads those modes from the
pane's output: DECCKM, and the kitty flag stacks (one per screen, entries
capped at 16), with `CSI ? u` answered. Only flag 1 is supported, so flags a
program pushes are masked to it and a query reports what is in force. The
scanner runs on the pane's reader over every byte, beside the Watcher
(whose DA1 reply goes after the kitty one, the order the detection handshake
needs), so a hidden, shed pane still answers and still tracks its modes. A
pane host tells the window its modes with a new wire message
(`FromHost::KeyMode`, tag 7), sent when they change. A host that crashes
resets them. fwrender reports a character typed with Alt held as
`Event::AltChar`, from `WM_SYSCHAR` on Windows and on Wayland from what the key
would type without Alt. Where fwterm already binds a key (Alt+arrows, Alt+Shift
splits, Ctrl+Shift chords, Ctrl+Up/Down, Shift+PgUp/PgDn, plain F1), the
binding is kept. A key's typed character is dropped only when its own key
was encoded: the drop is cleared at every key press, so a key that types
nothing can no longer swallow the next key's character. *Checked:* 22
new unit tests. Gate green (462 tests), against the released `abus`, and a
Linux type check (`--target x86_64-unknown-linux-gnu`). In a window, through
the bundled ConPTY, on both lanes (pane host and `--no-log`), a Node program
that pushed flag 1 received exactly: `CSI ? 1 u` then DA1's reply; Enter
`\r`; Shift+Enter `CSI 13;2u`; Alt+x `CSI 120;3u`; Shift+Up `CSI 1;2A`; F5
`CSI 15~`; Escape `CSI 27u`; Ctrl+A `CSI 97;5u`. After it popped: `\r`,
`\r`, `ESC x`, `CSI 1;2A`, `CSI 15~`, `ESC`, `^A`. Keys went in as posted
`WM_KEYDOWN`s, with Shift, Alt and Ctrl set in the window thread's key state
through `AttachThreadInput` and `SetKeyboardState`, so no real input was
made. **Claude Code 2.1.325 in a pane:** "hello", Shift+Enter, "world" typed
into its prompt (never submitted) left the prompt holding two lines, `❯ hello`
and `world`, read by replaying the pane log through vterm. Claude Code pushed
the kitty flags itself, and its output carries OSC 7501, which W3 is to read.
*Not checked:* a real keyboard on a non-US layout (the kitty code of a shifted
punctuation key is the character, not the unshifted key, since which key
typed it is not known), Wayland in a window, and the kitty flags beyond 1.

**W2, built 2026-12-07.** [`probes.rs`](../crates/fwterm/src/probes.rs)
answers DA2 (`CSI > 0;10;1 c`, Windows Terminal's), XTVERSION
(`DCS > | fwterm <version> ST`), DECRQM for the twelve private modes vterm
keeps (set 1, reset 2, others 0; ANSI modes 0), and OSC 10, 11 and 12 with the
theme's text and background colours, each reply ending as its query did.
The colours are set before the first pane starts, passed to a pane host as
`--host-colors`, and sent again (`ToHost::Colors`, tag 16) when the settings
sheet changes the theme. Answering `OSC 7501 ; ?` moved to W3. The
specification makes that reply mean the terminal follows programs' status,
and a research pass reports that Claude Code then stops putting its status
glyph in the title, which is where the strip shows it today (unverified). So
it ships with the code that shows the statuses. All
the scanners that must see every byte now share one tokenizer
([`seq.rs`](../crates/fwterm/src/seq.rs)): one pass per chunk, and nothing
allocated for a sequence that is not one of theirs. That fixed a cost W1 had
shipped. W1's scanner built a parameter list for every CSI and measured
**399 MiB/s** median (p90 342) on SGR-dense output (a sequence every ~16
bytes), about one pane's pipe-lane speed. The shared scan, keyboard modes
and probes included, measures **1,256 MiB/s** median (p90 1,211) on the same
input and **4,448** (p90 4,126) on plain text. Each figure is 41 samples of
16 MiB, release build, from `probes::bench` and a scratch build of W1's
`keymode.rs`. End-to-end throughput was not re-measured.
*Checked:* 13 new unit tests (`seq`, `probes`; `keymode` and `wire`
updated); gate green (475 tests) and a Linux type check. In a window, on both lanes, with the bundled ConPTY and no input
sent, a Node probe asked `CSI ? u`, `CSI > c`, `CSI > q`, `CSI ? 2026 $ p`,
`OSC 11 ; ? ST`, `OSC 10 ; ? BEL` and DA1, and got each answer once, in that
order, before DA1's: `?0u`, `>0;10;1c`, `fwterm 0.3.0`, `2026;2$y`, Mirai's
`060b12` and `dff6ff`. After it set 2026 it got `2026;1$y`. OpenConsole added
no replies of its own. *Not checked:* a theme change reaching a running pane
host in a window (the message is unit-tested on the wire), and XTGETTCAP,
which is still unanswered.

**W3, built 2026-12-07.** [`status.rs`](../crates/fwterm/src/status.rs)
reads the Program Status Protocol, revision 0.4. Reports are parsed with
the specification's limits (4096-byte sequence, 2048-byte message, 64
records a pane), its own base64 decoder, a whole report refused for a
control character or bad base64, and invisible formatting taken out of
text shown outside the grid. A pane keeps records by id, with clearing
beneath an id, app inherited from an ancestor, and the least recently
updated record dropped past the cap. It shows one summary, the record that
most needs the human: blocked, then error, done, working, idle. The probe
scan follows the reports over every byte, so a hidden, shed pane's agent
still reports. It answers `OSC 7501 ; ?` with `OSC 7501 ; ?`. A shell
prompt (OSC 133 A) ends working and blocked records, and RIS ends all of
them. A pane host sends the summary when it changes (`FromHost::Status`,
tag 8), and a crashed host clears it. The window shows each reporting
pane's program in the strip's AGENTS roster, named by its app: a dim ● for
idle, ● working, ◆ blocked, ✓ done, ✗ error. A blocked, done or error
summary is an ask (Ctrl+Shift+J, the strip's ask line) until its pane has
had the focus, and again when it changes, as a bell's is. Two fixes came
out of the check. The strip is now read again as soon as a status changes:
the window may sleep until the next event, so a status that then held
still showed late or not at all. And the reader no longer sets `pending`
before the end of its chunk: that made the chunk's own wake be skipped, so
an in-process pane's status-only output never woke the window (W1's
keyboard modes had the same flaw, with no visible effect).
`FOLDWAVE_TRACE_STRIP=FILE` appends each new strip line to FILE, so a check
can read the strip without a screen capture. *Checked:* 12 new unit tests,
gate green (487), and a Linux type check. In a window, with `--panes 2`, a
probe in each pane reported working, blocked (permission, "Allow
Bash(ls)?"), done ("Tests pass") and idle. On both lanes the strip read
● ●, ◆ ◆, ✓ ✓, then dim ● ●, and only the pane without the focus asked:
`CTRL+SHIFT+J › probe: Allow Bash(ls)? (fwterm pane 2)`, then
`probe finished: Tests pass (fwterm pane 2)`, gone at idle. **Claude Code
2.1.325 in a pane, no atrium:** it asked `OSC 7501 ; ?` once and, answered,
reported `idle`, `working` and `done` with `app=claude-code`. The strip
showed a dim ●, then ●, then ✓, for the prompt "Run the shell command:
echo hi", which ran without asking (manual mode allowed it), so a real
`blocked` was not seen. Keys went in as posted characters, not real input.
*Not checked:* a real Claude Code permission prompt as ◆; Ctrl+Shift+J
pressed for a status ask (it goes through the same `next_to_show` as the
others); whether Claude Code then drops its title glyph (the research pass's
claim). OSC 9;4 is not mapped onto the records, which the specification
allows.

**W4 is split in two.** OSC 8 needs a link on each cell, and the cell is
ansi-rs's (`Cell { ch, style, width }`), which atrium, fwbench and fwbisect
also build; vterm drops OSC 8 today, and the wire sends rows as style runs.
So the plain links come first, in fwterm alone, and OSC 8 follows with the
engine change and its dependents listed (W4b).

**W4a, built 2026-12-27: plain links.** [`links.rs`](../crates/fwterm/src/links.rs)
finds the `http://` or `https://` URL under the pointer: sentence
punctuation and an unmatched closing bracket after it are left out, and a URL
that touches a row's last column continues on the next row (the rows do not
say which lines wrapped), up to 8 rows. Ctrl+click opens it; Ctrl+Shift+click
while the program has the mouse, as Shift is foldwave's there.
`fwrender::{win,wl}::open_link` opens it with `ShellExecuteW` or `xdg-open`
and refuses any other scheme, so a click can start a browser and nothing
else. Tested: the finder's unit tests. *Not checked:* in a window (a real
Ctrl+click opens a browser on the founder's machine, so it waits for the
founder); no underline or hand pointer on hover yet.

**W4b, built 2026-12-27: OSC 8 links, beside the cells (founder's choice:
additive, nothing outside foldwave changes).** nativelite-ansi 0.4.2 keeps,
per screen row, a sorted list of link spans and a table of the URIs they
name; `Cell` and `Style` are unchanged, so atrium, fwbench and fwbisect
build as they are (atrium checked with `cargo check`, untouched; fwbisect
not built). A row's links move with it when it scrolls, into the history
included; any write of cells removes the links under it. Cost
(`feed_throughput`, median of 5, same machine): 923 -> 903 MiB/s without
history, 407 -> 398 with a 10,000-line history, 876 -> 867 for a region
scroll. nativelite-vterm 0.5.7 reads `OSC 8 ; params ; URI` and links what
it prints (both cells of a wide glyph), keeps links across a resize and
into the alternate screen, and ends a link on a bad URI. The pane-host wire
carries each changed row's links by URI (`Update::links`), compared per row
as last sent; the window's mirror re-links them. Ctrl+click prefers an
OSC 8 link under the pointer, if it is `http(s)`, over W4a's URL matching.
Tested: ansi's span and screen tests, vterm's `tests/links.rs`, and a
sender-to-mirror test through the wire. *Limits:* links do not follow
characters an insert or delete (ICH/DCH) moves; they are not in vterm's
checkpoints, nor in scrollback lines the window fetches from a pane host;
the `id=` param is not kept. *Not checked in a window:* Ctrl+click on an
OSC 8 link (it opens a browser on the founder's machine).

**W4c, built 2026-12-27: clipboard, directory, focus.** All three are read
by fwterm's own scanner (`probes::Scanner`, beside OSC 7501), not vterm,
whose `Notice` atrium matches exhaustively, so no engine crate changed.
- *OSC 52* ([`oscs.rs`](../crates/fwterm/src/oscs.rs)): base64 UTF-8 text
  up to 768 KiB goes on the clipboard, every selection name (`c p q s 0-7`)
  being the clipboard as in Windows Terminal. The query (`?`) is never
  answered, and an empty or broken payload leaves the clipboard alone. The
  scanner carries an OSC 52 across reads up to its limit
  (`seq::OSC52_CARRY_MAX`); other sequences keep 4 KiB.
- *OSC 7*: a `file://` URL whose host is empty, `localhost` or this machine
  names the pane's directory, percent-decoded, `/C:/x` read as `C:/x`. A new
  split starts there if the directory exists (`SpawnAs::cwd`: the pane
  host's own directory, the pipe child's, or `Pty::spawn_full`'s).
- *Focus reports*: `?1004` is followed by `keymode` (bit 6 of the packed
  mode, so it crosses to pane hosts on the existing `KeyMode` message) and
  reported by DECRQM. fwrender has a new `Event::Focus` (`WM_SETFOCUS` /
  `WM_KILLFOCUS`; Wayland's keyboard enter / leave). The pane that loses the
  focus, to another window or another pane, gets `CSI O`, the one that gains
  it `CSI I`.
- The wire has `FromHost::Clipboard` and `FromHost::Cwd`.

Checked in a window (hidden, pane hosts on, a Node probe as the pane's
program, no capture): the clipboard read `fwterm-osc52-check ✓` after the
probe's OSC 52 (the founder's clipboard saved and restored around it); a
posted `WM_KILLFOCUS` then `WM_SETFOCUS` reached the probe as `CSI O` then
`CSI I`. *Not checked in a window:* a split starting in an OSC 7 directory
(unit tests cover the parsing; the spawn passes the directory on). fwrender's
Wayland change type-checks for Linux and was not run there.

**After W1-W4 (proposals, not ordered).**
- *An unread queue.* A ring on each pane with something unread (a 7501
  status, OSC 9, the bell) and one key for the newest, as cmux has.
- *Claude Code's own agent list* (`claude agents --json`, per a research pass;
  not yet read here) as a second source beside atrium's bus.
- *`fwterm notify`*, so a hook in any agent CLI can mark its pane (the pane's
  identity is already in its environment, §8.7c slice 1).
- *Workspace basics.* Tabs or workspaces (§3's non-goal is "tabs-as-a-service",
  not tabs; the founder's call), a command palette, font size keys, keys to
  resize panes, input to several panes at once.
- *Restoring a session.* Layout, each pane's directory and, for agent CLIs, a
  resume command (`claude --resume <id>`); the scrollback is already on disk.
- *What only foldwave can do.* Scrub a pane back through time from its log and
  checkpoints; let an agent ask the terminal what failed and where (the
  blocks and the index exist, through the control channel); send a failed
  command's block to an agent pane the user picks (foldwave hosts the agent,
  it does not become one, §3); review an agent's diff with comments sent back
  to its pane; Ctrl+click a `file:line` to open it in the user's editor.

**Open for the founder.** Whether tabs are in scope (§3); whether OSC 52
queries are ever allowed; the order after W4.

### 8.7e Tokens as a resource, and where foldwave ends and atrium begins (proposal, 2026-12-28)

*Proposal. The founder raised both halves (2026-12-22): that context is
expensive and foldwave should make models and agent CLIs cheaper to use, and
that atrium sits on top, so foldwave has to be right "if they use Atrium or
not". Nothing below is a founder decision; the open ones are at the end.
Facts about Claude Code, with their sources, are in
[prior-art](prior-art.md#what-a-claude-code-session-pays-for-read-2026-12-28).
The first step is to measure; the first measurement (2026-12-27, 8
sessions) is under the slices, and T4 is built.*

**The line between the two (proposed).** foldwave owns the machine: what
programs print, their processes, the logs, search and drawing. atrium owns the
team: roles, messages, trust, who does what, and each agent's budget. The
test for a new feature is whether it has to know *why* an agent does
something, or speak to one. If so, it is atrium's.

| | foldwave alone | With atrium, foldwave also shows | Stays atrium's |
| --- | --- | --- | --- |
| Status | OSC 7501 per pane (§8.7d, W3) | atrium's own reading of each agent (§8.7c, slice 3) | acting on it: nudging, respawning |
| Attention | bell, toast, asks, Ctrl+Shift+J | decisions from the bus | who a decision is addressed to |
| Command output | recorded whole, searched, given back when asked for | nothing more | findings shared between agents |
| Context and money | what the machine can see: output size, repeated runs, how long an agent has waited | context fill and cost, which atrium's mod reports | model and effort per role, budgets, when to checkpoint |

Three rules follow. foldwave is complete without atrium, for any agent CLI.
What atrium already knows is read from atrium, never worked out a second
time. And a feature both could hold goes to the lower one, foldwave, when it
needs only bytes and processes.

One gap on atrium's side: its mod reports context fill and cost to it and its
overview shows them, but no reply a host terminal can read was found carrying
them (read at atrium `75b81a8`). That column needs a small, additive change
there.

**Where the tokens go.** Every request carries the whole conversation, so a
result is paid for once when it enters and again, at the cached rate, on
every request after it until the conversation is compacted or cleared. Four
kinds of waste follow. How large each one is on the founder's work is
**unknown**.

1. *Output nobody needed.* A long build or test log enters the context in
   full, up to Claude Code's inline limit.
2. *Running it again to see the rest.* A failing command past about 10,000
   characters comes back as its head and tail, with no file to read the
   middle from. The likely next step is to run it again.
3. *Going cold.* An agent left waiting past its cache lifetime has its context
   processed again at the write price. By the published multipliers a write
   costs 1.25 (five-minute lifetime) or 2 (an hour) times the input price, and
   a cached read 0.1, 0.05 or 0.025 depending on the model. On a model that
   reads at 0.05, going cold costs 25 or 40 times a warm request's price for
   the same tokens. So time spent blocked on the human costs money as well as
   time.
4. *Finding the same thing twice*, or on a larger model than the job needs.
   This one is atrium's.

**What foldwave cannot see today.** Claude Code runs its commands itself and
draws only part of their output, so a pane's log holds what was drawn, not
what was printed. The blocks and the index (§8.7) are whole for a shell pane
and not for an agent's own commands. "Let an agent ask the terminal what
failed" (§8.7d) needs that closed first.

**Ways to see it.** Read from the documentation; none has been tried.

| Way | Permission rules | Failing commands | Verdict |
| --- | --- | --- | --- |
| `CLAUDE_CODE_SHELL_PREFIX`, set in the pane's environment: Claude Code runs each shell command through a program of ours | expected to be untouched, since the command Claude wrote is not rewritten (**to be checked**) | seen whole | **proposed.** No file of the user's is edited, and it applies only inside foldwave's panes |
| A `PreToolUse` hook that rewrites the command to `fwterm run -- …` | **broken.** Rules are matched against the rewritten command, so an allowed `cargo test` would ask again, and allowing `fwterm run *` would allow anything | seen whole | rejected |
| A `PostToolUse` hook that replaces the result | untouched | not covered: that event is for commands that succeed, and the failure event can add a note but not replace the result | not enough alone |

The prefix has costs the slice must handle. It also wraps hooks, the status
line and stdio MCP servers, which must pass through untouched. It receives
the whole shell invocation, not only the command. Its documentation speaks of
Bash tool calls, so commands run through the PowerShell tool on Windows may not
be covered. And a user's own prefix, if set, must be kept.

**Proposed work, in order.** T1 decides whether T2 and T3 happen.

| # | Slice | Done when |
| --- | --- | --- |
| T1 | **Measure (E17).** *Tool built 2026-12-28*: [`tools/session_tokens.py`](../tools/session_tokens.py), run with `python dev.py tokens`. It reads the session files Claude Code already keeps, on the user's machine, sends nothing anywhere, and prints totals only, never content | E17 is answered from the founder's sessions (**first run 2026-12-27**, on 8 sessions of the 30 asked for, so provisional; below) |
| T2 | **Record.** The prefix program writes each command's full output, exit code and time to the pane's log as a block, and passes everything through byte for byte. `fwterm output` gives it back: the last failure, a range of lines, or the lines matching a pattern | an agent gets the cut middle of a failing test run without running it again; output, exit code and signals are identical with and without it |
| T3 | **Shorten, as its own switch.** Past a size, the agent gets the lines that matter (failures, errors, the end), what was left out, and the command that shows it. Nothing is lost, since T2 has it all | E18 passes |
| T4 | **Going cold.** The strip orders waiting agents by who goes cold first. foldwave knows how long each has waited (OSC 7501); the cache lifetime depends on the plan, so it is a setting. *Built 2026-12-27*: [`cold.rs`](../crates/fwterm/src/cold.rs). A pane's clock starts when its program leaves `working` and stops when it works again; a program never seen working gets none. Waiting panes with a warm cache lead the AGENTS roster, soonest cold first, each followed by its minutes (`3 ◆ 4m`, `<1m` in red); the rest follow in pane order. `cache_minutes` in the settings file, 60 by default (a Claude Code subscription), `off` to hide it | the order is right for a replayed set of statuses (**met**: `cold::tests`, and a real window with `cache_minutes = 2` traced `1m`, `<1m`, then no minutes) |
| T5 | **Blocked minutes.** Per day, how long agents waited on the human, from the same statuses. *Built 2026-12-27*: [`waited.rs`](../crates/fwterm/src/waited.rs). An agent waits from leaving `working` until it works again or its status ends (T4's clock): blocked, finished, failed or idle after work all count; overlapping waits add up. `WAITED 42m` at the strip's end, once above zero. The day's seconds live in `waited.txt` beside the settings; each window adds what it counted every 30 s (so windows add up, and up to 30 s are lost when one closes). The day is local on Windows (`GetLocalTime`), UTC on Linux | the number is in the strip or the scorecard ([philosophy §7](philosophy.md#7-the-scorecard)) (**met**: unit tests, and a real window traced `WAITED 1m` a minute after a probe reported done, `waited.txt` reading `2026-12-27 64`) |

T4 and T5 need neither the prefix nor T1, and can be built at any time.

**E17, first run (2026-12-27, `python dev.py tokens`).** 8 sessions (2 under
5 requests left out), 3,137 requests, 2,321 commands; 2.35 characters a token,
measured (n=313). On all sessions together:

| Measure | All | Median session | p90 | Threshold | Met |
| --- | --- | --- | --- | --- | --- |
| Commands run again to see more (T2) | 1.6 % to 1.7 % | 1.4 % to 2.0 % | 10.5 % | 5 % | no |
| Command output, of everything sent (T3) | 17.1 % | 17.6 % | 24.5 % | 25 % | no |
| Context written again after going cold | 12.3 % of all spending | | | | |

The cold writes were 15 waits for a message, none after a long command or a
permission prompt. Read: with 8 of 30 sessions nothing is decided, but both
T2 and T3 are well under their lines, even the p90 of T3, while going cold is
the largest cost the tool sees. So T4 went ahead of T2 and T3 (§11 row 26).
Only 11 session files were on the machine across 26 project folders: Claude
Code's 30-day deletion keeps the sample small, so 30 sessions may take
keeping them longer (`cleanupPeriodDays`), which is the founder's call.

**The experiments.** Numbering continues from
[philosophy §6](philosophy.md#6-research-programme).

| # | Hypothesis | Measure | Keep if |
| --- | --- | --- | --- |
| E17 | command output is a large share of what the founder's agents carry, and some of it is repeated runs | per session, over at least 30 sessions, all together and median and p90: command output's share of everything sent to the model, each result counted once per request that carried it; commands run again only to see more (the same program with another filter, or after a failure with its middle cut out, with no edit between); requests after a wait longer than the cache lifetime that wrote most of their context again, and what that cost | T2: at least 5 % of commands are such reruns. T3: command output is at least 25 % of everything sent. Below both, neither is built. Decided on all sessions together, since that is the bill |
| E18 | shortening saves tokens without making the agent worse | the same tasks with and without T3, at least 20 of each: tokens per task, tasks finished correctly, commands run, requests for the omitted part | tokens fall at least 15 %, and correct finishes do not fall. A saving that costs correctness is dropped |

The thresholds are proposals, and E17's wording was made exact while the tool
was built, before it had read any of the founder's sessions.

How far to trust E17's numbers:
- *Characters per token are measured*, from steps that added only command
  output. The one session tried here gave 2.64 (n=9), well below the usual
  rule of thumb of 4, which would have understated command output by a third.
- *Reruns are a range.* A script run from the shell may have edited files or
  not; the low end assumes every one did, the high end that none did. If 5 %
  falls between the two, the answer is "unclear".
- *A wait is not always a person.* A request after a message is told apart from
  one after a long command or a permission prompt, but a message can also come
  from another agent.
- *Old sessions are gone.* Claude Code deletes them after 30 days by default.
- *The file format is Claude Code's own* and changes between versions. Lines
  the tool cannot read are counted in its output.

**Risks.** Recording whole output keeps on disk whatever a command prints,
secrets included; the log's size cap and deletion apply, and an agent may read
only its own pane's output unless the user allows more. A digest can leave out
the line that mattered, which is why T3 is separate from T2 and off until E18.
A wrapper that breaks one command in a thousand is worse than none, so T2 is
tested on exit codes, signals, background commands and binary output before
anything else.

**Open for the founder.**
- Whether foldwave may sit between an agent and its commands at all. §3 says
  we host the user's own unmodified tools; the prefix leaves the tool
  unmodified but changes how its commands run. Suggested: off by default,
  offered once.
- Whether the line above is the right one, in particular that cost and context
  stay atrium's and foldwave only shows them.
- ~~Whether T4 and T5 go ahead of §8.7d's W4.~~ Decided: T4 first (§11
  row 26).
- Whether to keep Claude Code's sessions past 30 days, so E17 reaches 30.
- Agents other than Claude Code: whether they have an equivalent to the prefix
  has not been looked at. `fwterm run -- <command>` would work in any of them,
  if the agent is told to use it.

### 8.7f Restoring a session (proposal, 2026-12-27; R1 built)

*The founder chose this as the next slice after W4 (§11 row 27). What
follows R1 is a proposal.*

Closing the window should not lose the setup. Three slices, each useful
alone:

| # | Slice | Done when |
| --- | --- | --- |
| R1 | **Layout and directories.** foldwave opens with the panes it closed with, split the same way, each in the directory its program last reported (OSC 7, W4c), the focus where it was. *Built 2026-12-27*: [`restore.rs`](../crates/fwterm/src/restore.rs), `Layout::to_text` / `from_text`. `session.txt` beside the settings is written (beside and renamed over) whenever it would change, checked once a second and on the close button, so a crash loses nothing; it is deleted when the last pane exits on its own. Each pane comes back running the default shell: no other program is started again on its own, since re-running whatever a pane last ran at startup is not safe. Panes a Claude Code lead opened for its teammates are left out. A pane's directory is where it started until its program reports another, and fwterm's cmd prompt now sends OSC 7 (`$P`), so cmd panes report theirs. Restoring is skipped when a program (`--`), a pane count, `--stats` or the first run applies, or with `restore = off` | a closed window's panes come back in their directories (**met**: unit tests, and a real hidden window restored a hand-written two-pane session, cmd starting in `C:\Windows` and in a folder with a space, and wrote the same session back when closed) |
| R2 | **Agents resume.** A pane that ran Claude Code comes back as `claude --resume <id>` in its directory. Open: how fwterm learns a pane's session id. `claude --continue` resumes a directory's latest conversation, which is wrong with two agents in one directory | a closed Claude Code pane resumes its own conversation |
| R3 | **The old scrollback.** A restored pane shows its previous session's output above the new prompt, from the log already on disk, behind a divider | the previous output scrolls back in a restored pane |

**Choosing a pane's shell, and WSL (built 2026-12-28, at the founder's
ask).** Alt+Shift+N opens [`chooser.rs`](../crates/fwterm/src/chooser.rs):
the shells `first_run::find_shells` finds, numbered, the default marked; a
pick splits the focused pane along its longer side running that shell, and
the plain split keys keep the default. A chosen shell is saved with the
session (`shell <i> <command>`) and started again only if it is still one
of the shells found, never an arbitrary program from the file. Where a
pane starts is `restore::place`: a Windows directory that exists is the
process's own; a Linux path with WSL becomes `wsl.exe --cd <path>` (in
place of a leading `~`), checked first, since on Windows `/tmp` also names
`D:\tmp` on the current drive (found on the founder's machine: the first
cut started WSL in `/mnt/d/tmp`). The README gives a bash snippet for
OSC 7 and OSC 133, run in WSL Ubuntu before it went in. Checked in a
hidden window with posted keys: Alt+Shift+N then 5 split off a WSL pane
saved as `shell 1 C:\Windows\System32\wsl.exe`; with its directory set
to `/tmp`, the restored pane's bash prompt read `budde@MK-2:/tmp$`.

*Limits of R1:* with several windows open, the last one written wins, and a
second window opened while one is open restores the same layout. PowerShell
does not report its directory unless its prompt sends OSC 7 (cmd's does, as
fwterm sets it).

### 8.8 The resource governor
**CPU pressure is the first input, not one of many.** On an agentic machine the
agents have already taken the CPU (§8.7b, measured). The governor's primary job
is to keep foldwave's own cost near zero under that load; balancing the GPU comes
second. Earlier drafts of this section had it the other way round.

- Inputs, in priority order: **CPU pressure** (load per core, run-queue depth,
  and foldwave's own share of it), then available memory and commit, pane RSS
  (job/cgroup), disk write latency, frame time, and which panes are visible and
  focused.
- Outputs: RAM budgets per pane, flush cadence, how many parse workers, frame
  rate per pane, whether a hidden pane keeps a live screen, **whether index
  construction runs on the CPU, runs on the GPU, or waits**, build or agent
  limits, and GPU time shared between rendering and compute.
- **Under CPU pressure, shed in this order:** stop keeping live screens for
  hidden panes; move index construction to the GPU or defer it; lower background
  pane frame rates; lengthen the flush cadence; cut parse workers. The focused
  pane's input and frames are never traded.
- How much compute slows rendering on a shared GPU is **unknown**: no official
  guidance exists, so experiment E1 in `compute.md` measures it and sets the
  governor's rule.
- Windows' TDR resets the GPU only when a *single* GPU task can neither finish
  nor be preempted within 2 s. Long AI jobs are many short tasks and are
  unaffected; only our own scan kernels must keep each launch short (sources in
  `compute.md`).
- Rule: the focused pane's input and frames come first; background work yields.

**First slice, built and measured (M4, 2026-09-24,
[`governor.rs`](../crates/fwterm/src/governor.rs)).** `resmon::cpu` reads the
processor layout (Windows CPU sets: P-cores are efficiency class 1 on the
i5-12600K, E-cores 0), machine and process CPU time, and places threads. All
runs below: pipe lane, `fwbench --emit`, 2400x1300, `--max-fps 165`, no log,
3 alternating rounds, on the noisy Remote Desktop machine, so relative numbers
only.

- **Thread placement: measured, and off by default.** `--place fast` keeps
  pane readers (which parse) and the UI thread on the P-cores, CPU 0 left out.
  - One pane, 4 GiB: 255–262 MiB/s placed against 253–255 unplaced (~1.5 %).
  - 16 panes, 1 GiB each: the same throughput (1,114–1,125 against
    1,096–1,141 MiB/s), but 101–113 fps against 123–128. Seventeen busy threads
    on 11 CPUs crowd each other.
  - Placing only the UI thread: 95–126 fps against 124–129, with frame gaps up
    to 376 ms.
  - So Windows already schedules these threads well on this hybrid part. E4's
    15 % pinning gain was for bare parse threads, not fwterm. The flag stays for
    measuring on other machines.
- **CPU pressure: frames shed, and little CPU comes back.** Every 500 ms the
  governor reads the machine's load and its own. Busy means the machine is
  ≥ 90 % busy with other programs holding ≥ 50 % of it; calm again below 80 %
  or 35 %. While busy, frames are capped at 30 a second, except for 250 ms
  after any input, so typing is never slowed. `--governor off` disables it.
  - The first rule, "others ≥ 85 %", missed a full machine: 16 flooding panes
    are ~3 of 16 cores, so others held only ~81 %.
  - Under a 16-process CPU burner, one pane (2 GiB): 35–36 fps against 145–146,
    and fwterm used 9.4–9.8 CPU-s against 9.7–10.3 (~4 %).
  - 16 panes (512 MiB each): 34–41 fps against 105–137, and 41.7–43.5 CPU-s
    against 42.8–43.8 (~1.6 %, inside the noise).
  - So the frame cap saves GPU work but hardly any CPU. fwterm's CPU under a
    flood is parsing, about 0.7 of a core per flooding pane. The levers that
    give CPU back are parsing less (the hidden-pane path, §8.2) and moving work
    to the GPU (§8.7b), not drawing less.
  - **Pane hosts count as fwterm (fixed 2026-09-27).** "Its own" load was the
    window process only, so once panes ran in pane hosts by default (§8.8a) a
    flood in them read as other programs and capped frames at 30 fps. The
    governor now adds its hosts' CPU time (`resmon::cpu::ProcessClock` on
    each host, `governor::Family`); their programs still count as others,
    since an agent in a pane is the pressure the governor is for. 16 isolated
    panes flooding 1 GiB each, 2400x1300, 3 runs: 115.2–132.6 fps, gap p99
    18–30 ms, against 39.1–43.2 fps and ~35 ms before; in-process the same
    load ran at 116.3 fps.
  - **The GPU index does not slow frames; the governor does, by design
    (2026-09-27).** 16 in-process panes flooding 1 GiB each drew ~40 fps
    with `--gpu-index on` against ~120 off. With `--governor off`, GPU on
    drew 115.5–121.7 fps (3 runs) against 41.0–45.2 with it on (3 runs).
    Moving signing to the GPU lowers fwterm's share of a full machine, so the
    16 `fwbench --emit` writers, which are other programs, pass half of it
    and the frame cap engages. That is the rule above working, so nothing
    changed; §8.7a's "frames unchanged" holds.
- **A RAM budget per pane: deferred, on data.** 16 flooding panes with
  10,000-line histories peak at 119 MiB (compact lines, §8.3). The reference
  machine has 63.8 GB, 48.5 GB of it free. There is nothing to budget yet;
  history size stays fixed per pane.
  - **Kept deferred (founder, 2026-09-27).** The design already bounds memory
    without a budget: history is fixed per pane, older output lives in the
    log on disk, and a hidden pane stops parsing (below), so its in-memory
    history stops growing while it is not needed. Hiding does not free what a
    pane already holds; that is not measured. Revisit when a real session
    (E3) shows memory pressure.
- **Hidden panes shed their parsing (built 2026-09-24).** Zoom
  (Ctrl+Shift+Z, `--zoom`) shows one pane and hides the rest; a hidden pane
  keeps its size, program and emulator. §8.2 says a hidden pane keeps no live
  screen and rebuilds from "the last checkpoint plus the log tail". That does
  not hold: a checkpoint is a snapshot of a parsed screen, so a pane that is
  not parsed takes none, and the tail grows without bound. What is built
  instead:
  - A shed pane only logs. Its emulator stays in memory, frozen where parsing
    stopped.
  - To show it again, a thread feeds it the log from that offset. It works
    in 1 MiB chunks with the pane lock taken per chunk while output keeps
    arriving, then finishes the last small tail under the lock and goes live.
    The result is exact, history included, and the window never stalls.
  - A hidden pane sheds whenever it is hidden (`--hidden always`, the default
    by founder decision, §11 row 10). `--hidden busy` sheds only while the
    machine is busy, following the shed order above, and `never` never sheds.
    A pane without a log never sheds.
  - Measured (pipe lane, 4 panes, 1 GiB of `fwbench --emit` each, logs on E:,
    one pane zoomed, 3 alternating rounds, noisy machine): fwterm used
    17.4–20.5 CPU-s shedding against 30.1–32.4 without (about −40 %; what
    remains is mostly log writing), and output finished sooner, 692–789 against
    623–707 MiB/s.
  - Catch-up, checked in a window: 200 MB (2,000,000 numbered lines) printed
    while hidden. 150 ms after unzooming the pane was at line 955,121, and it
    ended exactly on line 2,000,000, which puts the replay at roughly 0.6 GB/s.
- **Memory budget per pane (built 2026-09-29, §4 memory target; accepted by
  the founder 2026-09-30: it scales with the machine's RAM, so it stands as
  built).** A pane's memory was bounded only by its history's line count (`--history`, 10,000
  lines). A line's cost depends on its width and colours, so that was no
  budget. Measured on a pane host with 290-column lines coloured cell by
  cell: 66.8 MiB, against 10.5 MiB for typical output.
  - Each pane's budget is a 1,024th of the machine's physical memory,
    between 16 and 256 MiB (64 MiB on the 64 GB reference machine;
    `governor::pane_budget`). Half of it caps the history's memory (ansi
    `Screen::set_history_bytes`, vterm `Term::set_history_bytes`): whole
    oldest chunks are dropped while the history's buffers, counted by their
    allocated capacity, hold more. The line count still applies on top.
  - Measured: the same wide output peaks at 42.5 MiB with 10,000 lines and
    42.7 MiB with 100,000, flat at 38.5 MiB once full. Typical output with
    100,000 lines holds 17.5 MiB. 16 isolated panes of wide output: every
    host 32.7–34.1 MiB at peak.
  - Throughput unchanged (1 GiB via `fwprobe throughput`, 2 alternating
    rounds of 2 runs): isolated 304.7–313.4 MiB/s before, 296.0–313.6 after;
    in-process 296.0–313.5 before, 290.3–312.7 after.
  - The window's own memory is not per pane. It held 278 MiB at peak with 16
    panes, 170 MiB of it an idle CUDA context: the window started its GPU
    indexer although isolated panes' hosts sign their own logs. It now
    starts it only for panes in its own process or with `--host-signs gpu`,
    and holds 108 MiB.

### 8.8a Fault isolation and recovery
Founder requirement (2026-09-15): if one part crashes, it recovers and doesn't
take the ship down.

| What fails | Contained by | Recovery |
| --- | --- | --- |
| An agent or shell | its own process tree, in a per-pane job (Windows) or cgroup (Linux), as atrium does today | the pane shows the exit; restart on request; history stays in the log |
| A pane's parser or emulator (panic on a hostile byte stream) | parsing runs in a **pane host** process per pane (or per small group), not in the UI process | the supervisor restarts it; the screen rebuilds from the last checkpoint plus the log tail |
| The indexer | its own worker process | restart and resume from the last indexed segment |
| The local AI server | already out of process (§8.7a) | the feature degrades; the terminal keeps running; retry with backoff |
| The GPU device (driver reset, TDR, hot-unplug, remote desktop) | the renderer treats device loss as normal | recreate the device and rebuild the glyph atlas from pane state; CPU fallback meanwhile |
| The UI process itself | pane hosts and logs outlive it | a restarted UI reattaches to running pane hosts, or replays logs (atrium's `recover` is the seed) |
| Disk full or I/O errors | the log writer | surface it loudly, keep live screens in RAM, drop to a bounded in-RAM tail, never silently lose |

- **The supervisor** is a small, boring process with no parsing and no GPU. It
  starts pane hosts and the indexer, watches heartbeats, restarts with backoff,
  and holds the session job, so nothing outlives it by accident (atrium's
  reap/job/watchdog code is the seed).
- **Isolation costs something:** an IPC hop per pane between host and UI. The
  M0 harness measures whether shared-memory screen snapshots keep that inside
  the latency target. If not, parsing moves back in-process behind panic
  isolation, and that decision gets written down.
  - **Measured 2026-09-25 (`fwbench hostipc`, 3 runs): the hop fits easily,
    through plain pipes; shared memory is not needed.**
    - A 64-byte message to a child process and back: p50 0.01 ms, p99
      0.02 ms, max 0.15–0.22 ms over 20,000 round trips. A key crosses the
      boundary once each way; against a key echo of ~6–7 ms (§4, fwprobe)
      that is under 0.3 %.
    - Full-screen frames (211 KiB: a 2400x1300 pane of 12-byte cells)
      streamed from the child: 17,483–17,702 a second (3.6 GiB/s) on one
      pipe. 16 panes at 140 fps need 2,240, and a host sends only changed
      rows.
    - So the split can keep latency parity with Windows Terminal. What it
      costs is engineering: the window keeps a display-only copy of each
      pane (screen, history lines for scrollback, selection, blocks), fed by
      the host with changed rows and lines leaving the screen, while the log
      stays readable from disk as now.
  - **Built behind `--isolate` (2026-09-25), opt-in.**
    - [`wire.rs`](../crates/fwterm/src/wire.rs): the protocol, a host-side
      `Sender` (compares the screen with what it last sent) and the window's
      `Mirror`. Tested: a real emulator fed colour, wrapping, wide and
      full-screen output in random chunks; the mirror's screen, cursor, line
      count and whole history equal the host's.
    - `fwterm --pane-host` ([`app/host.rs`](../crates/fwterm/src/app/host.rs))
      runs one pane's program, parser and log.
    - With `--isolate`, the window starts one host per pane and draws from
      its mirror. Blocks, search and scrollback into the log work; the
      blocks test passes unchanged.
  - **Measured against in-process (pipe lane, `fwbench --emit`, 2 rounds):**

    | | In process | `--isolate` |
    | --- | --- | --- |
    | key echo p50 / p90 / p99 (100 samples) | 7.25 / 11.45 / 13.41 ms | 7.86 / 11.28 / 13.02 ms |
    | 1 pane, 4 GiB | 266–269 MiB/s, 150 fps | 147–148 MiB/s, 41–42 fps |
    | 16 panes, 512 MiB each | 1,153–1,183 MiB/s, 133 fps | 610–619 MiB/s, 97 fps |
    | CPU of all fwterm processes, 1 pane | 12.6–12.9 s | 47–49 s |

    Latency is at parity: the difference is inside fwprobe's 6 ms step.
    Throughput is not.
  - **The cause is the protocol, not the process boundary.** During a flood
    every update carries up to 10,000 lines that scrolled off (the mirror's
    history), 250 times a second. Each line is decoded from the host's
    history, encoded, decoded again and stored a second time.
  - **Fixed the same day: only the screen and a line count travel now.**
    The mirror keeps no history; an isolated pane scrolls back into its log.
    Measured again (2 rounds):

    | | In process | `--isolate` |
    | --- | --- | --- |
    | 1 pane | 261–268 MiB/s, 150 fps, gap p99 7.2 ms | 253–260 MiB/s, 151 fps, gap p99 7.2 ms |
    | 16 panes | 1,102–1,179 MiB/s, 120–133 fps | 1,111–1,136 MiB/s, 131–139 fps |
    | CPU of all fwterm processes, 1 pane | 13.0 s | 14.1–14.3 s |

    Throughput and frames are at parity; one pane costs ~9 % more CPU. The
    16-pane CPU was sampled every 0.5 s and misses hosts that exit before the
    last sample, so it is not compared.
  - **What an isolated pane cannot do yet:** copy lines that have left the
    screen. The blocks test copies `out 20`..`out 40` of `out 1`..`out 40`,
    the part still on screen. The host still holds those lines in memory.
  - **History on demand (built 2026-09-25).** A copy asks the host for the
    lines that left the screen (`ToHost::History`); the blocks test copies
    `out 1`..`out 40` exactly under `--isolate`.
  - **Scrolled-back views from the host's memory (2026-09-29).** Until
    then, scrolling an isolated pane back even one line switched to the view
    rebuilt from the log. There, failed commands' `exit N` labels and folds
    are not drawn, Ctrl+Up lands a row off per wrapped line, a live fold
    shows nothing above it, and a drag past the edge does not scroll. Since
    isolation is the default, the case-test pass found all of these. Now
    each update also says how many history lines the host holds (8 bytes).
    A view scrolled back into those asks for just the lines it shows,
    without waiting (`hostlines.rs`), and draws them the way it draws an
    in-process pane's history. Only past the host's memory does it read the
    log, as an in-process pane does past its own. A live view asks for
    nothing, so floods are unchanged: one isolated pane, 1 GiB through
    `fwprobe throughput`, alternating builds, 2 rounds of 2 runs:
    314.4–322.1 MiB/s before, 316.3–320.7 after. Checked in a window
    through pane hosts: `exit 3` on a scrolled-back command, Ctrl+Up exact
    across a wrapped line, a live fold with the lines above it, and a drag
    past the top edge scrolling back.
  - **Updates made cheaper (2026-10-16).** Every pane is a host by default
    (§11 row 11), so what one update costs is paid 16 times, up to 250 a
    second each under a flood. The host-side diff (`wire::Sender::update`)
    read every cell of the screen twice through `Screen::cell`, allocated
    every row twice (one copy to compare, one to keep) and made an update
    even when nothing had changed; the encoder allocated a run list and a
    string per row and copied each message once more to frame it. Now the
    kept rows are compared and updated in place as slices
    (`ansi::Screen::row_cells`, ansi-rs 0.4.1: the written cells and the
    row's blank, no copy), scrolling rotates them as the mirror scrolls,
    rows are written straight into the body, and an update that would
    change nothing on the mirror (rows, scroll, cursor, modes, wrap marks,
    held lines all the same) is not sent. Measured with
    `cargo test --release -p nativelite-fwterm wire::bench -- --ignored --nocapture`
    on a 47x177 pane, medians over 1,000-2,000 updates, **on a Linux VM
    (not the reference machine; re-run there 2026-10-18: diff 17-37 µs,
    compose 46-56 µs medians, p99 noisy)**:

    | per update, µs | before | after |
    | --- | --- | --- |
    | diff, flood (every row new, 64 KiB fed) | 126 | 27 |
    | diff, one keystroke | 148 | 23 |
    | diff, nothing changed | 150 | 21, and no message |
    | encode a full screen (47 rows, 5.7 KB) | 39 | 39 |
    | decode + apply on the window, full screen | 26 | 25 |

    What that is worth: at 250 updates a second a flooding host spent
    ~3.7 % of a core diffing and now spends ~0.7 %; a quiet host that was
    woken (a mark, a mode set again) costs the window no decode, apply or
    redraw. Encoding is unchanged at ~0.85 µs a row and is the next item on
    this path; the other is pacing updates to the window's frame interval
    during a sustained flood (the window draws at most once a refresh, so
    3 of every 4 updates at 60 Hz are applied and never drawn), which
    trades up to a frame of output latency and needs the reference machine
    to decide.
    **End to end on the reference machine (2026-10-23):** 16 panes, 1 GiB
    of `fwbench --emit` each, pipe lane, 2400x1300, `--max-fps 165`, this
    build against the 2026-09-29 build (`942a59a`), 3 rounds alternating.
    Isolated panes with logs: 709-727 MiB/s at 129-137 fps, gap p99 15-19
    ms, against 729-739 MiB/s at 135-137 fps, p99 12-14 ms before; in
    process without logs: 919-944 MiB/s against 896-906. Parity: the host
    path costs nothing end to end and the in-process path is ~3 % faster.
    Both builds ran ~35 % under the 1,111-1,136 MiB/s of 2026-09-27 the
    same way on the same machine, so that gap is the day (power mode Best
    performance, so not that; Task Manager open; logs on E:, a 990 PRO),
    not the code: the absolute figures here are relative to each other
    only.
  - **The GPU fails alone (2026-09-29).** Until then a failed Vulkan draw
    ended fwterm's loop, and the window and every pane host with it.
    - Renderer: a draw or resize that fails on Vulkan (a lost device or
      surface) tears the renderer down, keeps the window
      (`VkWindow::try_new`, `into_window`), and builds a new Vulkan device on
      it; after 3 failures in a minute the CPU renderer draws for good. The
      frame is redrawn in full; panes and programs are not touched. Checked
      in a window with a pane printing a counter every 50 ms and four losses
      injected (`FOLDWAVE_TEST_GPU_LOSS=4,6,8,10`, a test hook): new
      devices in 78, 78 and 92 ms, the CPU in 17 ms after the fourth, the
      counter never stopped, the pane host kept running.
    - Indexer: a failed CUDA launch signs its batch on the CPU (no block
      goes without) and opens a new context, 3 times a minute at most;
      past that every logger signs its own, as without CUDA. Checked with
      a 1 GiB flood and two failed launches (`FOLDWAVE_TEST_CUDA_FAIL=2,4`):
      `index_faults 2`, 951 blocks signed on the GPU in 28 launches after and
      between them, 72 on the CPU, all 1,023 signed.
    - The hooks inject the error where the call returns it; a real device
      reset also fails later calls, and teardown ignores those (it waits for
      the device without checking the result).
  - **Supervisor (built 2026-09-25).** When a host's pipe ends without an
    exit message, the host crashed. The window starts a new host for that
    pane: a fresh program, a new log generation in the same pane folder, so
    the earlier output stays there to scroll back to and search. The new
    screen opens with a red line saying what happened. More than 3 restarts
    in 30 s and the pane closes instead.
    - Checked by killing a host process from outside: a new host was running
      99 ms later, the window kept running, the pane showed the note and a
      fresh shell, and `echo alive after restart` answered.
    - Four kills in a row: 3 restarts, then the pane closed.
  - **Still open:**
    - The crashed program itself is not recovered: a console-lane program
      dies with its pseudoconsole, and a pipe-lane one now dies with the
      process that started it (`resmon::job`, a kill-on-close job; checked:
      a killed host's `ping` was gone 7 ms later). **Settled (founder,
      2026-09-29, §11 row 15): a limitation, not a to-do.** A process that
      has died cannot be brought back, in any terminal; the pane restarts
      with a fresh shell, says what happened, and keeps the earlier output
      in its log.
    - Hidden-pane shedding now works in hosts (the window sends
      `ToHost::Shed`; the host pauses, then catches up from its log when
      shown). 4 isolated panes flooding 1 GiB each, one shown: 22.0 CPU-s for
      all fwterm processes shedding, against 32.6–33.7 without (about -33 %).
      The 2,000,000-line catch-up test ends exactly on its last line.
  - **GPU signatures for hosts' logs (built 2026-09-25).** One CUDA context
    per host would cost GPU memory per pane and lose the batching across
    panes, so the window's indexer signs hosts' blocks too. A host's logger
    defers its signatures and announces each block once it is durable
    (`FromHost::BlockReady`: generation, folder, block). A fetcher thread in
    the window reads the block from the log (`panelog::ByteReader`, which
    opens only the segments: `Reader::open` would rebuild every missing
    signature on the CPU) and queues it with the window's own panes' blocks;
    the signature goes back as `ToHost::Signature` and the logger stores it
    in order. The window builds a signature itself for a generation's first
    block, or when the GPU's queue is full. Without CUDA a host signs its own
    log, as before. Hosts start with `--host-window-signs` when the window
    has an indexer and runs with `--host-signs gpu`; by default hosts sign
    their own logs (below).
    - Tested: the stored `search.sig` is byte-identical to one built inline;
      the fetcher's signatures equal panelog's.
    - Measured on a pane host driven without a window (pipe lane, 1 GiB of
      `fwbench --emit`, 3 runs each): 244–249 MiB/s against 232–253
      signing itself; host CPU 4.91–5.02 s against 6.14–6.47 (about
      −1.3 CPU-s per GiB, the signatures' cost). 1,023 blocks announced over
      4 generations, in order.
    - **Measured with a window (2026-09-27): a net loss.** One pane, pipe
      lane, 3 GiB of `fwbench --emit`, 900x500, `--log-cap 8`; CPU time of
      each fwterm process, 5 runs each, medians (range):

      | | window CPU-s | host CPU-s | total CPU-s | fps |
      | --- | --- | --- | --- | --- |
      | isolated, `--gpu-index on` | 6.08 (5.97–6.22) | 16.66 (15.91–18.91) | 22.74 (21.88–25.10) | 138.0 (123.1–140.0) |
      | isolated, `--gpu-index off` | 1.56 (1.36–1.64) | 19.17 (17.95–19.52) | 20.78 (19.45–21.08) | 144.8 (144.3–147.3) |
      | `--no-isolate`, on (3 runs) | 15.55 (15.28–15.83) | | 15.55 | 147.8 (147.3–147.9) |
      | `--no-isolate`, off (3 runs) | 17.33 (16.84–17.97) | | 17.33 | 148.0 (145.8–148.2) |

      Signing on the window's GPU saves the host about 0.8 CPU-s per GiB but
      costs the window about 1.5 (reading each block back from the log and
      staging it), so the pane's total rises about 9 % and frames drop about
      5 %. In one process the GPU still saves about 10 %. Every sealed
      generation's `search.sig` is complete (256 of 256). With the GPU on,
      the last 20–30 blocks are still unsigned when the window closes; that
      is by design (`Reader::open` rebuilds them, `panelog` `log.rs`).
    - **Hosts sign their own logs by default (founder decision,
      2026-09-27):** performant by default. `--host-signs gpu` keeps the
      window's path for measuring; the window's own panes (`--no-isolate`)
      still sign on the GPU. Checked the same day, 3 runs each, GPU on: by
      default the window's indexer signed 0 host blocks, all 3,070
      signatures stored, window 0.84–0.91 CPU-s, total 17.76–17.97, 146.7–149.2
      fps; with `--host-signs gpu` window 3.95–4.38, total 17.92–18.53,
      146.9–147.1 fps. On this quieter run the window's path cost about 3 %,
      not 9 %: the gap varies with load, and never favours the window's
      path.
    - **The window's path made cheap (2026-09-27).** Per 1 MiB block the
      fetcher paid 0.65 ms opening the log (it reads every record header of
      the live segment) plus 0.37 ms for a fresh zeroed buffer, the read and
      a 1 MiB memmove, then a copy into the pinned buffer: more than the
      0.94 ms of signing the block on the CPU. Now the fetcher gathers
      announcements for up to 100 ms (or 32 blocks) and opens each log once
      per gathering, and hands the indexer the open reader: the indexer
      reads block and lead in one call straight into its pinned launch
      buffer, no buffer or copy in between. Same machine, 3 GiB, 5 runs
      each, medians: `--host-signs gpu` window 2.00 CPU-s (1.75–2.08;
      4.20 before), total 15.66 (15.23–16.00) against 17.86 (17.50–18.27)
      for `self`, about −12 %; 146.7 fps against 149.3. Sealed generations
      stay complete; the tail unsigned at close grew to about 70 blocks (the
      100 ms gather), rebuilt when the log opens. The default stays `self`
      until the founder rules on switching it.
    - **On by default since 2026-09-25** (founder decision, §11 row 11);
      `--no-isolate` turns it off.
    - Not with `--no-log`: an isolated pane keeps no history of its own and
      scrolls back through its log, so without logs a pane stays in the
      window's process. (Found right after switching the default: with
      `--no-log`, Ctrl+Up could not move an isolated pane's view.)


### 8.9 Platform notes
- **Windows:** console apps need ConPTY, so a console host always sits between
  us and the agent CLI. Measured consequences:
  - **the console coalesces output on a ≈15.2 ms tick** (*measured 2026-09-15,
    M0 harness, reference machine*). Key-echo latency through `cmd` follows
    `p50 ≈ 15.16 ms – gap` for keystroke gaps below the tick, and collapses to
    ≈0.1 ms once the gap clears it:

    | Gap between keys | p50 | p90 |
    | --- | --- | --- |
    | 0 ms | 15.52 ms | 16.12 ms |
    | 1 ms | 14.10 ms | 14.62 ms |
    | 5 ms | 10.19 ms | 10.65 ms |
    | 8 ms | 7.15 ms | 7.65 ms |
    | 10 ms | 5.16 ms | 5.70 ms |
    | 13 ms | 2.16 ms | 2.65 ms |
    | 15 ms | 0.14 ms | 0.42 ms |
    | 16 ms | 0.06 ms | 0.17 ms |

    n=60 per row, `fwbench echo`, timestamped on arrival on a reader thread.

    Consequences:
    - The 0.1 ms "bare `cmd`" figure in §4 is real, but only at **human typing
      cadence**, where the console is idle between keys. It is not a floor that
      survives fast input.
    - Input arriving faster than the tick – pasted text, a held key, an agent
      driving a TUI – pays up to a full tick. No terminal on top of ConPTY can
      undercut this, because the wait happens before we ever see the bytes.
    - It shows up in the tail even at a comfortable cadence: at a 25 ms gap,
      p50 was 0.06 ms but p99 was 11.74 ms (*measured, under an 8-pane flood*).
      **The §4 p99 < 5 ms target is therefore not reachable through the
      built-in `conhost.exe`** — E2 (§11) found OpenConsole has no such tick and
      meets it (p99 0.31–0.43 ms under an 8-pane flood),
      only on the headless and pty transports.
    - Which strengthens the headless-over-pipes preference in the transport
      table below: it is not only the fastest path, it is the only one without
      this floor.
    - **Not yet isolated:** whether the tick is ConPTY's own render timer, the
      Windows scheduler's ≈15.6 ms timer resolution, or `cmd`'s input
      handling. Experiment E2 (§11) should now answer a sharper question:
      does OpenConsole show the same period?
  - keep every pane's output drained at all times, or its input stalls
  - spawn suspended so a pane joins its job before it runs

- **The app itself takes no console:** `#![windows_subsystem = "windows"]` on the
  binary crate sets the PE subsystem to `WINDOWS` (2) instead of `CONSOLE` (3),
  so the loader never allocates a console and no host window flashes up at
  launch. foldwave owns its own window (§8.6), so this is the right setting for
  the app. *(Verified 2026-09-15: subsystem byte 3 → 2; launched detached, a
  console binary reports a console attached and a `windows`-subsystem binary
  reports none.)*
  - **It is not a silencer for stdout.** Handles are still *inherited*: run from
    a shell or with redirection, `println!` works normally. What changes is that
    nothing is *allocated* when there is no parent console, so output then goes
    nowhere. Diagnostics must therefore not depend on stdout: use a log file, or
    `AttachConsole(ATTACH_PARENT_PROCESS)`, or keep a console in development
    with `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`.
  - **It applies to the app only,** never to `fwbench` or `resmon`, whose whole
    purpose is to print.
  - **It changes nothing about child processes.** Console apps we host still
    need ConPTY, and the ≈15.2 ms coalescing tick above is a property of the
    console host's handling of *their* output, not of our subsystem. This
    removes a popup; it does not touch the latency floor.

  Windows Terminal bundles its own **OpenConsole** (MIT) instead of relying on
  the system `conhost.exe`, to get newer ConPTY behavior (sources in
  `prior-art.md`). Whether we bundle it is decided by experiment E2 (§11).
  Agents avoid the console host entirely by running headless.
- **Linux/macOS:** a POSIX pty is a kernel device, so there is no console host
  in between: this is the closest to bare metal. cgroups (Linux) for hard
  limits. macOS runtime testing is still thin in the org.
- **Why Windows can't go bare metal for interactive programs:**
  - Windows console programs (`cmd`, PowerShell, an interactive `claude`) don't
    write VT bytes to a device. They call the Windows Console API ("put this
    text at row 5", "read a key event").
  - Something must implement that API and turn it into a byte stream. That is
    the console host (conhost, or OpenConsole), and ConPTY is how a terminal
    attaches to one.
  - There's no kernel pty to talk to instead.
- **Ways around the console host, by case:**

  | Case | Path | Console host? |
  | --- | --- | --- |
  | Interactive Windows console apps | ConPTY + Windows' built-in console host | Yes, and unavoidable (already part of Windows); its cost is measured in M0 |
  | Agents run **headless** (e.g. `claude -p --output-format stream-json`, a documented public surface per [agent-terminal-suite.md](https://github.com/nativelite/ops/blob/main/roadmap/agent-terminal-suite.md)) | plain pipes | **None.** Structured events instead of an emulated TUI, the fastest and most "agentic" path; foldwave renders the events itself |
  | Linux tools under WSL | a real Linux pty inside WSL | Still bridged to Windows through WSL's relay (cost to measure in M0) |
  | Windows programs that only read and write stdio (build tools, many CLIs) | plain pipes | None, but they see no TTY and may drop colour or progress output |

  **Measured 2026-09-15 (M0 harness, reference machine, release):** the two
  transports are not close. Aggregate throughput, panes of synthetic agent
  output, 32 MiB each:

  | Panes | ConPTY | per pane | Headless pipe | per pane | Pipe advantage |
  | --- | --- | --- | --- | --- | --- |
  | 1 | 17.2 MiB/s | 17.2 | 238.9 MiB/s | 238.9 | 13.9× |
  | 2 | 32.7 MiB/s | 16.4 | 459.0 MiB/s | 229.5 | 14.0× |
  | 4 | 65.4 MiB/s | 16.4 | 818.2 MiB/s | 204.6 | 12.5× |
  | 8 | 96.6 MiB/s | 12.1 | 1338.7 MiB/s | 167.3 | 13.9× |
  | 16 | 139.4 MiB/s | 8.7 | 1854.3 MiB/s | 115.9 | 13.3× |

  Against the §4 target of 16 panes at 1 GB/min each (17.07 MiB/s per pane,
  273 MiB/s aggregate):
  - **ConPTY misses it by about 2×** and degrades with concurrency: a single
    pane just reaches the per-pane target, 16 panes reach half of it.
  - **The headless pipe exceeds it by ≈6.8×**, and that is a floor, not a
    ceiling: our own workload generator tops out at ≈266 MiB/s per core
    (*measured, output discarded*), and the one-pane pipe figure of 238.9 MiB/s
    is 88% of that. The pipe path is **generator-bound in this harness, not
    transport-bound**, so its real ceiling is higher and has not been found.
  - ConPTY at one pane reaches only 6.5% of what the generator can produce, so
    there the console host is unambiguously the limit.
  - None of this includes parsing, rendering or logging. These are transport
    ceilings, not foldwave's speed.

  Design consequence: foldwave supports all three transports (ConPTY,
  pipes/headless, pty) behind one pane interface. Agent integrations prefer
  headless where the agent documents it — now backed by a measured 13×—14×
  throughput margin as well as the absence of the coalescing tick above.

**Linux: the first build and the first numbers (2026-11-16, §11 row 24).**
The whole workspace was built on Linux for the first time, with the ten engine
repositories checked out beside it (`ansi-rs`, `vterm-rs`, `pty-rs`,
`panelog-rs`, `glyphs-rs`, `json-rs`, `abus`, `ipc`, `tmuxproto`,
`uwidth-rs`).

| Crate | Builds on Linux | Tests on Linux |
| --- | --- | --- |
| the ten engine crates | yes | 389 pass, 0 fail (their own suites) |
| `resmon` | yes, with its new Linux backend | 74 pass |
| `fwbench`, `fwprobe` | yes | 109 and 12 pass, after one fix (below) |
| `fwrender` | yes: frame, atlas, CPU renderer | 30 pass; the Vulkan backend and the window are Windows-only |
| `fwcuda` | yes | 7 pass (no CUDA driver there) |
| `fwterm` | not at first: it stopped at `fwrender::win`, the Win32 window. **Yes since the Wayland window, the same day** (below) | 165 pass since 2026-11-18 (155 at first, with 12 failing on Windows paths and shells; below) |

So what stood between foldwave and a Linux window was the window itself and
the parts of `fwterm` that call Win32 directly. The engine underneath
already ran.

- **One Linux bug found and fixed.** `fwbench compose --log single` wrote its
  4 KiB record header from a plain `Vec`. Windows took it; Linux refuses a
  direct write from an address that is not sector-aligned (`EINVAL`). The
  header is now an aligned block (`compose.rs`, `SharedLog`). The log writer
  itself (`panelog`) was not affected: its tests and the runs below pass.
- **The numbers below are not the reference machine.** They are single runs
  on a 4-CPU cloud virtual machine (Xeon at 2.1 GHz, ext4 on a virtual disk,
  Linux 6.18), release build, `fwbench`. They show that each leg works on
  Linux and roughly where it stands; none is a §4 claim.

| Measure (`fwbench` mode) | Linux, this machine | Windows, reference machine |
| --- | --- | --- |
| Transport, one pane, pty (`flood`) | 71.5 MiB/s | 17.2 (built-in console host) |
| Transport, 4 panes, pty | 178.7 MiB/s | 65.4 |
| Transport, one pane, pipe | 1,581 MiB/s | 238.9 (generator-bound there) |
| Transport, 4 panes, pipe | 7,078 MiB/s | 818.2 |
| Key echo through a shell, 25 ms between keys, n = 1,000 (`echo`) | p50 0.19, p99 0.69 ms | p50 0.13, p99 4.37 ms (idle, E5) |
| Key echo, no gap between keys, n = 1,000 | p50 0.03, p99 0.07 ms | p50 15.52 ms (the console's tick) |
| Key echo while 4 pty panes flood, n = 600 (`combined`) | p50 0.07, p99 1.24 ms | — |
| Full emulation, one thread (`parse`) | 228.2 MiB/s | 208.2 |
| Full emulation, 4 threads | 875.4 MiB/s (218.8 each) | 436.3 on 4 P-cores (before spans) |
| Durable write-through, 1 MiB appends, one in flight (`disk`) | 606 MiB/s, p99 2.3 ms | ≈1,800 sustained, p99 ≈1.1 ms |
| Composed pipeline, 4 panes, 1 parsed, flat out (`compose`) | 453.5 MiB/s | 1,312–2,429 (16 panes) |
| Composed at 17 MiB/s a pane | 86 % of pane time idle | ~92 % idle |
| Kill mid-append, 3 kills (`replay`) | exact prefix, no torn tail, every time | the same (E6) |
| History, 4 GiB: open; jump p99; rebuild p99 (`history`) | 23.5 ms; 0.117 ms; 7.44 ms | 40 ms at 16 GiB; 0.172; 6.94 |

What they say:

- **Linux has no coalescing tick.** Keys sent back to back echo in 0.03 ms;
  through Windows' built-in console host they wait out a ≈15 ms tick (above).
  The p99 < 5 ms target is met on a plain pty with nothing bundled.
- **Pipes beat a pty by about 22× on Linux too** (1,581 against 71.5 MiB/s for
  one pane). A pty is the kernel's, but each write still goes through the line
  discipline and a worker thread ([`compute.md`](compute.md), "Linux"); the
  noise guard saw that worker as ≈1 core of "other processes" during every pty
  flood. So the two-lane decision (§11 row 6: agents over pipes where they
  document it) holds on Linux for the same reason, and a pty pane still
  carries about four times the per-pane target (17.1 MiB/s).
- **Durability carries over.** `O_DIRECT` with `O_DSYNC` gave exact prefixes
  after each kill, as write-through does on Windows.
- **Not measured:** anything with a window (frames, key to photon), a real
  disk, a hybrid CPU, 16 panes (the machine has 4 CPUs), and `panelog`'s write
  rate with checkpoints, which read 96 MiB/s in the history run and wants a
  proper A/B before it means anything.

**The Wayland window, and fwterm on Linux (2026-11-16, §11 row 25).** Built
the same day as the first Linux build, in `fwrender::wl`
([`wl/`](../crates/fwrender/src/wl)):

- **Wayland is spoken by nativelite's own client library, and the keyboard
  read by its own keymap library** (2026-11-16, later the same day; row 25):
  [`nativelite-wayland`](https://github.com/nativelite/wayland-rs) and
  [`nativelite-xkb`](https://github.com/nativelite/xkb-rs), both on the
  standard library alone. The first cut, hours earlier, loaded the system's
  `libwayland-client` through hand-written bindings; that file (`wl/sys.rs`)
  is gone. `ldd fwterm` now lists libc and nothing else.
- **`wl::Window` has `win::Window`'s method names and reports the same
  `Event` type** (now `fwrender/src/event.rs`, shared), so a caller is written
  once. Events are pulled from the connection one at a time; there are no
  callbacks and no raw pointers, and the window is ordinary safe Rust but for
  two calls (`ppoll`, to sleep on the compositor and a waker together, and
  `memfd_create`). One thread owns the window; a `Waker` is a socket pair.
- **Keys go through the compositor's own keymap.** `nativelite-xkb` reads the
  keymap text the compositor sends and says what each key types under the
  layout and modifiers in force, with dead keys and Compose sequences from
  the locale's Compose file. A letter or digit key takes the virtual-key code
  of what it types, as on Windows (the key at Q's place on a French keyboard
  is the A key to a shortcut); other keys take their place's (`wl/keys.rs`).
  A held key repeats on our own clock, as Wayland leaves that to the client.
- **`wl::CpuPresenter`** shows the CPU renderer's frames through shared memory
  (`wl_shm`, `memfd`), reusing buffers as the compositor releases them.
- **GPU frames reach the window as dmabufs, without Vulkan's own surface**
  (2026-11-18). Vulkan's Wayland surface (`VK_KHR_wayland_surface`) takes
  the C library's `wl_display`, and the driver calls that library on it, so
  with our own library there is nothing to hand it. Instead:
  - `VkRenderer::exporting` draws into three ordinary images of its own,
    laid out row by row, whose memory leaves the process as dmabufs
    (`VK_KHR_external_memory_fd`, `VK_EXT_external_memory_dma_buf`). There is
    no swapchain: each draw asks a `FrameSink` for a free image, draws into
    it, waits for the GPU to finish, and hands it over.
  - `wl::GpuFrames` is that sink: it asks the compositor what it takes
    (`zwp_linux_dmabuf_v1`, in [`wl/linux_dmabuf.rs`](../crates/fwrender/src/wl/linux_dmabuf.rs),
    generated by `nativelite-wayland`'s scanner from the protocol's XML),
    gives it each image once, and attaches whichever holds the new frame.
    An image comes free when the compositor releases it, which is also what
    holds the renderer back when it draws faster than the screen shows.
  - `VkWindow::try_new` puts the two together, and hands the window back
    when the driver cannot export or the compositor refuses, so fwterm falls
    back to the CPU renderer and says so. Everything a compositor can refuse
    is asked for before a frame is drawn.
  - **Half of this has run and half has not.** The Wayland half is checked
    against a real compositor (below). The Vulkan half, about sixty lines
    around `vkGetMemoryFdKHR`, has never produced a frame: the machine this
    was written on has no graphics device and its kernel no dmabuf support,
    so the software driver lists the extensions and then fails to allocate.
    The first run on a machine with a GPU is the test.
  - Not built: pacing by the compositor's frame callbacks (the release of
    images is the only brake today), and a tiled layout chosen through
    `VK_EXT_image_drm_format_modifier`, which a GPU draws into faster than
    rows.
- **`fwterm` builds and runs on Linux.** With the window's names matching,
  turning its whole `app` on left nine compile errors, in four places that
  are Windows' own (a console check, a process flag, the uninstaller's
  clean-up, the console host choice), each now behind `cfg(windows)`. Its
  folder is `$XDG_DATA_HOME/foldwave`, else `~/.local/share/foldwave`
  (`logstore::user_base`; a proposal), and its default shell `$SHELL`, else
  `/bin/sh`.
- **`fwbench render` runs on Linux**, with the built-in JetBrains Mono.

Checked on that machine against a real compositor (weston 13, headless) and
Mesa's software Vulkan driver (llvmpipe), after the move to nativelite's own
libraries:

| Check | Result |
| --- | --- |
| A window opens, sleeps, is woken from another thread, resizes | pass (3 tests) |
| CPU frames reach the compositor; buffers are reused; a presenter outlives its window | pass |
| A keymap as a compositor sends it: what keys type, with Shift, Control and Alt; a Compose sequence; no keymap at all | pass (4 tests, no compositor needed) |
| Vulkan off screen against the CPU reference, pixel for pixel | 21,037 pixels, largest channel difference 0 |
| GPU frames, the Wayland half, on a compositor with dmabuf support (weston's GL renderer): frames backed by files stand in for the GPU's | negotiated, created, shown in turn (`[0, 1, 0, 1, …]`), released and reused, rebuilt at a new size; no protocol error (1 test) |
| The same on a compositor without dmabuf support | an error, and the window goes on showing CPU frames |
| A Vulkan window where the driver cannot export (this machine) | refused as unsupported, the window handed back; fwterm falls back and says so |
| An exporting renderer's frames against the CPU reference | **not run**: skipped, the driver cannot export here |
| `fwbench render`, CPU, 900x500 | 128 fps at 2 MiB/s of output; idle draws 0 frames at 0.00 % of a core |
| `fwterm` with `--backend cpu`, and with `vulkan` falling back, a shell printing 20,000 lines | both exit 0 |
| `fwterm --panes 4` with defaults (pane hosts, ptys, logs) | exit 0; four logs with checkpoints, line index and signatures, a marker line found in each; no process left behind |
| The two libraries' own suites on that machine | `nativelite-wayland` 51 pass, `nativelite-xkb` 64 pass |
| The Windows build | still type-checks, tests included (`x86_64-pc-windows-gnu`) |
| With no compositor | the window tests skip and pass |

**Seen, typed into, and four bugs found by it (2026-11-18).** The first
checks ran on a compositor with no keyboard or pointer at all, so nothing had
been seen and no key had gone through one. A second compositor closes that:
sway 1.9 with its headless backend has a seat, takes injected keys (`wtype`),
has a clipboard other programs reach (`wl-copy`, `wl-paste`) and can be
photographed (`grim`). fwterm was run on it and looked at:

![fwterm on Linux: a shell typed into, with colours, styles, box drawing and Japanese through a fallback face](img/linux-shell.png)

![The first run on Linux, with the shells found there](img/linux-first-run.png)

| What was done | Result |
| --- | --- |
| The first run, start to finish, by keyboard | the shells found (the user's own first), `/` measured at 188 MiB/s durable, settings saved to `fwterm.conf`, fwterm started on them |
| A shell typed into: commands, their output, colours, bold, italic, underline, box drawing | drawn as on Windows |
| 409 key events of typed text, with Return, Ctrl+C, arrows and function keys | every character and key arrived, in order |
| The bytes a program receives for typed box-drawing and CJK characters, and Ctrl+D | exact |
| Clipboard: another program's text read; ours pasted by another program; a newer copy replacing ours; 400 KB pasted | all correct; in fwterm, Ctrl+V of one line and of several (a bracketed paste) |
| `python dev.py check` on Linux | green for the first time: fwterm 165 tests, fwrender 48, fwbench 121, resmon 82 |

The bugs, none of which a test without a real seat could have shown:

- **Keys stopped for good once the keyboard had gone once.** A seat can lose
  its keyboard and gain another (one unplugged and plugged in; a virtual one
  for each burst of typing). The window kept the object of the one that had
  gone and never asked for the next. It now lets a device go when the seat
  says it has, and asks again.
- **A key was read by where it sits, not what it means.** Return from a
  virtual keyboard, which numbers its keys its own way, was no key at all.
  A key's code now comes from its keysym; only a key that types something
  with no code of its own falls back to its place.
- **No fallback fonts.** They were looked for by their Windows file names in
  one flat folder. Linux keeps fonts in folders of their own under a few
  roots; those are walked, and the first installed Japanese or Chinese,
  Korean and symbol faces are used. A face with PostScript outlines (most of
  Noto's CJK files) is still refused by `glyphs`, which is the gap that
  remains.
- **A running atrium could never have been found.** fwterm looked for
  atrium's sessions under `%LOCALAPPDATA%` on Linux; atrium keeps them under
  `$XDG_STATE_HOME` or `~/.local/state`. It now follows atrium's own rule.

Also made Linux's own that day: the first run's shell list (it offered
Command Prompt), the shim's name (`tmux`, not `tmux.exe`) and `PATH`'s
separator. The three tests of the Windows installer are scoped to Windows.

**What this still does not show.** A person has not used it: the keys were
injected and the screen photographed by a program. No pointer event had gone
through a compositor that day (they have since, below). The
GPU has not drawn a frame (above). Frame rates on a software renderer mean
nothing. All of it wants a person at a Linux desktop with a GPU.

**Scaled displays, memory and the title bar (2026-12-06).**

*Scaled displays.* The window draws at the display's own pixels and tells
the compositor the points they cover: `fractional-scale-v1` with
`viewporter` where offered, else a whole-number buffer scale. Callers keep
pixels throughout; the size asked for is in points. A compositor says the
scale only once a window is on screen, so one dark pixel goes up first and
the first real frame waits for the answer (250 ms at most). On Linux the
font's size follows the scale. Seen on sway at 100, 150 and 200 %: 127, 90
and 66 columns in the same window, the text sharp at each. Not built: the
font following a scale that changes after start (the window does; the cell
size does not).

*Memory.* The founder saw foldwave at 74 MB on Windows beside Windows
Terminal at 27 MB. Measured on Linux, one pane idle at a prompt, resident
memory of the window's process:

| What is loaded | Resident |
| --- | --- |
| fwterm alone (CPU renderer, no fallback face) | 10.0 MiB |
| After Vulkan had been asked for | 70 MiB, about 60 of it the driver's |
| Each fallback face, once read | about 7.5 MiB |
| Defaults after the two fixes below (window, pane host, logs) | 14.6 MiB |
| 16 panes, everything | about 80 MiB |

Two fixes from it: a fallback face is read when a character first needs it
(three were read at start), and on Linux Vulkan is not loaded where no GPU
has a render node. The Windows figure is **not yet explained by
measurement**: the same two causes (the graphics driver in the process, the
fallback faces read at start, now lazy there too) are the likely ones, and
`fwterm --backend cpu` on the founder's machine would show the driver's
share. A driver's memory is the price of drawing with it; whether another
route to the GPU on Windows costs less is open (`philosophy.md` §8).

*The title bar.* The desktop is asked to draw it (`xdg-decoration`). Where
it has no such arrangement, GNOME's among them, fwterm draws its own as the
grid's top row, above the instrument strip, in the same colours: the
wordmark, the title, and `–`, `□`, `×`, each lit under the pointer.
Dragging the row moves the window, a double click maximizes or restores it,
and a press within a few pixels of an edge or corner resizes from there
(`titlebar.rs`; `Window::start_move`, `start_resize`, `toggle_maximized`,
`minimize`, which hand the gesture to the compositor). `FOLDWAVE_TITLE_BAR=own`
shows it on any desktop. On Windows nothing changes: the system's bar stays.

![fwterm's own title bar on Linux, the close button under the pointer](img/linux-title-bar.png)

Checked on sway with a pointer driven by a program (one virtual pointer
kept through each gesture; a tool that makes a new one per call loses the
press while programs pick the new device up): the strip's `SETTINGS` on the
second row opened the sheet; a drag on the title moved the window 200 by
200; a drag from the right edge took it from 1200 to 1062 wide; `×` closed
it and the process ended. These are the first pointer events to go through
a compositor. Not checked: maximize and minimize (sway does neither for a
floating window; the requests are sent), and GNOME itself, where the bar is
there by default and nobody has seen it. The first-run screen does not draw
the bar yet.

**Not built on Linux yet:**

| Missing | What it needs |
| --- | --- |
| A GPU frame that has actually been seen | a first run on a machine with a GPU: the Vulkan export is written and unrun (above) |
| Frame pacing on Linux | the compositor's frame callbacks; `fifo-v1` and `commit-timing-v1` where offered |
| A title bar on the first-run screen; the bar seen on GNOME itself | the same row drawn there; a run on a GNOME desktop |
| The font following a scale that changes after start | the cell size recomputed and the panes laid out again |
| Copied files and images on the clipboard, dropped files, pointer shapes | the rest of `wl_data_device`; `cursor-shape-v1` |
| CJK through faces with PostScript outlines | CFF outlines in `glyphs` |
| Notifications, taskbar progress | the desktop portal, or nothing |
| An installer, a desktop entry and an icon | a `.desktop` file and the icon in the places a desktop looks; today fwterm is run from where it was built |
| X11 | a second window backend, if wanted |
| The program outliving a killed window | a cgroup or parent-death signal at spawn (§11 row 24) |

## 9. Package plan

One concern each; names are placeholders.

| Package | Concern | Reuse candidates (see §6, `prior-art.md`) |
| --- | --- | --- |
| `panelog` | append-only pane log: segments, line index, checkpoints, marks | reimplement: nothing surveyed does it |
| `vtfast` or `ansi-rs` 0.x | fast-path VT parser | port the technique from `vte` (MIT), Windows Terminal's `stateMachine.cpp` (MIT) or Ghostty (MIT), on std only |
| `vterm-rs` next | emulator with compact lines, checkpoint/restore, no whole-screen clones | extend ours; study Ghostty's `PageList` (MIT) and Windows Terminal's `textBuffer` (MIT) |
| `textindex` | n-gram index over log segments | reimplement likely (small) |
| `governor` | budgets from machine pressure | extract from atrium (memguard, compile pool, job/cgroup) |
| `glyphs` | font loading and rasterization | **built as [`glyphs-rs`](https://github.com/nativelite/glyphs-rs)** (2026-09-22): our own TrueType parser and exact-area rasterizer, the technique of stb_truetype / font-rs re-derived, no code taken (§8.6) |
| `gpu-*` | per-platform draw backends (D3D11, Metal, Vulkan/GL) + CPU fallback | study Windows Terminal's AtlasEngine (MIT, D3D + D2D fallback) and Ghostty's Metal/OpenGL renderers (MIT) |
| `http-rs` (or reuse `web-server-rs` parts) | minimal HTTP client over std sockets, for a local model server | our own; std has none |
| `gpuscan` (spike) | optional GPU text scan: CUDA Driver API, Vulkan/Metal later, CPU fallback | spike only if the M0 harness shows unindexed scans matter |
| the app | window, input, panes, blocks, views, composition | new, reusing atrium's agent layer |

## 10. Milestones

| Milestone | Deliverable | Proof |
| --- | --- | --- |
| **M0 Harness** | throughput and latency benchmark: N panes of recorded agent output, timestamped key echo, frame timing, RSS, disk rate. vtebench (MIT/Apache) supplies workloads, but it measures only PTY read speed, not latency or frames, so it can't be the harness. Includes experiments E1, GPU contention (`compute.md`), E2, built-in console host vs OpenConsole (§11), and **E3, CPU attribution** (§8.7b) | a baseline table for atrium today and for 1–2 existing terminals; the E1 contention table on the RTX 3070; the E3 attribution table that says which stage is worth offloading |
| M0 status (2026-09-22) | **Mostly delivered.** `resmon` (four-resource attribution, E3) and `fwbench` (`flood`, `echo`, `combined`, `disk`, `read`, `parse` = E4, `compose` = E5, `gpu`) are in `crates/`, plus `fwcuda` (CUDA Driver API) and a noisy-run guard on every mode. Headline numbers on the quiet reference machine: transport **139 MiB/s over ConPTY** vs **1,854 over pipes**; log drive **≈1,800 MiB/s sustained** write-through, **2,745** cold read; full VT emulation **1,828 MiB/s** across 16 threads after the span tokenizer; the composed pipeline **1,312–2,429 MiB/s**, and **~92 % idle** at the 273 MiB/s target. **E1 done 2026-09-24** (GPU contention, `compute.md`): inference costs the renderer nothing measurable; GPU compute must batch launches of at least 4 MiB. **E2 done 2026-09-22**: OpenConsole beats the built-in host on every measure; how to ship it is a founder decision. Measured since the last status: the crash/replay test (E6) and key echo against the composed pipeline | [`crates/fwbench`](../crates/fwbench), [`crates/resmon`](../crates/resmon), [`crates/fwcuda`](../crates/fwcuda) |
| **M1 Headless core** | `panelog` + fast parser + `vterm` checkpoints, driven by the harness with no UI | throughput and history targets met headless |
| M1 status (2026-09-22) | **Delivered, headless.** `panelog` (append, crash-safe recovery, sparse line index, checkpoints, trigram search, marks), `vterm` checkpoint/restore and `ansi::MarkScanner`, driven by `fwbench history`. §4 history target met at 100 GB: open 0.3–0.4 s, jump to any line 0.1–0.3 ms, search ≤ 0.5 s; pane rebuild p99 6.9 ms with 1 MiB checkpoints; last failed command found in 0.18 ms. Open: compression of cold segments (a proposal), and running checkpointing off the writer thread | [`panelog-rs`](https://github.com/nativelite/panelog-rs), [`crates/fwbench`](../crates/fwbench) |
| **M2 atrium adopts it** | unbounded history, search and crash replay inside atrium | atrium benchmarks don't regress; replay after a kill |
| **M3 Renderer spike** | one platform (Windows; Vulkan per §8.6, D3D11 only if it falls short), glyph atlas, damaged-row redraw, CPU fallback | frame time and latency under flood vs. baseline |
| M3 status (2026-09-22) | **Spike delivered on Windows with Vulkan, not D3D11** (§8.6 puts Vulkan first; this row said D3D11). `fwrender`: frame with row damage, glyph atlas, CPU reference renderer, a Vulkan backend that matches it pixel for pixel, and a Win32 window. `fwbench render` at 164 fps: output to present p99 ≤ 7.2 ms on Vulkan against 10.7–18.3 ms on CPU; Vulkan's frame cost is flat at ~0.2 ms up to 2560x1400; idle draws 0 frames. Our own glyph rasterizer (`glyphs-rs`) replaces GDI: the same cells, and with the default sharpening (vertical fit, stem align, stem snap; switchable off) about as crisp as GDI's hinting at the same cost per glyph. Measured against Windows Terminal, Alacritty and WezTerm from the outside (`fwprobe`): key-to-screen latency tied with the fastest within the instrument's one-frame resolution; throughput set by the console host, where fwterm reaches 83 MiB/s on OpenConsole 1.24 against Windows Terminal's 115. Open: the throughput gap on the same host, and the installed-OpenConsole launcher (§11 row 6). Decision 4 is confirmed as Vulkan, and the `vterm` scroll-region cost found here is fixed | [`crates/fwrender`](../crates/fwrender), §8.6 |
| **M4 App alpha** | window, panes, blocks, cross-pane search, governor | all §4 targets measured on the reference machine |
| **M5 Beta** (founder, 2026-09-29) | a settings screen; packaging and first run (an installer, fwterm usable out of the box); the agent layer (agents' own events, from atrium's bus, as blocks beside shell commands, §8.7); foldwave's own look (branding, leaning toward a neo-Tokyo feel) | each piece checked in a window, §4 targets still met; then the engine packages held for the beta may be released (founder approves each) |
| M5 status (2026-11-09) | **v0.2.0 cut as a GitHub pre-release on 2026-11-09** from `1dd3ba2` (installer `foldwave-setup-0.2.0.exe`, 3,885,568 bytes, sha256 `ba9765cd…ae99e`; gate green, 424 tests; notes name what was and was not window-checked), carrying the agent layer's four slices (§8.7c). Before it, **v0.1.0 cut as a GitHub pre-release on 2026-10-29** from `76cab43` on the private repo (installer built from that commit; gate green before the build). In: the settings sheet, packaging and first run, the Mirai look, and the agent layer's first slices (decisions, presences, finished and failed agents, the activity ribbon, §8.7). Still owed: the beta check in a window on the reference machine (the installed copy's first run, the settings sheet's mouse, the strip's buttons, Ctrl+Shift+J, the ribbon under a real atrium fleet). Next for the agent layer: the fit with atrium's next release, §8.7c (all four slices built 2026-11-09, after the pre-release, so the beta check also covers them: a title in the strip, a bell's ask, a toast, a badge, the strip under an `--allow-ctl` atrium, and a Claude Code lead's teammates opening as panes; founder decisions listed there) | [v0.2.0](https://github.com/nativelite/foldwave/releases/tag/v0.2.0), [v0.1.0](https://github.com/nativelite/foldwave/releases/tag/v0.1.0) |
| M4 status (2026-09-24) | **Alpha proof met (2026-09-29): every §4 target measured in fwterm on the reference machine; scorecard in §10.1.** Before that, under way: Route A bundled: `tools/fetch_conpty.py` fetches Microsoft's ConPTY package (pinned, SHA-256 checked) beside `fwterm.exe`, with `THIRD-PARTY-NOTICES.md`; each pane falls back to the system conhost if the bundled host cannot start (pty-rs 1fa80be). **Scrollback (hot tail):** `ansi::Screen::with_history` keeps lines scrolled off the top as a ring of the screen's own rows (no copy), `vterm` `Term::with_history`, `fwrender::Frame::update_view`; fwterm scrolls with the wheel and Shift+PgUp/PgDn, anchored on the text while output flows, typing returns to live (default 10,000 lines). Cost measured: pipe lane 605.5 MiB/s without history, 418.1 with 10,000 lines — cold rows in a ~35 MB ring; compact lines (§8.3) are the fix. **Deep history (2026-09-23):** `fwterm --log DIR` writes the pane's output to its own panelog on a logger thread (bounded 4 MiB queue: the reader waits for the disk rather than growing memory; flushed when idle and on close), with a `vterm` checkpoint per MiB taken under the pane lock so it lands at the right offset. Scrolling past the in-memory history opens the log and rebuilds the screen at that line (nearest checkpoint + replay; p99 6.9 ms measured in M1). Checked in a window: 3,000 lines with 100 in memory, wheel back ~1,000 and ~2,930 lines showed lines 1974–1994 and 54–74 from the log. Pipe lane with logging 359.0 MiB/s (358.7, 359.0, 361.4), paced by panelog's single-thread writer; 418 without. Opt-in at first; on by default since 2026-09-24, within a budget (below). The hand-over between memory and log is approximate when lines wrap (a wrapped line is one log line, several screen rows). **Several panes (2026-09-23):** a window holds a tree of split panes over one cell grid, one-cell `│`/`─` dividers with joined corners, the lines around the focused pane in blue, all drawn into a single `fwrender::Frame` (`Frame::set_grid`, `update_view_at`, `put`), so neither backend changed. Windows Terminal's default keys: Alt+Shift+Plus/Minus/D split, Alt+Arrow or a click moves focus, Ctrl+Shift+W closes; a pane whose program exits closes, and the last one closes the window with its exit code; `--panes N` opens a near-square grid. Console-lane exit is now detected from the process (polled every 50 ms), since the console host keeps the output pipe open after its client exits; a closed pane's pseudoconsole is released (checked: its OpenConsole goes away). Measured over Remote Desktop on a noisy machine, so relative numbers only. One pane, pipe lane, 1 GiB via `fwprobe throughput`, alternating old/new builds: median 375.8 MiB/s before, 376.9 after, no regression. 16 panes, 1 GiB of `fwbench --emit` each, 2400x1300, `--max-fps 165`: one window against 16 separate windows of the same pane size, history off: 13.7 s output span at 132 fps against 15.6 s wall at 128–149 fps; history 10,000: 27.5–30.3 s at 90–109 fps against 32.6 s at 107–136 fps. Getting there took one fix: the UI thread took the 16 pane locks one after another, each waiting out that reader's chunk, and fell to 43–56 fps with history on; it now raises every due pane's `want` first so the waits overlap. Both layouts stall up to ~1.3 s now and then with 10,000-line history; that is the cold-memory cost compact lines address. **Selection and copy (2026-09-23):** drag selects within a pane (double-click: a word, by Windows Terminal's delimiters); the selection is pinned to output lines, not window rows, so it stays on its text while output scrolls in or the view scrolls back, and copies from history after its lines leave the screen (checked: the same two lines copied before and after ~40 new lines scrolled in). Ctrl+Shift+C copies, Ctrl+C copies while something is selected and otherwise still reaches the program (checked: it interrupts `ping`); Ctrl+V / Ctrl+Shift+V paste, line breaks sent as Enter. Cells are highlighted through `fwrender::Highlight` and the palette's selection colour; the clipboard is Win32 `CF_UNICODETEXT` on `fwrender::win::Window`. Since then: a wrapped line copies as the one line it was (2026-09-27 (ansi c0d2889 keeps a wrap mark per row and history line; vterm 33ecc3e sets it on autowrap; pane hosts send the marks with updates and history lines); bracketed paste and a hidden cursor are honoured since 2026-09-27 (vterm 1316682 tracks `?2004`, exposes `?25`; pane hosts send both with each update): a paste is wrapped in `ESC[200~`/`ESC[201~` when the program asked, with any such markers in the text dropped, and the cursor is not drawn while hidden. Dragging a selection past a pane's top or bottom scrolls it (2026-09-27): every 50 ms while held, moving or not, one line per row beyond the edge up to half the pane (`select::edge_scroll`), no further back than memory holds, the selection extended to the edge row; not in the view rebuilt from the log. Selection in the view rebuilt from the log (2026-09-27): drag, double-click and copy work on that screen's rows; the selection belongs to the rebuilt screen it was made on and stops showing once the view moves, since that view's rows line up with log lines only approximately. **No stray console (2026-09-23):** fwterm was a console-subsystem program, so started from Explorer or `Start-Process` it also got a console window of its own. It is now a GUI-subsystem program: one window (checked: its only visible top-level window is its own; its children are just the pane's OpenConsole and shell). Messages go to stderr when that is redirected, else to the terminal it was started from, attached only for the write (`fwrender::win::write_parent_console`) so that terminal's Ctrl+C never reaches fwterm (checked: `--bogus` shows its usage in the launching console). A shell no longer waits for fwterm; tools that launch and wait on it (`fwprobe`) are unaffected. **Fonts by name (2026-09-23):** `fwterm --font NAME` picks an installed family. `glyphs::describe` reads only each file's table directory and its `name`, `OS/2` and `post` tables; `fwrender::FontCatalog` scans the system and per-user font folders (305 faces in 12–20 ms, 5 runs, warm) and picks regular, bold, italic and bold italic by weight and slant. Without `--font`, the default loads from its known files with no scan. An unknown name lists the monospaced families found. Checked off-screen (CPU renderer to an image): Consolas and Courier New with all four styles, Lucida Console (regular only, as shipped), Cascadia Mono and Ubuntu Mono (per-user folder). A single-file variable family like Cascadia Mono draws bold from its own file at `wght` 700 (2026-09-27; glyphs a07c118 applies `gvar`; `FontFile::variations`); fwterm's default font is JetBrains Mono 2.304, compiled into it (founder, 2026-09-28: chosen for a simple, legible feel over Cascadia, Geist, Commit and Source Code Pro, compared off-screen; built in rather than fetched, so every build has it): its variable upright and italic files in `crates/fwrender/fonts/` (SIL OFL 1.1; `fwterm --licenses`), bold and bold italic their `wght` 700 instances; the system catalog lists it first, and any installed family still works with `--font`, and one without an italic face draws italic as its upright face slanted (2026-09-29, §11 row 12); CFF (`.otf` PostScript) outlines are refused with a clear message. **Compact lines (2026-09-24, §8.3):** `ansi::Screen` history now stores each line as it leaves as UTF-8 text plus runs of style in 64 KiB chunks (a one-style line: 12 bytes over its text), not as a row of 20-byte cells in a ring. The screen tracks, per row, whether everything written is one-byte characters in one style and mirrors those bytes, so the usual row is stored by copying them. Measured on the noisy Remote Desktop machine, old and new builds alternating. 16 panes, 1 GiB of `fwbench --emit` each, 2400x1300, `--max-fps 165`, 10,000-line history, 3 runs each: output span 26.2–27.1 s before, 16.4–16.7 s after (no history measured 13.7 s earlier); 107–108 fps before, 136–138 after; worst frame gap 133–222 ms before, 33–50 ms after; peak working set 239 MiB before, 119 MiB after. One pane: no change. `fwprobe throughput`, pipe lane, 1 GiB: 341–411 MiB/s before, 395–399 after. Emulation alone (177x47 flood, 9 rounds, medians): 10,000 lines cost 32% against no history, 35% with the ring. So the single-pane cost is now per-line work, about 20 ns in an emulator doing about 80 ns a line, not cold memory; recovering it would need cheaper style comparison or storing off the emulating thread. Styles are stored inline per run, 9 bytes each, not interned: runs are few, and a per-pane table would only grow. Scrolled-back views and copy decode a line once (`Screen::history_row`). **Logs by default (2026-09-24, §8.4):** every pane logs unless `--no-log`, to the fastest drive `--choose-log-drive` found or the OS's place, within a 10 GiB budget that also keeps a tenth of the drive free. Logs are chains of generations deleted oldest first; a coloured warning opens each pane when the drive is nearly full; scrolling back crosses generations (tested: rebuilds either side of a roll-over, and after the older one is deleted). The reader now hands bytes to the logger before the emulator sees them (§8.1). `resmon::volume` gives free space and the fixed drives. Details and measurements in §8.4. A pane whose log stops (a failed write, flush or roll-over, e.g. a full or removed drive) says so once in red, keeps new output in memory, and parses live from then on, since a hidden pane can no longer catch up from its log; the governor stops shedding it (2026-09-27). **GPU search index (2026-09-24, §8.7a):** the logs' search signatures are built on the GPU for every pane, off the loggers (−13 to −15 % of fwterm's CPU while logging a flood; identical to panelog's own). **Blocks (2026-09-24, §8.7):** shell-integration marks (OSC 133) cut output into commands; cmd.exe is set up automatically; Ctrl+Up/Down jump between prompts and Ctrl+Shift+O selects a command's output; marks are stored in the log. **Cross-pane search (2026-09-24, §8.5):** Ctrl+Shift+F searches every pane's log (all generations, indexed), newest first, and shows each hit rebuilt from the log with the match highlighted. **Idle (2026-09-25, §4):** measured on today's fwterm (logging, GPU indexer, governor on), idle 30 s after settling: 1 pane 0.35–0.50 % of one core, 16 panes 0.94 % (0.06 % of the machine), GPU no busier than with no fwterm (0.1–0.5 % vs 0.3–0.4 %). 16 panes first measured 3.1 %: loggers woke every 50 ms and console panes polled for exit every 50 ms. An idle logger now wakes once a second, and exit is polled every 200 ms. **Governor, first slice (2026-09-24, §8.8):** `resmon::cpu` (CPU sets, CPU time, thread placement); placing readers and the UI thread on P-cores measured no better (16 panes lost 10–20 % of their frame rate), so it is off by default (`--place fast`); under CPU pressure frames drop to 30 fps except just after input, which saves GPU work but only 2–4 % of fwterm's CPU, whose cost under a flood is parsing; a RAM budget per pane, deferred then (16 panes peaked at 119 MiB of 48.5 GB free), is built since 2026-09-29 (§8.8, memory budget). **Zoom and hidden-pane shedding (2026-09-24, §8.8):** Ctrl+Shift+Z zooms a pane; hidden panes only log (the default, §11 row 10; `--hidden busy` sheds only under pressure), and each catches up exactly from its log when shown (200 MB in about 0.3 s, without stalling the window). With 4 flooding panes and one shown, fwterm's CPU fell about 40 %. §8.2's checkpoint rebuild cannot work for an unparsed pane; the frozen emulator plus log replay replaces it. | [`crates/fwterm`](../crates/fwterm) |

M1–M2 pay off in atrium before any GPU work, which de-risks the expensive part.
The local AI server (§8.7a) comes last, if at all (founder, 2026-09-29: a nice feature, but it adds complexity to the idea).

### 10.1 M4 alpha scorecard (2026-09-29)

M4's proof is every §4 target measured on the reference machine. Each row is
fwterm itself, with today's defaults (pane hosts, logs on E:, GPU indexer,
governor), unless it says otherwise.

| §4 target | Measured in fwterm | Where |
| --- | --- | --- |
| Input latency | Key to screen tied with Windows Terminal, idle and with 16 panes flooding: p50 23.08 against 23.24 ms (over Remote Desktop, a 31 ms step). Isolated panes at parity with in-process: key echo p50/p90/p99 7.86/11.28/13.02 against 7.25/11.45/13.41 ms. That meets the founder's bar (2026-09-23): tie Windows Terminal, no slowdown under load. The "< 5 ms p99 over the shell" figure itself is the composed pipeline's (p99 0.68 ms), not end to end | §8.6, §8.8a |
| Throughput | 16 isolated panes: 1,111–1,136 MiB/s together (the target is 273), 115.2–132.6 fps | §8.8a, `2c4e8b0` |
| Idle | 16 panes at a prompt: 0.78–0.88 % of one core over 30 s for the window, pane hosts and console hosts together (2 runs, 2026-09-29) | §4 |
| History | 104 GiB: search 238–284 ms in a window, earlier sessions included (799 ms cold); open 0.3–0.4 s and jump 0.1–0.3 ms (M1); the log view rebuilds in 6.9 ms p99 | §8.5, §11 row 13 |
| Memory | A budget of 64 MiB a pane (a 1,024th of RAM). Pane hosts peak at 33–43 MiB on the worst output tried, flat as history grows | §8.8 |
| Crash | 16 flooding panes killed 6 times: 96 of 96 logs exact prefixes | E6 |
| Fault isolation | A crashed pane host is replaced 99 ms later. A lost GPU device gets a new one in 78–92 ms, or after 3 a minute the CPU renderer, in 17 ms. The indexer signs a failed batch on the CPU and reopens CUDA. All other panes keep running | §8.8a |

Open, not blocking the alpha:
- A crashed program itself is not recovered. Its pane restarts with a fresh
  shell, and its output so far stays in the log.
- There is no AI server yet, so that part of the fault-isolation target is
  not tested.
- The p99 < 5 ms end-to-end check needs the local display or a 240 fps
  camera (founder call, 2026-09-23).

## 11. Decisions

Founder answers of 2026-09-15.

| # | Question | Decision | Notes / still open |
| --- | --- | --- | --- |
| 1 | Name, product | **foldwave**, a new product | Anime-themed (Macross), picked from vetted shortlists; see Naming below. atrium continues and adopts the engine crates (M2) |
| 2 | App license | **FSL-1.1-Apache-2.0**, like atrium | Engine crates stay MIT. `crates/fwterm` (the app) carries it since 2026-09-30 (its Cargo.toml had said MIT; founder: FSL, which keeps it from simply being picked up); fwrender, resmon and fwcuda (engine) and fwbench, fwprobe (measurement tools) stay MIT |
| 3 | Reusing open source | **Inspiration over original code.** Copying is a rare exception | Now in [standards/zero-dependency.md](https://github.com/nativelite/ops/blob/main/standards/zero-dependency.md). Inspiration needs no notice; any copied code keeps its MIT/Apache notice (a legal requirement) |
| 4 | GPU binding | **Our own bindings, not wgpu.** **Founder decision (2026-09-22), after the M3 spike: Vulkan first**, CPU fallback, Metal later | The spike found Vulkan on Windows pixel-exact against the CPU reference, at ~0.2 ms of CPU per frame at any window size (§8.6), so there is no case for D3D11 or D3D12. One thing to watch: FIFO presentation did not pace to the 164 Hz display on the reference machine, and we pace frames ourselves. If pacing or remote desktop ever fall short, a DXGI flip-model present path is the Windows-native answer to test |
| 5 | Platforms | **Windows first**, groundwork for others | Vulkan and a pane-transport interface keep Linux close; macOS gets Metal later |
| 6 | Console host | **Decide by measurement (experiment E2).** Founder wants the most performant option. **Measured 2026-09-22: OpenConsole is clearly better** (3× throughput, p99 under a flood 0.31–0.43 ms vs 6.2–9.9 ms, 6× less host CPU per byte). ~~Founder decision (2026-09-22): use the OpenConsole that Windows Terminal installs, through our own launcher; bundling Microsoft's binaries not approved.~~ **Superseded — founder decision (2026-09-23): two lanes.** (1) Agents run with no console, over plain pipes, wherever they document a non-interactive mode: native transport, measured 4.1–4.3 GB/s per pane. (2) Everything that needs a console runs under **Microsoft's `Microsoft.Windows.Console.ConPTY` package (MIT), shipped with foldwave** — `conpty.dll` plus the `OpenConsole.exe` beside it — falling back to the built-in `conhost.exe` whenever it is missing or fails to start (slower, never broken). Why the change: Microsoft documents only `CreatePseudoConsole` (built-in host) and this package; driving Terminal's installed copy needs undocumented console-driver calls that only Windows Terminal itself makes, while WezTerm and Microsoft's node-pty ship the package (§8.6, `prior-art.md`). A console driver of our own was ruled out: console programs reach Windows' driver whatever we install, and programs that could be changed to use ours can use a pipe instead | Measured below and in §8.6. Linux/macOS use ptys |
| 7 | GPU compute | **Use the GPU wherever it helps**, balanced across SSD, RAM, GPU and CPU | Every GPU path gets a CPU path and a benchmark; §8.7a lists the candidates; local AI stays out of process |
| 8 | Targets | **Confirmed**, plus **fault isolation**: a crash recovers without taking the ship down | §4 targets; §8.8a design |
| 9 | Leveraging the whole machine | **Aim offload at work that is GPU-shaped, not at the utilization number.** The governor's first input is CPU pressure | Founder observation 2026-09-15: CPU 80–99% while the GPU idles. §8.7b places every stage and names what will never move; index construction (§8.7a) is the new GPU candidate; E3 measures it |
| 10 | Hidden panes | **Founder decision (2026-09-24): a hidden pane stops parsing by default** (`--hidden always`); shedding only under CPU pressure (`busy`) and never shedding (`never`) stay as options | Shown again, a pane catches up from its log (200 MB in about 0.3 s, §8.8). The cost is that short fast-forward on switching, bought with about 40 % of fwterm's CPU while panes are hidden |
| 11 | Fault isolation | **Founder decision (2026-09-25): every pane runs in a pane host process by default**; `--no-isolate` keeps it in the window's process | "It keeps it more resilient." Measured at parity on throughput, frames and latency, ~9 % more CPU for one pane; a crashed host restarts in ~0.1 s (§8.8a). Hosts sign their own logs by default (founder decision 2026-09-27): signing them on the window's GPU measured as a net CPU loss (§8.8a); `--host-signs gpu` keeps it |
| 12 | Italic without an italic face | **Founder decision (2026-09-29): slant the upright face**, as Windows Terminal does | Found in the case-test pass: `--font "Cascadia Mono"` drew italic upright where its italic file is not installed. fwrender slants the regular (or bold) outline by `SLANT` (0.2, about 11°) about the cell's middle, so it stays in its cell; a family with a real italic face uses it |
| 13 | Search scope | **Founder decision (2026-09-29): Ctrl+Shift+F searches earlier sessions' logs too**, not only this window's | Found in the case-test pass: a new window never searched the logs of earlier runs. Hours of agent output across restarts is the case the logs exist for (§1). Built 2026-09-29: every marked session folder in the log root is searched with this one's panes, a worker per core; a hit says which pane of which session ("pane 13 of a session started 36 h ago") and opens in the focused pane, as a closed pane's does. A pane log whose line breaks are mostly bare line feeds (a pipe pane's) is replayed as a pipe pane's, whatever this window's lane. Measured in a window on 104 GiB of an earlier session (16 panes): 799 ms the first search, then 276–284 ms |
| 14 | Multi-line paste | **Founder decision (2026-09-29): ask before pasting several lines into a program that did not ask for bracketed paste** (a shell then runs each line), with a setting to turn it off for the settings screen to come | PSReadLine 2.4.5 never asks for bracketed paste (checked in the case-test pass), so pwsh runs pasted lines one by one. Windows Terminal warns the same way. Built 2026-09-29: a bar over the window's bottom row says how many lines, Enter pastes into the pane it was meant for, Esc drops it; not asked in a full-screen program or when the program asked for bracketed paste. `paste_warning = off` in `fwterm.conf` turns it off (checked in a window with pwsh: asked, cancelled, pasted, and off) |
| 15 | A crashed program | **Founder decision (2026-09-29): not recovered, by nature** | A process that has died cannot come back. The pane restarts with a fresh shell, says so in red, and its earlier output stays in the log, searchable (§8.8a) |
| 16 | Beta scope | **Founder decision (2026-09-29): M5 is a settings screen, packaging and first run, the agent layer, and foldwave's own look** (neo-Tokyo leaning) | The local AI server comes last, if at all (§8.7a). The look is a proposal until the founder picks one. **Settings sheet built 2026-09-29** (`settings_ui.rs`, the Mirai-05 board): Ctrl+, opens it over the panes, drawn in the grid; Appearance (theme, font, size, instrument strip), Paste (the multi-line question), Logs (folder, cap). Keys: arrows, Tab, Enter to edit or press, Ctrl+S, Esc. Mouse (2026-10-18, the founder wanted to click around the sheet): a click selects a row, flips a switch, steps a choice (its `‹` back), opens text for typing or presses a button, one outside the sheet closes it, and the wheel moves the focus; `Form::click` reads the same layout `render` draws. Saving rewrites only its keys in fwterm.conf, every other line kept; theme, strip and paste question apply at once, the rest say `next start`. `font =` and `px =` are new settings keys (`--font`/`--px` still win). Checked in a window with a scratch settings file: classic applied live, the strip hidden live, the file's own lines kept. **First run built 2026-09-29** (`first_run.rs`, the Mirai-06 board): while there is no `fwterm.conf` (or with `--first-run`; not with `--pipe` or `--stats`), the window asks three things before any pane starts, drawn in the grid like the sheet. *Shell*: the shells found (PowerShell 7, Windows PowerShell, Command Prompt, Git Bash, WSL), saved as the new `shell =` key (a program after `fwterm --` still wins; cmd.exe without either); one found on PATH is saved by name, since a Store install's folder carries its version. *Logs*: every fixed drive measured for durable writes on a thread, one at a time, with a meter; the fastest with room for the cap is chosen unless one is picked, and Enter on Continue keeps whichever is fastest when the step is left; a drive that cannot be written says why. *Look*: the theme, previewed live with its sixteen colours and title bar, and the instrument strip. Finish saves the five keys (other lines kept); Skip saves nothing, so it asks again. Closing the window stops the measurement after its current 1 MiB write and removes its scratch folder (a killed process leaves it). The sheet gained a Shell field. Checked in windows with an empty scratch settings folder: the three steps, the meter mid-measurement, a drive that cannot be written (G:), classic previewed, the strip off, pwsh started from `shell = pwsh.exe -NoLogo` with logs on E:, no first run on the next start, and no scratch folder after closing mid-measurement. **Packaging built 2026-09-30:** the download is one file, `foldwave-setup-<version>.exe` (`python dev.py package`, `tools/package.py`), which is fwterm itself carrying Microsoft's ConPTY files (fetched pinned and SHA-256 checked, built in through `FOLDWAVE_CONPTY_DIR`). Started under that name (or with `--install`) it installs for the one user, no administrator: fwterm.exe, conpty.dll and OpenConsole.exe into `%LOCALAPPDATA%\Programs\foldwave`, a Start-menu shortcut (Shell Link written by `install.rs`: an item list the shell resolves, with the name, working folder and icon), and an Apps & features entry through `reg.exe import` whose Uninstall runs `fwterm.exe --uninstall`; adds the install folder to the user's own PATH, so `fwterm` works in any terminal opened afterwards (read and written back through `reg export`/`reg import` in UTF-16, so no other entry or the value's type changes; then `WM_SETTINGCHANGE` is broadcast, `fwrender::win::announce_environment_change`); then it starts the installed fwterm, whose first run follows. Added 2026-09-30 after the founder's `fwterm` was not found in a terminal; checked on the real user PATH: install appended the folder once, a second install nothing, uninstall left it identical in text and type. A file in use (a foldwave window open) is renamed aside, which Windows allows, and swept on the next install. Uninstall removes the entry, the PATH entry, the shortcut and the folder's own files (its own exe just after it exits) and keeps settings and logs. A failure shows in a small Mirai window; `--quiet` shows none and starts nothing. `fwterm.exe` now has its own resources, written by `build.rs` with the standard library (`winres.rs`) and taken by the MSVC linker as a `.res` file: the Reticle at 16-96 and 256 px from the same code as the window icon, and version information (foldwave, nativelite, the crate version) for Explorer and Task Manager. 3.3 MiB in all. Checked without a window: the icon read back through Windows at 16, 48 and 256 px, the version strings; an install into scratch folders (files identical to the build and the pinned package; the shortcut's target, folder, icon and description read back by `WScript.Shell`; every Apps & features value), a reinstall with the old exe held open (set aside, new one written), and an uninstall run as the installed copy (folder, shortcut and entry gone). Not checked in a window: the post-install start and the message window. **The founder's atrium session (2026-09-30), four findings, all fixed.** (1) *Mouse for programs* (atrium's Ctrl+A m clicks, scrolling inside it): fwterm never reported the mouse. `vterm` now tracks `?1000`/`?1002`/`?1003` and `?1006` (`Term::mouse_tracking`, `mouse_sgr`; not in checkpoints), pane hosts send them in the update flags, and `mouse.rs` encodes presses, drags, releases and the wheel (SGR, or the original encoding up to column 223) for the pane under the pointer; Shift keeps the mouse fwterm's (select, scroll back), as does a view scrolled into history. On the alternate screen with no tracking the wheel sends Up/Down, three a notch, as Windows Terminal does. On Windows atrium does not read these sequences itself: rawterm turns on console mouse input, the console host asks the terminal for SGR reports (the `?1000`..`?1006` in the log) and turns fwterm's reports into mouse events for atrium. Checked with a probe program in a pane that printed its input into the pane log (off-screen, keys and clicks posted, focus unchanged): `ESC[<0;6;3M`, `ESC[<32;14;3M`, `ESC[<0;14;3m`, `ESC[<64;..M`, `ESC[<65;..M`, and three `ESC[A` per notch on the alternate screen. Not checked: atrium's own reaction to a real click (needs the founder's mouse). (2) *Scrolling back after a full-screen program* showed its screens (founder: skip them, keep them reachable): the reader marks each alternate-screen switch in the log (`E`/`X`, `altscreen.rs`, a split sequence found across chunks; the chunk's marks now go to panelog sorted, which rejects them out of order), and the log view counts only lines outside those stretches, both ways (`line_back`, `back_of`, so Ctrl+Up agrees); a search hit inside one still opens that screen. (3) *Leftover characters in atrium* (`botherun`, `Ra` at line starts): not foldwave, whose log replayed through vterm and through Windows' own console host (hidden, 67x284) gave the same screen. Root cause (a diagnosis agent, byte-level): rawterm's Windows raw output mode lacked `DISABLE_NEWLINE_AUTO_RETURN`, so the console atrium writes to turned the bare LF its inner console host moves down a row with into CR LF: indented rows landed in column 0 and cells atrium skipped as unchanged kept old text. Restoring those 40 bare LFs in the captured bytes gave a clean screen. Fixed in rawterm (the flag, with a fallback for a console that refuses it; matches clearing `OPOST` on Unix); atrium and agtop gates green. (4) *A message to another agent that seemed lost* had arrived and run; the lead's wait ended while the new agent's hooks were still slow |
| 17 | foldwave's look | **Founder decision (2026-09-29): 未来 Mirai, a holographic-HUD look, ships as the default; the colour scheme is customizable** | Picked from six directions sketched on a design canvas (claude.ai artifact BDHeQTZMqywKCdCm75o7nS). Icon: 01 Reticle (a hex frame with ticks and a lilac wave locking onto a cyan dot). Wordmark `[ FOLDWAVE ]` in Michroma, with フォールドウェーブ; all lockups kept. Colours: background #060b12, surface #0d1622, text #dff6ff, dim #7f9bb0, accent #5ef2ff, holo #b9a6ff, selection #173247, bar #0f2233, rules #5ef2ff at 25 %; terminal colours 0-15 #0d1622 #ff5c7a #4dffb4 #ffe066 #5aa9ff #b9a6ff #5ef2ff #cfe6f2 #6b8296 #ff8aa0 #8affd0 #fff09a #8cc4ff #d4c8ff #9ff8ff #ffffff (each but 0 at 4.5:1 or better on the background). The terminal: focus shown by cyan corner brackets, hairline rules, an instrument strip under the title bar, `FIND ›` in the search bar. **Built 2026-09-29 (colours):** `theme.rs`, Mirai the default and `classic` the old greys (`--theme`, or `theme =` in fwterm.conf); any colour changed with `color.<name> = #rrggbb` (bg, fg, selection, dim, accent, rule, bar, bar_text, error, ansi0..ansi15), a key it cannot use named once. The dividers are hairlines in the rule colour, and the focused pane's corners run a few cells in the accent; the bars' names (`FIND ›`, `PASTE ›`) are in the accent. Checked in windows: 4 panes in Mirai and in classic, and an orange accent and brown bar set in a scratch settings file. **Built 2026-09-29 (window):** the Reticle is drawn in code (`icon.rs`, 16 samples a pixel, a simplified form at 24 px and under) at the two sizes the window's DPI needs, 0.8 ms at 100 % and 6.2 ms at 300 %, and set as the window's icon; the title bar takes the theme's `title_bar` colour, text and rule (Windows 11 DWM attributes; classic leaves the system's). The executable's own icon in Explorer: built 2026-09-30, see row 16 (packaging). **Built 2026-09-29 (instrument strip):** the grid's top row, in the title bar's colour: `PANES · FOCUS · CPU · LOG <drive> <free> FREE · INDEX · HOSTS up/all` (`strip.rs`; hosts in green, red when one is down). CPU is fwterm's (window and hosts) share of the machine, from the governor's half-second reading, which wakes the window only when the tenths it shows change; free space is read every 5 s. `instruments = off` in fwterm.conf hides it. At its right end, `SETTINGS` and `HELP`, lit under the pointer, which becomes a hand, open the settings sheet and the keys help (F1), for whoever does not know the keys (a gear glyph was tried first and came through the font fallback wider than a cell). Idle, 16 panes, 4 runs of 30 s: 0.78–0.99 % of one core, against 0.78–0.88 % without it **Smooth resizing (2026-09-30):** the founder found resizing rough: dragging an edge, the window grew undrawn and, from the top edge, the strip slid out of view until the mouse was released. Windows runs its own loop inside the window's message handling while an edge or the title bar is dragged, and fwterm drew from that same thread. `fwrender::win::Window` now runs its window and messages on a thread of its own, which that loop blocks; events reach the caller through a queue and an event handle, and a `Waker` goes straight to the caller, so fwterm keeps drawing at each new size while the edge moves. Shift, Ctrl and Alt are read on the window thread as each key or click arrives. Measured (2,000 characters posted from another thread each run, release, 3 runs; `input_to_wait_latency`): median 23.2–23.9 µs before, 27.6–33.1 µs after; p90 72–77 µs before, 84–98 after; p99 525–545 µs before, 480–543 after, against a 5 ms key-latency target. Checked: a test holds the window thread busy 600 ms, as the drag loop would, and a wake still ends `wait` within 200 ms; fwterm resized from a script to five sizes, growing from the top among them, drew the strip and the pane at each, as the old build did; characters posted to the window reached pwsh; the clipboard works from fwterm's thread (the founder's clipboard saved and restored around the test). The drag itself needs a real mouse and is the founder's to try. Also: the settings key is Ctrl and the comma key, which "Ctrl+," hid (the founder tried Ctrl and plus), so each pane's first line now says `settings: Ctrl+Comma`, as do the help and the first run. **The fold (2026-12-07, the founder's ask: the start felt slow, so a loading animation that is foldwave's own, 3D-like, an homage to the fold):** a pane shows it from its start until its program first prints something to see (`splash.rs`). A sheet of space is drawn out from a well, seen from straight above: its grid is pulled toward the well, rings sink into it, sparks fall in round it, and `[ F O L D W A V E ]` resolves out of noise under it; the view then turns 45 degrees, the well is seen to have depth, and so it waits, drifting slowly round. At the program's first character the sheet, now a ribbon, folds under itself until a far point of it lies against the well (space folded as it is pictured for faster-than-light travel: two distant points brought together), the two wells join, and the pane goes down through the join into a light that opens and fades, 1.1 s. A program given up on gets no arrival: the sheet draws back into the well. This is its second form: the first that day was a tilted disc with a two-armed wave, drifted toward and gone through; shown seven sketched studies, the founder asked for the well, drawn finer, with the wordmark, turned 45 degrees after the first view to show it in 3D, and then space folding. Drawn in the grid: each cell an upper half block, so two pixels with a colour each, the pane a small picture `cols` by `2 x rows`. Under it `FOLD ›`, the program and how long it has been waited for and, where there is room, what the window took to open, the renderer to start and the panes to be made, so a slow start says where it went. The panes a window opens with show it at once and whole (1.3 s from above, 0.6 s turning, 1.1 s folding and through: 3.0 s, where the first form took 1.17 s; first built at 1.75 s, the founder asked for it slower so that the name, which is small and was up only 0.7 s, can be read: it is now up 1.7 s, whole for the last 1.1 s of that), however soon the program speaks; what the pane has written stays whole, the picture being drawn only on its blank cells: the founder's first try on Windows showed only the opening point, "a square", because the shell spoke a moment after the pane started. In a pane opened later, a program that speaks within 120 ms never shows it, and once shown it plays through the same way. One that never speaks is let go after 30 s; nothing is held back and no key is taken: the pane under it is live and typed into throughout. `fold = off` in fwterm.conf shows none. `FOLDWAVE_TRACE_START=1` says once, to the terminal fwterm was started from, what the start took (window, renderer, panes, first frame, the program's first words). "Something to see" is a character other than a space outside every escape sequence (`splash::Scan`), so a console host's opening modes and title do not end it; a pane host tells the window in its update's flags (bit 6, `spoken`). While it shows, its pane is drawn 30 times a second; after it, nothing. Not shown with `--pipe` or `--stats`. ![the fold: from above, turned, folded, and through](img/fold.png) Checked on Linux in a window (the second form): with a shell held back 2.2 s, the sheet from above with the name resolving, turned, the caption counting, the ribbon folded with the two wells joined, the way through, the prompt; with bash, which spoke 3 ms after the first frame, the whole fold round the live prompt, and a line typed after it. The second form has not been run on Windows. **On the founder's Windows machine (2026-12-07, read off the caption in a screenshot, one run):** window 42 ms, renderer 297 ms (Vulkan), panes 18 ms, and the shell, `wsl`, not yet heard from at 11.4 s: fwterm's own start is about 360 ms to the first frame, most of it the renderer, and the slow start that prompted this is WSL's. The founder asked what the line through the middle was and whether one floats toward it and through: the line (the tear's light, kept after the disc opened) is gone once the disc is open, and the drift and the way through were built that day. **Not measured:** its cost while it shows on the reference machine (a throwaway probe in a 4-core cloud container, 200 draws of each stage, put one frame's drawing at a median of 0.2 to 0.35 ms in a 96 x 28 pane and 0.44 to 0.73 ms in a 320 x 80 one; that is not a benchmark and is not kept). Seen in the trace here: the Linux window takes 203 ms to open, nearly all of it the wait for the display's scale (§8.9), which is a start cost of its own to remove. **Not built:** a switch for it in the settings sheet; the fold on the first-run screen and before the first frame (the time the window and the renderer take is not covered) |
| 18 | Tabs | **Founder decision (2026-09-30): tabs are a later addition, not part of M5.** A tab that is not shown is not drawn or parsed, as a hidden pane is today (row 10); switching to one loads it lazily, catching up from its log, for the fastest window, with a loading animation while it does | Not built. The keys, where tabs are shown and the animation are proposals until then: Windows Terminal's keys (Ctrl+Shift+T new, Ctrl+Tab and Ctrl+Shift+Tab to switch), tabs listed in the instrument strip |
| 19 | The `tmux` shims (§8.7c, slice 4) | **Founder decision (2026-11-08): both shims share one small crate for the tmux verb parsing; atrium's shim is used inside atrium's panes, fwterm's everywhere else** | The crate parses the verbs Claude Code's team backend issues (`-V`, `new-session`, `split-window`, `send-keys`, `list-panes`, `kill-pane`, `display-message -p`, `capture-pane -p`, and `set-option`, `select-pane`, `select-layout`, `resize-pane`, `list-windows`, `new-window`, `has-session`, `show-environment -g`, `load-buffer`, with their flags and `#{…}` format strings; the full set is in [prior-art](prior-art.md#agent-teams-want-a-tmux-verb-set)) into a typed request and formats the replies; each shim supplies its own backend (atrium's ctl, fwterm's host channel). Std only, MIT, one concern (§1 of the charter). atrium's shim already landed on its main the same day (`src/tmux_shim.rs`, `25a0ded`, unreleased): the parsing is pure functions and the backend sits behind a `Broker` trait, so the extraction is a move, not a rewrite. **Built 2026-11-08 evening as [`nativelite-tmuxproto`](https://github.com/nativelite/tmuxproto) 0.1.0** (founder-chosen name; private repo, checkout `repos/tmuxproto`, `98644c4`; std only, MIT; verified here: no dependencies, gate green) **and published to crates.io the same night** (found by `cargo search` on 2026-11-09). fwterm depends on it by version and path as atrium does (`tmuxproto = { package = "nativelite-tmuxproto", version = "0.1", path = "../tmuxproto" }`). API (`src/lib.rs`): `parse(&[String]) -> Verb`, `Target` and `parse_target`, `expand(fmt, Option<&PaneView>, &View)` for `#{…}` strings, `sh_words`, `agent_name(argv)`, `trait Broker { caller, list, spawn(here, focus, role, argv), kill, send }`, `run(Verb, &mut dyn Broker, Host) -> Outcome { stdout, stderr, code }`, `Host { session_name, version_suffix }` (fwterm: `"fwterm"`, so `tmux -V` prints `tmux 3.5a-fwterm`), `NoBroker` and `needs_broker` for the verbs answered before a session exists, `WINDOW_ID = "@0"`. The crate itself refuses `capture-pane` (exit 1), so a host cannot expose pane text by accident; changes to the verb set go through its CHANGELOG. atrium is now only a backend plus the pane environment. **0.2.0** (`d560c80`, tag `v0.2.0`, 2026-11-09): `spawn` gained `focus: bool`, false when the tmux call carried `-d`, which Claude Code passes on every teammate spawn, so the new pane must not take the keyboard or the lead's human lands inside the teammate (found by atrium's e2e); `Verb::SplitWindow` and `Verb::NewWindow` carry `detached`. **0.3.0** (`881c9e5`, tag `v0.3.0`, 2026-11-09): `split-window` carries its `-t` target and `-l` size (`Verb::SplitWindow { target: Option<Target>, size: Option<String> }`), and `spawn` is `spawn(here, focus, beside: Option<usize>, size: Option<&str>, role, argv)`: `-t %N` arrives as `beside = Some(N)`, a window target or none as `None` (beside the caller), and `-l` raw (`70%`, `20`); a host honours the size when its layout can and ignores it otherwise, and the split still happens (atrium issue #17: Claude Code's first teammate splits the window with `-t @0 -h -l 70%`, each later one an existing teammate's pane with `-t %N` and `-v` or `-h`, and the shim had placed every one beside the lead). Breaking for a `Broker` implementation and a match on `SplitWindow`, nothing else. **All three versions are on crates.io** (0.1.0, 0.2.0 and 0.3.0, published 2026-11-09; read from the crates.io API). fwterm's shim builds against 0.3 from the start (`version = "0.3"`, path `../tmuxproto`). **fwterm's shim built 2026-11-09** (§8.7c, slice 4): `team.rs`, a `Broker` over the window's `nativelite-ipc` channel; checked in a window with Claude Code's argv forms |
| 20 | The control channel's transport | **Founder decision (2026-11-08): atrium's `ipc` module (the local JSON-line request/reply pipe or socket) moves to a shared `nativelite-ipc` crate after atrium 0.42.0 ships**; fwterm's host channel and its ctl client use it | Until then fwterm builds nothing on the module; slice 3's reads can start with a client of its own against the documented framing (one line each way per connection) if they are wanted before the move, else they wait. The move is atrium's release work (atrium issue #14), listed here so foldwave does not duplicate it. **Built 2026-11-09 as [`nativelite-ipc`](https://github.com/nativelite/ipc) 0.1.0** (private repo, checkout `repos/ipc`, `8646452`; std only, MIT; verified here: no dependencies, gate green, 23 tests on Windows; atrium depends on it since `aa69fbd` and its `src/ipc.rs` is a facade). **0.1.0 is on crates.io** (published 2026-11-09; read from the crates.io API); fwterm depends on it by version and path like every org crate: `nlipc = { package = "nativelite-ipc", version = "0.2", path = "../ipc" }`. API (`src/lib.rs`): `Listener::bind(addr)`, `poll() -> Option<String>` (non-blocking; one request handed out at a time, `respond` before the next `poll` yields another; a poll without a respond releases the client), `respond(&str)` (never blocks; the remainder drains on later polls; a reply over 8 MiB is refused with `{"ok":false,"err":…}`), `take_security_event()`; client `request(addr, line) -> String` (bounded and deadlined; EOF before the newline is an error); `address(app, pid)` gives `\\.\pipe\<app>-ctl-<pid>`, so fwterm's own channel is `address("foldwave", pid)`; `idle_ms`. Moved as a move: the SDDL and first-instance flag, the 0600 socket with peer-uid check and tripwire, the bounds and deadlines, atrium's exploit replays. Wire delta against atrium 0.43.0: the two oversize refusals say `err` (were `error`). **0.2.0** (`a67ac99`, then the pre-release review `5efc332`, 2026-11-09, tag `v0.2.0`; on crates.io since 2026-11-09 05:57 UTC; atrium's main depends on it since `58bc786`) adds issue #15's API beside the above and changes none of it: `Listener::bind_waking(addr, wake)` (an accept thread calls `wake` on each connect, so a host that sleeps on a doorbell serves a request when it arrives; `poll` stays the fallback, and the wake fires before the request's bytes land, so the first poll after a wake may find nothing); `park() -> Option<Ticket>`, `respond_parked(ticket, reply)` and `take_expired()` for a request answered on a later tick (held at most `HOLD_DEADLINE`, 60 s; at most `MAX_HELD`, 64, never evicting an earlier waiter); the client `request_held(addr, req, hold)`; the hand-over from the accept thread is bounded at `HANDOVER_CAP`, with `refused_at_door()` counting the clients turned away. fwterm's host channel (slice 4) binds with `bind_waking` so a shim's request wakes the window's loop; its ctl client (slice 3) uses `request` and `endpoint_exists`. **0.2.1** (`9848234`, 2026-11-09; on crates.io the same day): `endpoint_exists(addr) -> bool`, one system call that connects nothing (`WaitNamedPipeW` with `NMPWAIT_NOWAIT`; a stat on unix), since `request` retries a missing name for its whole deadline, which a host probing an atrium without `--allow-ctl` cannot afford (§8.7c ask 6) |
| 21 | Toasts | **Founder decision (2026-11-08): Windows notifications too, if they can be done within the rules**; fwterm's own bar toast ships regardless | Two zero-dependency routes to spike, both our own FFI over std: WinRT toasts through COM activation (`RoGetActivationFactory`, `ToastNotificationManager`), which need an AppUserModelID that the installer registers with the Start Menu shortcut (packaging, §10 M5); or the shell's notification-area balloon (`Shell_NotifyIcon`), which Windows 10 and 11 show as a toast and which needs a tray icon but no registration. Pick by the spike; fall back to the bar alone if neither is clean. **Spiked 2026-11-09 (slice 2): the balloon route is built**, `fwrender::win::Window::notify`: `Shell_NotifyIconW` with `NIF_INFO`, the window's own icon as the tray icon (added on the first notification, removed when the window closes) and as the balloon's large icon, no sound; behind `notify = windows` in the settings (default `bar`: fwterm's bar alone). Not yet seen on screen: the founder's beta check decides whether it stays or the WinRT route is tried next. The WinRT route is untried |
| 22 | Order of the agent-layer slices | **Founder decision (2026-11-08): the order in §8.7c stands**: pane identity, then attention, then fwterm as a ctl client, then fwterm's own shim; the first two start now, since they wait on nothing | Slices 3 and 4 waited on `nativelite-ipc` (row 20) and the shared verb crate (row 19); both existed by 2026-11-09, so no slice is blocked; all four slices were built that day. The beta check in a window (§10 M5 status) is unchanged and runs when the founder is at the machine |
| 23 | Direction after M5 | **Founder decision (2026-11-16): the direction in [`philosophy.md`](philosophy.md) stands**: with the §4 targets met, speed and efficiency are pursued at the photon (key-to-photon latency), in the footprint (fast-core time, memory, disk, energy, wakeups) and across the session (what the panes' programs cost), by removing work before speeding it up | The founder's correction, recorded with it: foldwave is about speed and efficiency and "the ability to push beyond", as the fold engine it is named for does; the targets are a floor. Experiments E7 to E16 are proposals, each kept or dropped by its own measurement; the decisions still open are in philosophy §8 (report or act, the default signer, a camera for E7, drawing below the display's rate, a public scorecard, a compression crate, `libwayland-client`, targets beyond §4) |
| 24 | The first Unix | **Founder decision (2026-11-16): Linux first** | It reuses the Vulkan renderer and has the strongest per-pane controls (a cgroup per pane, pressure-stall information; [`compute.md`](compute.md)). First step, **built 2026-11-16**: `resmon`'s Linux backend ([`sys/linux.rs`](../crates/resmon/src/sys/linux.rs)), which the governor and the measurement harness stand on. Processes with their parents, CPU time, memory and I/O from `/proc`; machine load and memory; which CPUs are fast or efficient (`cpu_capacity`, else the `cpu_core` and `cpu_atom` lists), written as the records `cpu::topology` already parses; thread placement (`sched_setaffinity`); volumes and their mount points (`statvfs`, `mountinfo`), a fixed volume being a writable block device on a disk that cannot be removed; a child's CPU clock named by id and start time; and `resmon::pressure`, Linux's pressure-stall information for CPU, memory and I/O, a governor input Windows has no counterpart for (§8.8). No privilege, no library beyond libc through our own `extern` block; 64-bit x86 and ARM. Checked on Linux 6.18 in a 4-CPU container: 74 unit tests (17 new) pass five runs in a row, `resmon 2` attributes the machine, and the crate still type-checks for Windows (`x86_64-pc-windows-gnu`). **Not checked:** a hybrid CPU (the container's are one kind) and a machine with real disks (`volume::fixed` listed none there). **The whole workspace was built on Linux the same day** (§8.9, "Linux: the first build and the first numbers"): every crate but `fwterm` builds and passes its tests, and `fwbench` gave the first Linux measurements. **A known gap:** `job::KillOnClose` on Linux ends its processes and their process groups when dropped, not when its holder is killed; that needs the pane's program started in a cgroup or with a parent-death signal, which belongs to the spawn in `pty-rs` ([`compute.md`](compute.md), "A job per pane"). macOS needs a Metal renderer (§8.6) and has no date |
| 25 | The Linux window | **Founder decision (2026-11-16): Wayland first, on nativelite's own implementations of the Wayland client library and of the keymap library, not the system's C ones** ("in C, which is a pain for vulnerabilities"): [`nativelite-wayland`](https://github.com/nativelite/wayland-rs) and [`nativelite-xkb`](https://github.com/nativelite/xkb-rs), std only, MIT, being published; fwrender depends on them by version and path like every org crate, on Linux only. **Wired in the same day**: `fwrender::wl` speaks Wayland and reads keymaps through them, and no system library is loaded for the window (§8.9, "The Wayland window, and fwterm on Linux"). The cost, known when it was decided: Vulkan's own Wayland surface needs the C library's `wl_display`, so a Linux window is drawn by the CPU renderer until Vulkan images are handed to the compositor as dmabufs. This replaced, hours later, the day's first ruling: ~~`libwayland-client` loaded at run time, on the footing of `vulkan-1.dll` on Windows~~ | Wayland is what the main Linux desktops now run; X11 is a later, optional backend. The first cut was built on the system library and checked (a Vulkan swapchain on the window included) before the libraries were ready; `wl/sys.rs`, its binding, was removed when they were. Open from it: a first run of the dmabuf path on a GPU (built 2026-11-18, the Vulkan export unrun); where fwterm's folder lives on Linux (`~/.local/share/foldwave` as built); ~~a title bar on GNOME~~ (built 2026-12-06, our own in the grid, §8.9) |
| 26 | Going cold before W4 | **Founder decision (2026-12-27): T4 (§8.7e) goes ahead of §8.7d's W4**, on the first E17 run: going cold was 12.3 % of all spending, while command output (17.1 %) and reruns (1.7 % at most) were under T3's and T2's lines | T4 built the same day (`cold.rs`). T2 and T3 stay unbuilt unless E17, at 30 sessions, says otherwise. T5 (blocked minutes) and W4 are next in either order; not decided |
| 27 | After W4 | **Founder decision (2026-12-27): restoring a session next** (§8.7f), ahead of Ctrl+click on `file:line`, workspace basics, and `fwterm notify` with an unread queue | R1 (layout and directories) built the same day; R2 (agents resume) and R3 (the old scrollback) are proposals |

**Experiment E2: built-in console host vs OpenConsole (part of M0).**

| Item | Detail |
| --- | --- |
| Hosts compared | Windows' built-in `conhost.exe` (10.0.26100.1 on the reference machine) and `OpenConsole.exe` from Windows Terminal 1.24, already installed there (measured 2026-09-15) |
| Measured through each | flood throughput, key echo p50/p99 during a flood, and console-host CPU and memory |
| Cost of testing OpenConsole | the standard pseudo-console call always starts the built-in host, so it needs our own launch code, inspired by Windows Terminal's `winconpty` (MIT) |
| Sharpened by M0 (2026-09-15) | the built-in host coalesces output on a ≈15.2 ms tick (§8.9, measured). The first question for OpenConsole is whether it shows the same period, since that tick, not our code, sets the p99 floor for every ConPTY pane |
| Decision rule | bundle it (optional, falling back to the built-in host) only if it is clearly better on throughput or p99 latency; otherwise don't |

**E2 result (measured 2026-09-22, quiet machine).** Windows' built-in
`conhost.exe` (10.0.26100.1) against OpenConsole from the
`Microsoft.Windows.Console.ConPTY` 1.24.260710001 package (MIT, the same
version line as the installed Windows Terminal 1.24), loaded at runtime with
`nativelite-pty`'s new `use_conpty_library` and `fwbench --conpty`. Identical
harness, workload and machine; only the console host differs.

*The first attempt was wrong, and why matters for foldwave.* OpenConsole opens
every session with a Primary Device Attributes query (`ESC [ c`) and **draws
nothing until a terminal answers it**; the built-in host never asks. The
harness did not answer, so the first run measured that stall: OpenConsole
looked *half* as fast, and each echo run had one ~680 ms key and one lost key.
`fwbench` now answers DA1 and cursor-position queries as any terminal must
(`crates/fwbench/src/terminal.rs`). **foldwave's emulator has to answer them
too**, or every OpenConsole pane starts with a stall.

| Measure | `conhost.exe` | OpenConsole | |
| --- | --- | --- | --- |
| Flood, 1 pane (32 MiB, 2 rounds) | 16.4–17.1 MiB/s | 58.3–58.8 MiB/s | **3.4×** |
| Flood, 4 panes | 64.2–66.2 | 171.3–188.9 | **2.8×** |
| Flood, 8 panes | 89.8–98.8 | 272.0–277.3 | **2.9×** |
| Flood, 16 panes | 144.0–145.3 | 433.0–443.8 | **3.0×** |
| Key echo, keys back to back (0 ms gap, n = 60) | p50 15.46 ms | p50 **0.01 ms** | no tick |
| Key echo, 25 ms gap (n = 60) | p50 0.13, p99 0.57 ms | p50 0.13, p99 0.72 ms | even |
| Key echo **during** an 8-pane flood (n = 200, 2 runs) | p99 **9.89 / 6.23 ms — over** | p99 **0.31 / 0.43 ms** | meets §4 |
| Flood throughput in that same run | 97.4–98.2 MiB/s | 288.6–289.1 MiB/s | 2.9× |
| Host CPU per MiB of output (16 × 128 MiB) | 86.8–87.0 ms | 13.3–14.4 ms | **6× less** |
| Peak working set per host | 8.3–8.7 MiB | 10.9 MiB | +2.4 MiB |

- **The ≈15.2 ms coalescing tick is conhost's, not ConPTY's.** OpenConsole
  echoes keys sent back to back in 0.01 ms at the median; conhost's p50 still
  follows 15.2 ms minus the gap. That settles the open question in §8.9: the
  tick is the built-in host's own render timer, not the Windows timer
  resolution and not `cmd`.
- **OpenConsole meets the §4 input target through ConPTY; conhost cannot.**
- **The built-in host is CPU-bound, and it is expensive.** At 16 panes the
  conhosts burned ≈13 of 16 logical cores to move 145 MiB/s. OpenConsole moved
  465–473 MiB/s on about 7. Even OpenConsole spends real CPU per byte —
  another reason agents that can run headless should (§8.1).
- **By E2's own decision rule, OpenConsole is clearly better** — on
  throughput, on p99 latency and on CPU — so the rule says bundle it, optional,
  falling back to the built-in host.
- **How to get it onto users' machines is a founder decision**, because every
  route touches the zero-dependency rule differently:
  1. *Bundle* the NuGet package's `conpty.dll` + `OpenConsole.exe` (MIT,
     ~1.2 MB): simplest, but ships Microsoft binaries in a nativelite app.
  2. *Use an installed Windows Terminal's* `OpenConsole.exe` when present,
     with our own launcher (a port of `winconpty`, MIT, needing `ntdll`
     calls): nothing redistributed, but only helps users who have Windows
     Terminal, and the launcher leans on undocumented console-driver details.
  3. *Build OpenConsole from source* (MIT) as part of the release: no opaque
     binaries, but a large C++ build in a Rust project.
  E2 answers *whether*. **Founder decision (2026-09-22): route 2, with the
  built-in host as the permanent fallback** — see §11 row 6. Microsoft's own
  `winconpty` does the same, preferring an `OpenConsole.exe` and falling back
  to `System32\conhost.exe` ([`prior-art.md`](prior-art.md)). Still to build:
  the launcher (a port of `winconpty`), finding the installed OpenConsole
  without depending on Windows Terminal's install path, and a per-pane health
  check that retries on conhost if OpenConsole fails to start. Telemetry was
  checked and is recorded in [`prior-art.md`](prior-art.md): OpenConsole has
  no networking of its own, and its telemetry-flagged events are few,
  per-session and carry no text.

**E2b: how far below native is the best console host? (measured 2026-09-22).**
Founder question: is a console host *inherently* this slow, or is there room?
Two things first:
- **ConPTY already passes VT through.** Microsoft removed the separate
  "passthrough mode" in March 2024 (microsoft/terminal #16954: it "fails to
  address other pain points (performance, out-of-sync issues after resize,
  etc.)") and in August 2024 rewrote ConPTY so that "any VT output that an
  application generates will now be given to the terminal unmodified" (#17510,
  "Goodbye VtEngine Edition", reporting ~20× faster output through ConPTY).
  OpenConsole 1.24 includes that; there is no faster switch left to turn on.
- **The emitter was flattering nobody but itself.** New `fwbench` flags make
  each flood pane replay pre-generated bytes (`--emit-cached`, so the emitter
  cannot be the bottleneck) and write them with `WriteFile` on a plain handle
  (`--emit-raw`) instead of `std`'s console path, which converts to UTF-16 and
  calls `WriteConsoleW`.

| One pane, MiB/s | generated, console API | cached, console API | cached, raw `WriteFile` |
| --- | --- | --- | --- |
| plain pipe (native) | 272.0–276.6 | 3,429.7–3,582.7 | **4,052.8–4,289.9** |
| OpenConsole 1.24 | 55.1–60.9 | 64.0–78.0 | **153.4–179.7** |
| built-in conhost | 18.0–18.3 | 19.4 | 23.1–23.4 |

| 16 panes, cached raw writes | Aggregate | Host CPU per MiB |
| --- | --- | --- |
| plain pipe (native) | **17,082–18,165 MiB/s** | — |
| OpenConsole 1.24 | 1,237–1,391 MiB/s | 9.7 ms |
| built-in conhost | 175–180 MiB/s | 83.4–83.9 ms |

- **The console API write path costs OpenConsole more than 2×** (64–78 →
  153–180 MiB/s one pane). Programs that emit raw VT through `WriteFile` are
  already much better served than ones going through `WriteConsoleW`.
- **Even so, the best console host available runs ~13× below native** at 16
  panes and ~24× below at one; conhost is ~100× below. OpenConsole still
  spends 9.7 ms of CPU per MiB on output it passes through unmodified — about
  twice what foldwave's entire parser plus screen apply costs (≈4.8 ms/MiB,
  E4).
- **So the gap is real and large.** Whether a purpose-built host that only
  forwards VT could close it depends on one unmeasured cost: the kernel console
  driver's own round trip per write. Scoping our own console host — protocol,
  API surface, effort and that risk — is the next step (E2c).

**Naming: foldwave (founder, 2026-09-15).**
- **Meaning:** in Macross, a fold wave is a faster-than-light signal sent through
  fold space. That fits a terminal carrying many agents' output at speed.
- **Why it was picked:** built from ordinary English words, so franchise risk
  is lower than a coined term; easy to say and spell.
- **Availability** (checked 2026-09-15): `foldwave` is free on crates.io (API)
  and in the nativelite GitHub org.
- **Conflicts:** the only use found in 2 web searches was a Red Dot concept for a
  foldable microwave (https://www.red-dot.org/project/foldwave-portable-microwave-with-foldable-structure-65817).
- **Still to do:** a trademark search in the software category before the first
  public release (neutral-branding guardrail in [agent-terminal-suite.md](https://github.com/nativelite/ops/blob/main/roadmap/agent-terminal-suite.md)).

How we got here:
- **Rejected for conflicts:**

  | Name | Conflict |
  | --- | --- |
  | orchestrate | IBM watsonx Orchestrate |
  | istari | Istari Digital; Contrast Security's multi-agent "istari" |
  | funnels | AI marketing funnels |
  | divergence | an agent-terminal competitor, divergence.sh |
  | tachikoma, misaka, omoikane, lorien, numenor, silmaril, veda, amonhen | existing AI-agent products |
- **Rejected on taste:** weathertop.
- **Taken on crates.io:** magi, sibyl, amadeus, bebop and others.
- **Runners-up that were clear:** iserlohn, lastorder.

## Appendix: measured this session (atrium, Windows, release)

| Change | Before | After |
| --- | --- | --- |
| Agent status refresh off the loop | idle CPU 12.3%, key echo p90 170 ms | 1.4%, 7.5 ms |
| Only the focused pane waits | 8 panes: p50 65 ms | 6.2 ms |
| Event-driven readers | p50 ~6 ms (1 pane), ~65 ms (8 panes) | 0.4–0.6 ms, harness timestamping on arrival; bare `cmd` 0.1 ms |
| Terminal that stops reading | loop frozen; size query blocked 63 s | loop runs; output queued, dropped past 256 KiB, repainted |
| agsess refresh (439 sessions) | ~135 ms | ~35 ms |

Harness: a release atrium in a pty; idle CPU from process CPU time over 10 s;
key echo is the time from writing a key to its echo arriving on a reader thread.
The 8-pane p50 before event-driven readers was measured with the older, sleeping
harness, so it overstates atrium's own cost somewhat.
