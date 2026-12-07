# 0003: UI toolkit: GPUI, after spikes of NSH and Slint

Status: superseded in part by [0008](0008-full-stack.md) (one React UI; Tauri desktop pending a spike, GPUI as the fallback). The spike results below still stand.

## Context
The prototype UI is GPUI (GPUI Kit). It is fast and keeps Raptr's look exactly, but has
weak accessibility, ~117 MB idle memory for an app that sits in the menu bar all day, and
no path to web or phone. Options compared: GPUI, NSH (Longbridge's Native Shell: native
controls per OS, Rust or TSX, web/iOS/Android targets, pre-1.0 at 0.8.1), Slint (stable,
own renderer, exact look, AccessKit), Tauri (web view), Iced, Dioxus, Flutter.

## Decision
Build on **NSH with its Rust API** (one language with the engine, no JavaScript engine),
if a spike passes: the live console and a 5,000-entry file list on our engine, measured
against the GPUI app, with every piece the app needs present or easy to work around.
If it fails, refine the GPUI app for release 1 and revisit NSH at 1.0. Slint is the
fallback if both disappoint.

## Consequences
- Native feel and OS accessibility; much lower memory; the same UI code can later serve
  the web and phone clients of release 2.
- Raptr's look moves to colours, type, chips and the console; buttons, menus and inputs
  follow the OS.
- NSH is pre-1.0: pin its version and isolate toolkit code in the app crate.

## Spike results (2026-12-07)
Three matching spikes on the same engine, each with a sidebar, a live console flooded at
~2,000 lines/s, a 5,000-entry file list, a menu, a tray (where possible) and a sparkline.
Reports: [GPUI](../research/gpui-report.md), [NSH](../research/nsh-report.md),
[Slint](../research/slint-report.md); code in the Raptor Desktop prototype repo (branches `spike/gpui`, `spike/nsh`, `spike/slint`).
Measured in one session (M1 Pro, release builds), every flood window checked to be in
front and uncovered:

| | GPUI spike | NSH (native) | NSH on GPUI | Slint (default) | Slint (Skia) |
|---|---|---|---|---|---|
| Binary | 25.6 MB | 25.8 MB | 32.2 MB | 25.2 MB | 32.1 MB |
| Startup (warm) | ~345 ms | ~300 ms | ~420 ms | ~725 ms | ~305 ms |
| Idle footprint | 58 MB | 30 MB | 75 MB | 119 MB | 80 MB |
| Console flood CPU, visible | 34–36% | 57% | 38–39% | 19–20% | 29% |
| Console flood CPU, hidden | 3.5% | 16% | 11–12% | 4.0% | 3.9% |
| Checklist | the full app ships today | 14 ✅ 7 ⚠️ | loses tray, native controls/menus | 18 ✅ 6 ⚠️ | |

(The first NSH report compared against GPUI with a covered window, 2–4%; with the window
visible GPUI costs ~35%. The corrected gap is under 2×, not 20–40×.)

**Reading:** no option is clearly better overall. NSH is lightest at idle but keeps
working while hidden (bad for an app that lives in the menu bar) and is pre-1.0. Slint
streams cheapest but its default renderer uses the most memory and starts slowest; Skia
evens it out. GPUI is balanced, nearly free when hidden, and the whole app already runs on
it. **GPUI stays for release 1.** Slint (GPLv3, compatible with our AGPL) is the fallback
if GPUI's accessibility or the missing Linux tray becomes a blocker. NSH is revisited at
1.0; its web/phone targets may still serve release 2's clients over the control protocol.
