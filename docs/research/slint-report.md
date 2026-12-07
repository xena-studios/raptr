# Phase 0b spike: Slint (Rust API) for Raptr's UI

Date: 2026-12-07. Branch `spike/slint`. Gate: [ADR 0003](../decisions/0003-ui-toolkit.md)
(Slint is the named fallback), repeating the [NSH spike](nsh-report.md) so the numbers compare.

**Recommendation: stay on GPUI for release 1. Slint isn't worth a rewrite now, but it's
the best fallback if GPUI's accessibility or Linux gaps become blockers.** Slint has nearly
every piece Raptr needs, and streams the console with about 40% less CPU than the GPUI app
(19–21% against 34–36% at 2,000 lines/s, window in front). But it isn't lighter where
the gate asks: with its default renderer an idle window has a *larger* memory footprint
(119 MB against 72 MB) and starts slower (about 725 ms against 350 ms). Switching to the
Skia renderer fixes startup and brings memory level with GPUI, but then the console costs
29% CPU and the binary grows by 7 MB. A full rewrite of every Phase 1 screen in a second
language (`.slint`) would buy accessibility, a Linux tray and a stable 1.x toolkit, not a
lighter app.

## What Slint is (researched for this spike)

- **Slint** by SixtyFPS GmbH, <https://slint.dev>. **Pinned: `slint = "=1.19.1"`**
  (2026-11-24), `slint-build = "=1.19.1"`. Stable 1.x since 2023, minor releases every
  2–3 months (1.15 Feb, 1.16 Apr, 1.17 Jun, 1.18 Sep, 1.19 Nov 2026). MSRV 1.95; this repo
  pins 1.100.
- **Model:** the UI is written in the `.slint` language (declarative, reactive properties
  and bindings), compiled to Rust by `build.rs` (`slint-build`). Rust sets properties,
  supplies models and handles callbacks. There's no hot reload of the Rust app, but the
  VS Code extension and `slint-viewer` give a live preview of `.slint` files.
- **Models from Rust:** any type implementing `slint::Model` (row count, row data, a
  `ModelNotify` for added and removed rows). The spike's console ring buffer is itself the
  model, so the `ListView` reads rows straight from it and hears only "1,000 rows removed
  at the top, 33 added at the bottom".
- **`ListView` virtualisation:** a `for` directly inside a `ListView` creates only the
  visible rows (row heights estimated from the first rows). `ensure-row-visible()` (new in
  1.19) scrolls to a row; the `scrolled` callback says the user moved.
- **Threading:** Slint's event loop runs on the main thread. Other threads hand it work
  with `slint::invoke_from_event_loop` and reach components through `Weak` handles. There's
  no async runtime to share, so the core keeps its own tokio runtime and a plain thread
  pumps its `async_channel` (`recv_blocking`). That means one tokio runtime, unlike NSH's two.
- **Renderers** (winit backend on desktop): **FemtoVG on OpenGL is the default on every
  OS** (on macOS, OpenGL runs on Apple's Metal-backed GL layer). Skia is opt-in
  (`renderer-skia`, which downloads prebuilt Skia at build time). Once compiled in, it
  becomes the default and draws with Metal on macOS, Direct3D on Windows, and OpenGL or
  Vulkan on Linux. Also available: FemtoVG on WGPU, a CPU software renderer with partial
  repaint, and an experimental Vello. `SLINT_BACKEND=winit-software`/`winit-skia` picks one
  at run time.
- **Text:** parley + harfrust shaping and fontique font discovery (in the background since
  1.19), swash rasterisation. FemtoVG and Skia draw glyphs from a GPU glyph atlas. The
  profile (below) shows text re-shaped at draw time for rows that change.
- **Menus:** `MenuBar` uses the native menu bar on macOS and Windows (muda), with shortcuts
  shown, and is drawn by Slint inside the window on Linux. `ContextMenuArea` is a native
  `NSMenu` on macOS (since 1.16) and a Slint popup elsewhere. **Tray:** a built-in
  `SystemTrayIcon` (since 1.17, a default feature): the macOS menu bar, the Windows
  notification area, and StatusNotifierItem via ksni on Linux. No `tray-icon` crate is needed.
- **Not in Slint:** notifications, native file pickers and native message boxes. Use
  `rfd` and a notification crate, as the GPUI app does. `DropArea` takes files from other apps only on the
  Qt backend; on winit, `WinitWindowAccessor::on_winit_window_event` (feature
  `unstable-winit-030`) sees `DroppedFile`/`HoveredFile`. There's no public clipboard API
  in Rust, so the spike uses `arboard`.
- **Keyboard:** `KeyBinding` elements with `@keys(Control + R)` (Control is ⌘ on macOS)
  inside a `FocusScope`, plus `shortcut` on menu items.
- **Accessibility:** AccessKit (a default feature): NSAccessibility, UI Automation and AT-SPI.
  Standard widgets carry roles; custom components set `accessible-role`/`-label`/
  `-item-selected` and an `accessible-action-default`, as the spike does. The spike's test
  drives the UI through those actions.
- **Testing:** `i-slint-backend-testing` runs the real UI with no window and a real event
  loop, and finds elements by accessible label.
- **Packaging:** a plain Cargo binary. Fonts, images and SVGs imported in `.slint` are compiled into it
  (`EmbedResourcesKind::EmbedFiles`), so there's no asset folder. `cargo-packager` works as today (not tried).
- **Web and phones:** WebAssembly (a canvas), Android and iOS (iOS since 1.19). As with NSH,
  in-process `Core` can't run there; those clients would talk to Link.

## What was built (`crates/app-slint`, binary `raptr-slint`)

About 1,570 lines (Rust 1,071 including the test and `build.rs`, `.slint` 498) on `raptor-desktop-core`
directly. `crates/core` and `crates/app` are unchanged.

- **Sidebar:** servers from `Core::servers()` with a state dot and label, updated from
  `StateChanged` and `ServersChanged`.
- **Server page:** a `// SERVER` kicker, the name, a CPU **sparkline** (a `Path` whose SVG
  commands Rust builds from `Event::Stats`), a `[ STATE ]` chip, START and STOP. CONSOLE
  and FILES tabs; both stay alive (hidden with `visible`), so each keeps its scroll position.
- **Live console:** `Event::Console` lines go into a per-server ring buffer (10,000 kept,
  trimmed 1,000 at a time like the NSH spike) that is the `ListView`'s model. A pump thread
  hands batches to the event loop at most every 16 ms (`RAPTR_SLINT_FRAME_MS`). It follows the newest
  line unless the user scrolled up (the `scrolled` callback). Stderr is pink and Raptr's own lines are Signal Red,
  in JetBrains Mono. **COPY** (also Server ▸ Copy Console, ⇧⌘C) copies the last 10,000
  lines. Plain `Text` rows can't be selected, so `--console=selectable` makes each row a
  read-only `TextInput`, which allows selection and ⌘C *within one line* only.
- **Flood**, **`--many-files`** (5,004 entries) and **`--prepare-flood`**, the same as the NSH
  spike's. The file list is a virtualised `ListView` read off the UI thread, with click to select and
  a right-click `ContextMenuArea` (native NSMenu on macOS): Reveal in Finder, Copy Path,
  and a disabled Delete.
- **Look:** a `Theme` global with the NSH spike's tokens: ink and Signal Red #F05653 in
  dark mode, Daylight in light mode (following `Palette.color-scheme`). Hanken Grotesk and
  JetBrains Mono are imported in `.slint` and compiled in.
- **Shell:** `MenuBar` (Server ▸ Start ⌘R, Stop ⌘K, Copy Console ⇧⌘C) and a
  `SystemTrayIcon` with a menu (Start, Stop, Quit). Startup milestones are logged as
  `[raptr-slint] … at <epoch ms>`. `RAPTR_SLINT_TRACE=1` logs the console's counters every
  5 s (used to check that each measured run kept streaming).
- **A headless test** (`cargo test -p raptr-slint`, about 1 s) on Slint's testing backend
  with a real event loop. It starts a server through the core by pressing START (an
  accessibility action), streams 12,000 lines kept to the cap, sees the stderr line
  coloured and follow-newest still on, opens FILES, lists 5,000 entries, selects
  `file_00003.txt` by its accessible label, presses STOP, and checks COPY's text. Clippy passes
  at `-D warnings`. The only lint exemption is on the generated code (`mod ui`), which contains `todo!`.
- Feature `skia` adds the Skia renderer, and `femtovg-wgpu` adds FemtoVG on WGPU.

## Measurements

MacBook Pro, Apple M1 Pro (10 cores, 32 GB), macOS 27.0.1, all in one session. Every app is
a release build (thin LTO, stripped), launched through LaunchServices from a minimal
ad-hoc-signed bundle, with a fresh `RAPTOR_DESKTOP_HOME` under `/private/tmp/claude-501/`
whose only server is Flood. Nothing was clicked and the screen was never captured. Window
appearance and coverage come from window metadata (`CGWindowList`), memory from `ps` (RSS)
and `footprint` (Activity Monitor's figure), and CPU from the change in `ps` CPU time. Idle:
3 runs, 10 s after launch, sampled for 10 s. Flood: 2 runs, sampled every second for 20 s
after a 5 s warm-up **with the window in front and uncovered** (coverage checked every 5 s;
covered runs would have been repeated, and none were), then 20 s **hidden** (⌘H via
`NSRunningApplication.hide`). Each app's own Flood process had to stay alive throughout.
Script: `crates/app-slint/measure/` (`measure.py`, `summarize.py`).

Columns: **GPUI app** = the real app (`crates/app`), **GPUI spike** = `raptr-gpui` from
`spike/gpui` (the NSH spike's features on GPUI Kit), **NSH** = `spike/nsh` (AppKit),
**NSH on GPUI** = the same NSH spike drawn by NSH's GPUI backend, **Slint** = this spike
(FemtoVG/OpenGL, the default) and **Slint Skia** (Metal).

| | GPUI app | GPUI spike | NSH | NSH on GPUI | **Slint** | Slint Skia |
|---|---|---|---|---|---|---|
| Binary (stripped) | 35.8 MB | 25.6 MB | 25.8 MB | 32.2 MB | **25.2 MB** | 32.1 MB |
| Startup to window, warm (cold) | 352–355 ms (908) | 337–357 ms (997) | 289–308 ms (578) | 411–426 ms (1,193) | **724–728 ms** (1,157) | 301–309 ms (624) |
| Idle RSS | 113 MB | 103–109 MB | 114–119 MB | 114–115 MB | **124–125 MB** | 111 MB |
| Idle footprint | 72 MB | 57–60 MB | 29–32 MB | 75–76 MB | **119–120 MB** | 80–81 MB |
| Idle CPU | 0.1–0.8% | 0.0% | 0.0% | 0.0–0.1% | **0.0–0.3%** | 0.0–0.1% |
| **Flood, visible: CPU** | 34.4–36.2% | 34.0–35.7% | 57.1% | 38.4–39.2% | **19.2–20.3%** | 29.0–29.4% |
| Flood, visible: RSS / footprint | 119–122 / 102–103 MB | 112–113 / 81 MB | 145–162 / 67 MB | 139–140 / 119 MB | **132 / 151 MB** | 119–120 / 112–115 MB |
| **Flood, hidden: CPU** | 3.8% | 3.5–3.6% | 15.8–16.2% | 11.0–12.3% | **4.0–4.1%** | 3.8–4.0% |
| Flood, hidden: footprint | 95 MB | 75–76 MB | 88–92 MB | 114 MB | **135–136 MB** | 97–98 MB |

More Slint runs (same method, one each): selectable console rows (`--console=selectable`)
20.9% visible / 3.8% hidden; a 50 ms console refresh 18.5% / 3.0%. Earlier
direct-launch runs gave FemtoVG on WGPU (Metal) about 34% and the software renderer about
79% (window position not controlled; indicative only).

Notes:

- **The NSH report's GPUI figure (2.3–3.8%) was measured with the window covered.** In this
  session every app was checked to be in front. GPUI streams at about 35% visible and about 4%
  hidden. NSH is about 1.6× GPUI visible and about 4× hidden (NSH keeps laying text out
  when nothing is shown); Slint is about 0.55× visible and the same hidden.
- **Where Slint's console CPU goes** (`sample`, a symbolised build, FemtoVG): about half is
  presenting the frame (`CGLFlushDrawable` through Apple's GL-on-Metal layer) and most of
  the rest is drawing the visible rows' glyph runs from FemtoVG's atlas, plus parley shaping
  rows that changed. A GPU renderer redraws the whole window every frame. In an earlier direct run
  on the Files tab, with only the line counter changing, the flood still cost about 13%:
  most of it is the cost of a frame, not of the console.
- **FemtoVG's memory:** about 40 MB more footprint than Skia, idle and streaming, and about
  500 ms between "UI built" and the first frame (the OpenGL context). Skia (Metal) starts
  as fast as anything here but draws the console less efficiently in this test.
- **Slint stops drawing when hidden:** about 4%, like GPUI, which is the core and the pump
  still taking 2,000 lines a second.
- **Not measured:** smoothness by eye; Windows and Linux.
- **Caveat:** a stray `raptr-slint --flood` from an earlier trial (started 05:09, a window
  behind the others) kept running through the whole session, using roughly a fifth of one of
  the ten cores. Every app was measured under the same extra load, and only each app's own
  CPU time is counted. A rerun on a quiet machine (the coordinator's combined session) should
  confirm the numbers.

### NSH on GPUI (the fourth column)

`nsh-platform-gpui` 0.8.1 has the same `run_app` API as the AppKit backend, so the NSH
spike runs unchanged as a full GPUI window. The patch is a Cargo feature and a
`use nsh_platform_gpui as platform`, kept in `crates/app-slint/measure/nsh-on-gpui.patch`.
It draws with **gpui-fast** (Longbridge's GPUI fork) and needs its `runtime-shaders` feature
unless Xcode's Metal toolchain is installed. Results: console CPU 38–39%, about the same as
GPUI, but 11–12% when hidden and the largest footprint after FemtoVG (75 MB idle, 119 MB
streaming). Lost compared with native NSH: native controls and text (everything is drawn by
GPUI); **the tray** (`SetTray` is ignored: "the host app owns the tray"); native context
menus (drawn over the window); and the application menu outside macOS (drawn in-window).
Kept: AccessKit accessibility (gpui-fast builds an AccessKit tree), file drops, and the
native macOS menu bar.

## Capability checklist (ROADMAP Phase 1)

✅ works · ⚠️ workaround · ❌ missing. "Built" means the spike uses it; the rest is from
Slint 1.19.1's docs and source.

| Need | | Notes |
|---|---|---|
| Live console (thousands of lines, follow, colours, copy) | ✅ | Built. 19–21% CPU at 2,000 lines/s visible (GPUI 34–36%), 4% hidden. COPY copies 10,000 lines. |
| Selecting console text with the mouse | ⚠️ | Rows are separate items, so selection can't span lines. `--console=selectable` allows selection within one line (same CPU). Spanning lines needs custom selection logic over the model, or one `TextEdit` holding the visible window of lines. |
| Large virtualised lists (5,000 files) | ✅ | Built. `ListView` creates only the visible rows; selection, hover, accessible rows. Not judged by eye. |
| Context menus | ✅ | Built: `ContextMenuArea`, a native NSMenu on macOS, a Slint popup on Windows and Linux. |
| Application menu | ✅ | Built: `MenuBar` with shortcuts, native on macOS and Windows (muda), drawn in-window on Linux. `MenuItem.role` for the macOS app menu. |
| Tray / menu bar | ✅ | Built: `SystemTrayIcon` with icon, tooltip, title and menu: macOS, Windows, and Linux SNI (GNOME needs the AppIndicator extension). Must be created on the main thread. Better than GPUI, which has no Linux tray. |
| Notifications | ⚠️ | Not in Slint. Use `notify-rust`/`mac-notification-sys` or similar; macOS needs a signed bundle, the same limit as the GPUI app. Not built. |
| Dialogs | ✅ | `Dialog` element in its own window, `PopupWindow` for in-window modals. Native alerts through `rfd::MessageDialog`. |
| File pickers | ⚠️ | Not in Slint. `rfd` (native panels) works alongside winit; parent it with `raw-window-handle-06`. Not built. |
| Drag-and-drop upload | ⚠️ | `DropArea` gets other apps' files only on the Qt backend. On winit, hook `WindowEvent::DroppedFile`/`HoveredFile` (`unstable-winit-030`); winit 0.30 has no file drops on Wayland. Not built. |
| Keyboard shortcuts | ✅ | Built: menu shortcuts. `KeyBinding` + `@keys(...)` in a `FocusScope`; Control means ⌘ on macOS. No global shortcuts (not needed). |
| Tabs | ✅ | Built (drawn); `TabWidget` in std-widgets. |
| Text inputs and forms | ✅ | `LineEdit`, `TextEdit`, `SpinBox`, `DatePickerPopup`, … with Fluent, Cupertino, Material, Cosmic or Qt styles, or restyled. |
| Dropdowns | ✅ | `ComboBox` (drawn popup). |
| Toggles | ✅ | `Switch`, `CheckBox`. |
| Images and icons from files | ✅ | Built: `@image-url` (PNG, SVG, animated GIF/WebP) compiled into the binary; Lucide SVGs would just work. |
| Sparklines / custom drawing | ✅ | Built: `Path` from an SVG command string. Charts: `Path`, or render to an `Image` (plotters). |
| Theming, dark mode, fonts | ✅ | Built: a `Theme` global following `Palette.color-scheme`; fonts imported in `.slint` and compiled in. |
| Window management | ✅ | Show/hide, minimise, maximise, full screen, size/position, close-requested → hide to the tray (`run_event_loop_until_quit`). Single instance and launch at login aren't in Slint (the core already has `auto-launch`). |
| Accessibility | ✅ | AccessKit on all three OSes; standard widgets have roles. Custom components need roles and labels (the spike sets them, and its test uses them). Not tried with a screen reader. |
| Engine integration | ✅ | Built: `Core` and its event channel through one thread and `invoke_from_event_loop`; no second runtime. |
| Packaging | ✅ | One self-contained binary (fonts and icons compiled in); `cargo-packager` as today (not tried). |
| Windows | ⚠️ | winit + FemtoVG (OpenGL; falls back to software if GL is missing) or Skia (D3D); native menus and tray. `scripts/check-cross.sh` passes clippy for MSVC. Not run here. |
| Linux | ⚠️ | X11 and Wayland via winit; needs fontconfig and xkbcommon (already in CI's apt list); drawn menu bar; SNI tray; no Wayland file drops. `check-cross.sh` leaves the crate out for Linux (fontconfig-sys needs the target's pkg-config files); not run here. |

Summary: **18 ✅, 6 ⚠️, 0 ❌.** Nothing is missing. The workarounds are small crates
(`rfd`, a notification crate, `arboard`) plus one real gap: selecting across console lines.

## Accessibility

Slint is a real step up from today's GPUI app: AccessKit is on by default, `ListView` rows
and the spike's buttons, tabs and list items expose roles, labels, selection and a default
action, and 1.19 fixed focus in virtualised lists and text positions. Limits: only realised
(visible) rows exist in the tree, custom-drawn components need explicit `accessible-*`
properties (easy to forget), and nothing was tried with VoiceOver, Narrator or Orca.
(gpui-fast, under NSH's GPUI backend, now has AccessKit too; worth checking whether
GPUI Kit picks it up.)

## Licensing

Slint is **GPL-3.0-only OR Slint Royalty-free 2.0 OR Slint commercial**. Raptr is
AGPL-3.0-only, and **the GPLv3 option fits**: GPLv3 and AGPLv3 section 13 explicitly allow
combining the two, and the combined app is distributed under the AGPL with Slint's parts
under the GPL. No attribution is required beyond keeping the licence notices. The
royalty-free licence would also allow it but requires showing `AboutSlint` in an About
screen or the "Made with Slint" badge on the download page, and forbids embedded use;
there's no reason to take it. Forks stay under the AGPL/GPL, and anyone wanting a
proprietary fork would need Slint's commercial licence (irrelevant to us). This branch adds
`GPL-3.0-only` to `deny.toml`'s allow list (cargo-deny wasn't installed locally, so it
wasn't run). The other new crates (winit, femtovg, parley, fontique, ksni, muda, accesskit,
arboard) are MIT/Apache/BSD/Zlib.

## Risks

1. **A second language.** Every screen moves to `.slint`, with its own layout rules,
   binding loops and compiler. It's good (types, live preview, LSP), but it's a full rewrite of
   `crates/app`, plus a Rust glue layer for models and callbacks.
2. **Memory isn't better.** The default renderer's idle footprint is about 1.65× GPUI's; Skia
   matches GPUI but adds 7 MB, a prebuilt-Skia download at build time, and more console CPU.
3. **Console selection** across lines needs custom work that GPUI's console already has.
4. **OS integration by crates:** file pickers, notifications, clipboard and OS file drops
   (through winit internals, `unstable-` feature). Each is small, but there are four of them.
5. **macOS OpenGL:** FemtoVG's default path goes through Apple's deprecated OpenGL; Skia or
   FemtoVG-WGPU (Metal) avoid it, at the costs above.
6. **Not tried here:** smoothness by eye, a screen reader, the tray's look (no screen
   capture), Windows and Linux runs.

## Recommendation

- **Release 1: no.** Slint passes "every piece present" and streams lighter than GPUI, but
  fails "much lighter" overall (memory and startup are worse or equal) and costs a full
  rewrite. Keep refining the GPUI app. Two findings carry over to it: GPUI's console costs
  about 35% CPU visible, so capping its refresh or caching laid-out lines is worth a look;
  and its idle footprint (72 MB) is already below Slint's.
- **Release 2: not as the cross-platform answer.** Slint's web target is a canvas
  (weaker accessibility, no DOM), and it brings no shared-UI advantage over NSH's HTML
  target or a separate web client.
- **Keep it as the fallback** named in ADR 0003. If GPUI's accessibility, Linux tray or
  maintenance become blocking, Slint is the toolkit that works today. Use Skia on macOS and
  Windows, and budget for console selection, `rfd` and notifications.

## Running the spike

```sh
cargo build --release -p raptr-slint
export RAPTOR_DESKTOP_HOME=$(mktemp -d)                       # never your real servers
target/release/raptr-slint --flood --many-files               # console at ~2,000 lines/s + 5,004 files
target/release/raptr-slint --flood --console=selectable       # rows selectable within a line
RAPTR_SLINT_FRAME_MS=50 target/release/raptr-slint --flood    # refresh 20×/s instead of 60
# The Skia renderer (downloads prebuilt Skia once):
cargo build --release -p raptr-slint --features skia && target/release/raptr-slint --flood
SLINT_BACKEND=winit-software target/release/raptr-slint --flood   # the CPU renderer
# Measure (see the header of crates/app-slint/measure/measure.py):
python3 crates/app-slint/measure/measure.py --idle 3 --flood 2 \
    slint=target/release/raptr-slint:flag gpui=target/release/raptor-desktop:cli
```
