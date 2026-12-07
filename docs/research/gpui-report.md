# Phase 0c spike: a minimal GPUI app, like for like with the NSH spike

Date: 2026-12-07. Branch `spike/gpui`. Context: [ADR 0003](../decisions/0003-ui-toolkit.md),
[the NSH spike report](nsh-report.md).

The NSH report compared the NSH spike with the **full** GPUI app, which also runs the
control socket, update checks, notifications and every other screen. This spike rebuilds
exactly the NSH spike's feature set on GPUI Kit, so the comparison is between toolkits, not
between a spike and a product. **A combined measurement of all spikes (NSH, Slint, this
one) in one session will follow;** the numbers below come from one session with this spike
and the full GPUI app side by side, and are compared with the NSH report's numbers from an
earlier session.

**Headline:** the minimal GPUI app uses about 15 MB less physical footprint at idle than
the full app (57 MB vs 72 MB), but that is still about twice NSH's 27–32 MB. And the
console flood costs GPUI **26–40% CPU while its window is visible**, not the 2–4% in the
NSH report. GPUI drops to 2–6% only when the window is fully covered, hidden or minimised,
because macOS stops drawing occluded windows. The NSH report's GPUI flood numbers were
very likely taken with the window covered (that report notes that window focus at launch
was unreliable, and its script didn't check occlusion during sampling). GPUI still uses
far less CPU than NSH (69–143%) at the same load, but the gap is about 2–4×, not 20–40×.
The combined run should check window visibility during every flood sample (this spike's
script now does).

## What was built (`crates/app-gpui-spike`, binary `raptr-gpui`)

About 1,400 lines of Rust including tests, on `raptor-desktop-core` directly, with
`gpui-kit =0.12.0` (GPUI `gpui-pre` 0.3.15), `tray-icon =0.26.1` and `resvg =0.49.0`, the
same pins as `crates/app`. `crates/core` and `crates/app` are unchanged (the workspace
only gains the member).

- **Sidebar:** servers from `Core::servers()` with a state dot and label, updated from
  `StateChanged` and `ServersChanged`.
- **Server page:** a `// SERVER` kicker, the name, a CPU **sparkline** (`canvas` +
  `PathBuilder` stroke, last 60 `Event::Stats` samples), a `[ STATE ]` chip, and START and
  STOP buttons (GPUI Kit `Button`, mono labels). CONSOLE and FILES tabs; each server's
  console and file list are entities kept for the app's life, so each keeps its scroll.
  A `N kept · M received` counter and **COPY**.
- **Live console:** `Event::Console` lines go into a per-server ring buffer entity (10,000
  to 11,000 lines, trimmed 1,000 at a time as in the NSH spike). Events are pumped in
  batches with a 16 ms rest (`RAPTOR_NSH_FRAME_MS`), so at most ~60 UI updates a second;
  each batch notifies the console entity once. A virtualised `uniform_list` in JetBrains
  Mono follows the newest line while it is within 32 px of the end and stays put when
  scrolled up. Stderr is pink (#FB718C), Raptr's own lines Signal Red (#F05653) with a
  `[Raptor]` prefix. COPY (also Server ▸ Copy Console, ⇧⌘C) copies the last 10,000 lines.
  Text isn't selectable with the mouse (GPUI `div` text never is; NSH's was).
- **Flood:** `--flood` adds the Flood server (this binary with `--flood-child`, ~2,000
  lines/s, every 50th on stderr; code copied from the NSH spike) and starts it.
  `--prepare-flood` only writes it. The lines go through the real path: process →
  supervisor → `Event::Console` → UI.
- **File list:** `--many-files` makes a temp folder of 5,004 entries (as NSH's); without
  it, the server's own folder. Read on a background thread, folders first, shown in a
  virtualised `uniform_list` with click to select and a right-click **context menu**
  (GPUI Kit `PopupMenu`: Reveal in Finder, Copy Path, a disabled Delete). GPUI has no
  native context menu, so it is drawn, unlike NSH's NSMenu.
- **Look:** `assets/themes/raptor.json` ("Raptor Console" dark / "Raptor Daylight" light,
  following the system, as the NSH spike), console ink #0A0C11, Hanken Grotesk for the UI
  and JetBrains Mono for the console, compiled in.
- **Shell:** an application menu (Raptr ▸ Hide ⌘H, Quit ⌘Q; Server ▸ Start ⌘R, Stop ⌘.,
  Copy Console ⇧⌘C; Window ▸ Minimize ⌘M) and a **tray icon** with the tray-icon crate as
  in the full app (Raptr's mark via resvg, as a template image; Start Selected, Stop
  Selected, Quit). Unlike the full app, menu clicks arrive through tray-icon's event
  handler on a channel, so nothing polls at idle (the full app checks every 150 ms).
- **Not included (on purpose):** the control socket, single-instance check, logging to
  files, update check, notifications, settings, every other page. Closing the window quits.
- **Flags:** the NSH spike's (`--flood`, `--many-files`, `--prepare-flood`,
  `--flood-child`, `RAPTOR_NSH_FRAME_MS`; `--console=…` is accepted and ignored, since
  NSH's `Terminal` element has no GPUI counterpart), plus two for measuring without
  touching the window: `--hide-after=SECS` (as ⌘H) and `--minimize-after=SECS`.
  Startup milestones are logged as `[raptr-gpui] … at <epoch ms> (+ms)`.
- **Tests:** unit tests for the console buffer (cap, trim, COPY of 10,000 lines, stderr,
  Raptor prefix) and the file list order. Unlike the NSH spike, there is no headless UI
  test: GPUI's test platform needs `test-support`, which isn't worth it for a spike.

## Measurements

MacBook Pro, Apple M1 Pro (10 cores, 32 GB), macOS 27.0.1, the same machine as the NSH
report. Release builds (workspace profile: thin LTO, stripped). Each run had its own fresh
`RAPTOR_DESKTOP_HOME` under `/private/tmp/claude-501/raptr-spike/runs/`, with the Flood
server as the only server. Procedure and script: `crates/app-gpui-spike/measure/`, the NSH
spike's script adapted (see below). Startup is launch → first on-screen window (window
metadata via `CGWindowList`); memory from `ps` (RSS) and `footprint` (Activity Monitor's
figure); CPU from the change in `ps` CPU time, sampled every second for 20 s after a 5 s
warm-up. Nothing was clicked and the screen was never captured. The machine was in use
during the runs (another spike was being measured, and windows were moving), so every
flood run records how much of the window was covered before and after sampling.

| | **raptr-gpui (this spike)** | GPUI app, same session | NSH spike (NSH report) | GPUI app (NSH report) |
|---|---|---|---|---|
| Binary size (stripped) | **25.6 MB** | 35.8 MB | 25.8 MB | 35.8 MB |
| Startup to first window, warm: launched directly | 297–305 ms | 294–476 ms | 239–342 ms | 253–275 ms |
| Startup, warm: via LaunchServices | 341–484 ms | 339–397 ms | 303–337 ms | 399–471 ms |
| Startup, first run after build (direct) | 1013 ms | 1002 ms | 271 ms | 971 ms |
| Idle RSS | 103–111 MB | 112–116 MB | 109–119 MB | 113–125 MB |
| **Idle footprint** | **57–58 MB** | 72–73 MB | 27–32 MB | 72–83 MB |
| Idle CPU | 0.0–0.8% | 0.1–0.7% | 0.0% (0.7–1.3% first run) | 0.1–0.5% |
| **Flood CPU, window visible** | **26–39%** (run means 29–37%) | 23–42% (run means 29–37%) | 126–143%; 69% after the trim fix | not measured visible (see below) |
| Flood CPU, window fully covered | 2–5% | 2–6% | same as visible | 2.3–3.8% (as reported) |
| Flood CPU, app hidden (⌘H) | 2–6% (means 3.1–3.6%)¹ | n/a | n/a | n/a |
| Flood CPU, window minimised | 2–6% (means 3.0–3.6%) | n/a | n/a | n/a |
| Flood RSS | 104–121 MB | 118–123 MB | 140–185 MB | 115–119 MB |
| Flood footprint | 47–82 MB | 74–103 MB | 76–114 MB | 74–75 MB |

¹ One more hidden run read 13–29% for four seconds (mean 7.4%); the window was probably
shown again from outside the script. It is left out of the range.

Notes:

- **Visible vs covered is the whole story for GPUI's flood CPU.** Per-second samples jump
  from ~30–38% to 2–5% the moment another window fully covers it, and back. With the
  window fully covered, hidden or minimised, GPUI still takes every line into the buffer
  but draws nothing. The NSH report's 2.3–3.8% for the GPUI app matches the covered
  numbers here exactly, so it was almost certainly measured covered; this report
  measured the same full app visible at 23–42%. NSH, by the report, used the same CPU
  covered as visible.
- **The minimal app costs the same as the full app while streaming.** Both 29–37% visible.
  The console is the cost; the full app's extra services aren't.
- **`RAPTOR_NSH_FRAME_MS=50`** (20 UI updates a second) did not visibly help: the few
  seconds where the window was uncovered read 31–35%. Every other 50 ms sample was taken
  while the window was covered (1–5%), so this is not a clean measurement; the combined
  run should repeat it.
- **Idle footprint:** dropping the full app's services saves ~15 MB (72 → 57 MB), but
  GPUI's floor is still about twice NSH's. Most of it is GPUI's own (Metal, glyph atlas,
  font system), not Raptr's.
- **Startup:** the same as the full app; GPUI's start is in the window and renderer, not
  the services. The first launch after a build is ~1 s for both (Gatekeeper's first scan
  of a new binary); NSH's 271 ms first-run figure probably ran after a scan.
- **Interference:** the other spike's measurement script ran at the same time and kills
  every `--flood-child` process by name. This spike's script now kills only its own
  Flood process and repeats a run if the Flood process died while sampling; runs from
  before that fix with a dead Flood process are left out of the table.

## The measurement script (`crates/app-gpui-spike/measure/`)

`measure.py`, `winwait.swift` and `occl.swift` come from `crates/app-nsh/measure` on
`spike/nsh`; `make-bundles.sh` is new (the NSH report built its bundles by hand). Changes,
so the identical procedure covers all three apps:

- Apps by name: `spike` (raptr-gpui), `gpui` (the full app, started on Flood with
  `raptor-desktop-cli start flood` as before) and `nsh` (`NSH_BIN=…/raptor-nsh
  ./make-bundles.sh`). `raptr-gpui --prepare-flood` writes the Flood server.
- Startup is measured on its own both ways: binary launched directly, and via
  LaunchServices (`open -n`), three times each.
- Every flood run records CPU per second as well as over the window, and the window's
  covered fraction before and after sampling (`occl`, window metadata only).
- Extra runs for raptr-gpui: `spike-50ms`, `spike-hidden` (`--hide-after=3`), `spike-min`
  (`--minimize-after=3`).
- Only its own Flood process is killed; a run whose Flood process died is repeated.
- `MEASURE_ONLY=flood` skips the startup and idle runs.

Raw results of this session: `/private/tmp/claude-501/raptr-spike/` (`results-run1.json`
for startup and idle, `runs/results-flood.json` for the last flood pass).

## What this means for ADR 0003

- The NSH gate still fails on the console, but by less than reported: NSH's best
  (69%, visible) is about twice GPUI's visible 29–37%, not 20 times. NSH's ~2× smaller
  idle footprint holds against the minimal GPUI app too (27–32 vs 57–58 MB).
- GPUI's ~30% CPU for a visible 2,000-lines/s console is worth working on before release 1:
  profile it (`sample` while visible), try caching the page around the console so only the
  list re-renders, and coalesce to a slower refresh.
- For the menu-bar case (window closed or hidden), GPUI streams at 2–6%, which is what
  matters for an app that runs all day.

## Running it by eye

```sh
cargo build --release -p raptor-desktop-gpui-spike
export RAPTOR_DESKTOP_HOME=$(mktemp -d)                    # never your real servers
target/release/raptr-gpui --flood --many-files             # console at ~2,000 lines/s, 5,004 files
RAPTOR_NSH_FRAME_MS=50 target/release/raptr-gpui --flood   # refresh 20×/s instead of 60
target/release/raptr-gpui                                  # no flood: the server's own folder
```
