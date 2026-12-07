# Phase 0 spike: NSH (Rust API) for Raptor's UI

Date: 2026-12-07. Branch `spike/nsh`. Gate: [ADR 0003](../decisions/0003-ui-toolkit.md),
[ROADMAP Phase 0](../ROADMAP.md).

**Recommendation: fail the gate. Keep the GPUI app (`crates/app`) for release 1, and look at
NSH again for release 2's web and phone clients.** NSH has nearly every piece Raptor needs,
and an idle window uses much less memory. But the live console, the screen the spike exists
to test, used 20 to 40 times the CPU of the GPUI app at the same load. A pre-1.0 framework
that is seven weeks old is also a risk. Details below.

## What NSH is (researched for this spike)

- **Native Shell** by Longbridge, Apache-2.0, <https://nsh.dev>,
  <https://github.com/longbridge/nsh>. **Pinned: `=0.8.1`** (2026-12-04) for `nsh-core`,
  `nsh-base` and `nsh-platform-{macos,linux,windows}`. First release 0.1.0 on 2026-10-17,
  14 releases since, about two a week.
- **The Rust API is first class.** A whole app in Rust ships with no JavaScript VM (the
  spike turns off the default `js` feature, so there's no QuickJS in the binary). It has
  the same elements as TSX: `view`, `text`, `virtual_list`, `canvas`, and `nsh-base`'s
  controls. Its repo has a Rust gallery and a Rust tasks app. TSX gets hot reload; Rust
  rebuilds and restarts.
- **Model:** like Solid. A `#[component]` body runs once; closures given to setters are
  bindings that run again when the signals they read change. There's no re-render or
  diffing. `each`, `when` and `dynamic` handle structure that changes; lists use
  `virtual_list(count, |at| row)`. Styles are typed methods on Taffy flexbox (Tailwind
  scale), with native hover, active and focus states.
- **Rendering:** native views on each OS. AppKit, Core Animation and CoreText on macOS;
  Win32, Direct2D and DirectWrite on Windows; GTK 4.14+ and Pango on Linux. Also HTML on
  the web, UIKit and Android views on phones, a terminal grid, and a GPUI backend that can
  embed NSH in a GPUI app.
- **Async:** the engine has its own thread and executor. `spawn` (engine thread, writes
  signals), `blocking` and `background` (tokio), timers, and `run_on_main_thread`.
  `Core`'s `async_channel` receiver works directly inside `spawn`. There's no glue code,
  but there are two tokio runtimes, the core's and NSH's.
- **Packaging:** `nsh package --target macos|windows|linux|web|ios|android` for nsh.json
  apps. A plain Cargo binary built on `run_app` can still be packaged with
  `cargo-packager` as today (not tried). Assets: `asset!` and `registry.assets` work under
  the `nsh` CLI. A release binary run by Cargo has to be given an asset folder, so the
  spike compiles its fonts in with `include_bytes!` and calls `register_font`.

## What was built (`crates/app-nsh`, binary `raptor-nsh`)

About 1,350 lines including the test, on `raptor-desktop-core` directly. `crates/core` and `crates/app` are
unchanged.

- **Sidebar:** servers from `Core::servers()` with a state dot and label, updated from
  `StateChanged` and `ServersChanged`.
- **Server page:** a `// SERVER` kicker, the name, a CPU **sparkline** (`canvas` + `Painter`
  from `Event::Stats`), a `[ STATE ]` chip, and START and STOP buttons. Tabs (`nsh_base::tabs`)
  switch between CONSOLE and FILES; both stay mounted, so each keeps its scroll position.
- **Live console:** `Event::Console` lines go into a per-server ring buffer outside the
  reactive graph, with one revision signal bumped at most about 60 times a second. A native
  `virtual_list` follows the newest line while it's at the end (`follow_end`) and stays put
  when you scroll up. Stderr lines are coloured pink and Raptor's own lines Signal Red, in
  JetBrains Mono. Text is selectable (`selectable` on the container and `select_text` on
  each line), and **COPY** (also Server ▸ Copy Console, ⇧⌘C) copies the last 10,000 lines.
  `--console=terminal` swaps in NSH's `Terminal` element for comparison.
- **Flood:** `--flood` adds a "Flood" server whose process (`raptor-nsh --flood-child`)
  prints about 2,000 lines a second, every 50th on stderr, and starts it. The lines go
  through the real path: process → supervisor → `Event::Console` → UI. `--prepare-flood`
  writes the same server for the GPUI app.
- **File list:** `--many-files` creates a temp folder of 5,004 entries; without it, the
  list shows the server's own folder. It's a native `virtual_list`, read off the engine
  thread, with a click to select. Right-click opens a native context menu: Reveal in Finder,
  Copy Path, and a disabled Delete.
- **Look:** a shadcn-style token theme taken from `assets/themes/raptor.json`, with ink and
  Signal Red #F05653 in dark mode and Daylight in light mode, plus Raptor-only tokens
  (`ok`, `warn`, `danger`, console ink). Hanken Grotesk for the UI and JetBrains Mono for
  the console.
- **Shell:** an application menu (Server ▸ Start ⌘R, Stop ⌘., Copy Console) and a tray icon
  with a menu. Startup milestones are logged as `[raptor-nsh] … at <epoch ms>`.
- **A headless test** (`cargo test -p raptor-desktop-nsh`, 5 s). It runs the real UI on
  NSH's headless engine and covers: starting a server through the core; 12,000 streamed
  lines kept to the cap; stderr arriving; COPY putting 10,000 lines on the clipboard;
  5,000 files listed; selection; scrolling the virtual list; right-click; and STOP.
  Clippy runs at `-D warnings` with no lint exemptions.

## Measurements

MacBook Pro, Apple M1 Pro (10 cores, 32 GB), macOS 27.0.1. Both apps were release builds
(workspace profile: thin LTO, stripped). Each run had its own fresh
`RAPTOR_DESKTOP_HOME` under `/private/tmp/claude-501/`, with the Flood server as the only
server, so both apps open on its Console tab. Nothing was clicked and the screen was never
captured. The time a window appeared comes from window metadata (`CGWindowList`), memory
from `ps` (RSS) and `footprint` (physical footprint, what Activity Monitor shows), and CPU%
from the change in `ps` CPU time over the window. Flood numbers are 20 samples, one a
second, taken after a 5 s warm-up. Script: `crates/app-nsh/measure/`.

| | NSH spike | GPUI app |
|---|---|---|
| Binary size (stripped) | **25.8 MB** | 35.8 MB |
| Startup to first window, warm (launched directly / via LaunchServices) | 239–342 ms / 303–337 ms | 253–275 ms / 399–471 ms |
| Startup, first run after build | 271 / 607 ms | 971 / 1021 ms |
| Idle RSS | 109–119 MB | 113–125 MB |
| **Idle footprint** | **27–32 MB** | 72–83 MB |
| Idle CPU | 0.0% (0.7–1.3% in the first run) | 0.1–0.5% |
| **Flood (~2,000 lines/s): CPU** | **126–143%** (UI refresh every 16 ms); **69%** after a fix (below); 58–62% at a 50 ms refresh | **2.3–3.8%** |
| Flood: RSS | 140–185 MB | 115–119 MB |
| Flood: footprint | 76–114 MB | 74–75 MB |
| Flood with NSH's `Terminal` element instead of the list | 126% CPU, 209–229 MB RSS | n/a |

Notes:

- **The GPUI app does more.** It also runs the control socket, the tray, update checks and
  every other screen. Its idle numbers therefore flatter NSH a little, not the other way
  round.
- **Inside NSH,** `main` → first layout takes 170–180 ms, and engine startup about 2 ms.
- **Profiling the flood** (`sample`) puts NSH's time in CoreText shaping and CoreGraphics
  glyph rasterisation on the main thread: each changed row's text is laid out and drawn
  into a bitmap on the CPU. GPUI draws from a glyph atlas on the GPU.
- **The fix in the table:** first the buffer dropped one line per new line, so every row's
  index moved and every visible cell drew again each frame. Dropping 1,000 lines at a time
  (the buffer holds 10,000 to 11,000) halved NSH's CPU, but it is still about 20 times
  GPUI's.
- **NSH keeps working when hidden.** It used the same CPU with its window fully covered by
  another app as when it was in front.
- **Launch focus:** neither `current_window().focus()` nor a LaunchServices launch reliably
  brought the NSH window in front of the app being used. That looks like macOS's
  cooperative activation; check it in a signed build.

## Capability checklist (ROADMAP Phase 1)

✅ works · ⚠️ workaround · ❌ missing. "Built" means the spike uses it; the rest is from
NSH 0.8.1's docs and source.

| Need | | Notes |
|---|---|---|
| Live console (thousands of lines, follow, colours, copy) | ⚠️ | Built and correct, but costs 58–143% CPU at 2,000 lines/s against GPUI's ~3%. A workaround would cap the refresh rate, or draw the console with `canvas`, a native component or an emulator via `TerminalEmulatorFactory`. All unproven. |
| Large virtualised lists (5,000 files) | ✅ | Built. Native recycling list with selection and keys. Not judged by eye. |
| Context menus | ✅ | Built: `popup_menu`, the system's NSMenu, Win32 or GTK menu. |
| Application menu | ⚠️ | Built: `set_application_menu` with shortcuts and roles, adding the standard menus. **Linux: not shown in 0.8 (window model v2)**, so draw a `⋯` menu and bind its keys with `keymap`. |
| Tray / menu bar | ✅ | Built: `set_tray` with icon, tooltip, title text and menu. Notification area on Windows, StatusNotifierItem on Linux (GNOME needs the AppIndicator extension). Better than GPUI, which has no Linux tray. |
| Notifications | ⚠️ | `show_notification` and badges on macOS, Windows and Linux. macOS needs a signed app bundle; the GPUI app has the same limit. Not built. |
| Dialogs | ✅ | `alert_dialog` (native buttons), `dialog`, `sheet`, and dialog or panel windows. |
| File pickers | ✅ | `pick_paths`, `pick_save_path`, `open_path`, `reveal_path` (built), `move_to_trash`. |
| Drag-and-drop upload | ✅ | `on_file_drop` / `on_file_drag_enter` on any view (AppKit, Win32, GTK), with file URLs and the drop position. Not built. |
| Keyboard shortcuts | ✅ | Menu shortcuts (built), `on_key` / keymap with `mod` as ⌘ or Ctrl, and global shortcuts. |
| Tabs | ✅ | Built: `tabs` and `tab` with keyboard roving; the app draws them. |
| Text inputs and forms | ✅ | `input`, `number_input`, `otp_input`, `date_picker`, … all controlled. The app styles every part; NSH controls have no look of their own. |
| Dropdowns | ✅ | `select` and `combobox`. The app draws the popup, so it isn't an NSPopUpButton. |
| Toggles | ✅ | `switch` and `checkbox`; track, thumb and indicator have to be styled. |
| Images and icons from files | ⚠️ | `image` and `svg` from assets or URLs. A release binary needs an asset folder or the `nsh` packager; the spike compiles its fonts in. Not yet tried for icons. |
| Sparklines / custom drawing | ✅ | Built: `canvas` + `Painter` (Canvas 2D ops). `nsh-base`'s `plot` handles real charts. |
| Theming, dark mode, fonts | ✅ | Built: token theme with light and dark, custom tokens, and `register_font`. Buttons, menus and inputs that the app doesn't draw follow the OS. |
| Window management | ✅ | Window kinds and attributes, saved placement, quit modes (stay in the menu bar), single instance, launch at login. |
| Accessibility | ✅ | Native views reach VoiceOver, UIA and AT-SPI with roles and labels, a clear gain over GPUI. Not tested with a screen reader. |
| Engine integration | ✅ | Built: `Core` and its event channel used directly, with no protocol layer. |
| Windows | ⚠️ | Win32 with Direct2D and DirectWrite, Windows 10 1809+. Not built or tested here. |
| Linux | ⚠️ | GTK **4.14+**, so Ubuntu 24.04 or newer; Debian 12's GTK 4.8 is too old. No application menu, and no window aspect ratio. CI would need GTK 4 dev packages. Not built or tested here. |

Summary: **14 ✅, 7 ⚠️, 0 ❌.** No piece is missing. The one that matters, console
performance, is a ⚠️ without a proven workaround.

## Risks

1. **Console CPU.** CPU text rendering per row loses badly to GPUI's GPU atlas at Raptor's
   worst case (a chatty modded server). On a laptop that drains the battery, the opposite
   of the "much lighter" the gate asks for.
2. **Maturity.** Seven weeks old, about two releases a week, and 0.x. Expect API churn;
   pinning with `=` only postpones it. The docs are extensive but describe `main`, and
   sometimes newer APIs than the release.
3. **No look of its own.** Every control (button, switch, select popup, tabs) has to be
   styled. That is a `ui/` layer to write and keep up across three OSes.
4. **Linux:** GTK 4.14+ and no application menu.
5. **Assets in plain Cargo builds** need a folder or the `nsh` packager.
6. **Not tried here:** smoothness by eye, notifications in a signed bundle, and running on
   Windows or Linux. `scripts/check-cross.sh` passes clippy on `crates/app-nsh` for
   Windows. For Linux it now leaves the crate out, because GTK's `-sys` crates need the
   target's pkg-config files. Linux CI (`.github/workflows/ci.yml`) would need
   `libgtk-4-dev` or `--exclude raptor-desktop-nsh`; it isn't changed on this branch.

## Web and phones (release 2)

This is NSH's real advantage: one UI code base for desktop, web (HTML) and iOS/Android.
But the spike's UI calls `Core` in-process, and that can't run in a browser or on a phone.
Those clients would need the UI written against a store fed by the control protocol over
Raptor Link ([ADR 0001](../decisions/0001-control-protocol.md)). NSH supports that: `fetch`
and WebSocket work on the web, but `blocking` and `background` do not. Two ways to keep the
option open without moving release 1:

- **Embed NSH in the GPUI app.** NSH has a GPUI backend that embeds in GPUI and GPUI Kit
  apps, so release-2 screens could be written once in NSH, shown inside the GPUI desktop
  app, and served on the web and phones.
- **Retest NSH at 1.0** once it settles, starting with a console drawn some other way.

## Gate verdict

ADR 0003 asks for **smooth, much lighter, and every piece present or easy to work around.**

- **Every piece present:** yes, with workarounds.
- **Much lighter:** at idle, yes; physical footprint is less than half (27–32 MB against
  72–83 MB). While streaming, no; 20 to 40 times the CPU, and RSS 25–60% higher.
- **Smooth:** for the owner to judge by eye. The CPU cost alone fails the "lighter" half.

**Fail. Keep the GPUI app for release 1** and take the idle-memory finding to it: GPUI's
72 MB footprint is worth profiling. Revisit NSH for the web and phone clients.

## Running the spike

```sh
cargo build --release -p raptor-desktop-nsh
export RAPTOR_DESKTOP_HOME=$(mktemp -d)                       # never your real servers
target/release/raptor-nsh --flood --many-files                # list console at ~2,000 lines/s
target/release/raptor-nsh --flood --console=terminal          # the Terminal-element console
RAPTOR_NSH_FRAME_MS=50 target/release/raptor-nsh --flood      # refresh 20×/s instead of 60
# The GPUI app on the same load:
target/release/raptor-nsh --prepare-flood && cargo run --release -p raptor-desktop
# then press START on Flood, or: cargo run --release -p raptor-desktop-cli -- start flood
```
