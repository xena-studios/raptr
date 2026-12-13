# Performance

The budgets from [0007](decisions/0007-stack.md#budgets-checked-before-10), measured
before 1.0. Memory is the **physical footprint** (`footprint -p <pid>`, what Activity
Monitor shows as Memory), not RSS, which counts shared system libraries too.

Measured on 2026-12-07 on a MacBook Pro (M1 Pro, 32 GB, macOS 27.0.1), with a release
build (`pnpm tauri build --bundles app`) and an empty data folder (`RAPTR_HOME`).

| Budget | Target | Measured | |
| --- | --- | --- | --- |
| Window closed, servers idle: engine + tray | ≤ 40 MB, ~0% CPU | **36 MB**, 0.0% CPU | ✓ |
| Window open, idle (app and its WebKit processes) | ≤ 150 MB, no steady CPU | **≈115 MB** (app 50, WebContent 47, GPU 12, networking 6), ~0.1% CPU | ✓ |
| Console flood, 10,000 lines/s for 3 s | stays responsive, bounded | WebKit: p95 frame **19 ms**, worst 60 ms; Chromium: p95 33 ms, worst 50 ms; tabs switch right after | ✓ |
| Cold start to an interactive window | ≤ 1 s on a recent Mac | engine answering in **0.21 s**; the app's first screen ready **≈0.18 s** after the page loads | ✓ |

## How

- **Background:** start `raptr-desktop --background` with `RAPTR_HOME` set to an empty
  folder, wait 10 s, `footprint -p` and `ps -o %cpu` a few times.
- **Window open:** ask that instance to `show_window` over the control socket, note the
  WebKit processes that appear, wait 20 s, add up their footprints.
- **Flood:** `pnpm e2e:perf` (`web/apps/app/e2e/perf.spec.ts`): the fake engine prints
  10,000 lines a second into the console tab while the test records the gaps between
  animation frames, then switches tabs. xterm.js keeps 10,000 lines of scrollback and the
  engine 2,000 per server, so nothing grows without limit. It runs in CI as its own step
  after the other flows, one browser at a time, so no other test loads the machine while
  it measures.
- **Start:** time until the control socket answers; then, on the production build of the
  web app (`vite preview`), time from navigation until the overview is on screen (five
  runs: 209, 181, 177, 182, 179 ms).

## Sizes

| | |
| --- | --- |
| `Raptr.app` (macOS arm64, with the `raptr` sidecar) | 42 MB |
| `raptr-desktop` | 25 MB |
| `raptr` (the CLI and sidecar) | 17 MB |
| The web app's first chunk | 656 KB (212 KB gzipped); the console, the file manager, Monaco (its own 4 MB chunk with its workers) and each tab load when opened |

## Still to measure

Windows (WebView2) and Linux (WebKitGTK) on real machines: WebView2 gets its own number,
as the budget says. These are on the [owner's checklist](ROADMAP.md#the-owners-checklist-before-shipping).
