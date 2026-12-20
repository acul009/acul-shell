# acul-shell · v1 planning handoff

The target is a single Rust executable running an Iced daemon on niri. Every connected display has a transparent top bar with local workspaces on the left, a shared local clock in the center and only tray icons on the right. One focused launcher reuses Baka's application search and calculator.

## Baseline and tracking

Local master branch, no remote or issue board. Preserve untracked files. The initial phase 1 build linked src/main.rs and src/bar.rs. Formatting, debug build, all-target check, three tests and Clippy passed with warnings about later-phase dependencies and the output name. Later verification notes follow below.

A visible nested niri 26.04 session showed one centered clock at 100%, 125% and 200%. Wayland traces confirmed a 40 logical pixel exclusive zone, no keyboard interactivity and a clock-only input rectangle. Use hotkey-overlay { skip-at-startup; } in the temporary config to avoid covering the clock. The nested backend provided one output. Multiple outputs, physical hotplug and pointer pass-through still need live verification. Use visible nested niri for future checks per user preference.

## Reading order and next step

1. Read AGENTS.md and check the installed guides and skills. Consult ~/.codex/guides/RUST_STYLE.md and ~/.codex/skills/iced/SKILL.md.
2. Read MAP_PLAN.md here for the user decisions, review log and dispatch instructions. Use the first pending MAP_PHASE_N.md.
3. Read Cargo.toml and src/main.rs, then the installed iced_exwlshell 0.21.4 README for daemon setup. The sibling exwlshelleventloop examples use 0.20.
4. Inspect src/ipc.rs, src/tray.rs, src/launcher.rs and src/launcher/ before linking. Their APIs and tests need verification.

| Phase | Status | Deliverable |
|---|---|---|
| 1 | Implemented | AllScreens daemon, transparent 40 px bars, input regions, clock |
| 2 | Implemented | Local commands, singleton lifecycle, per-output workspaces |
| 3 | Implemented | Shared tray, live context menus and keyboard navigation |
| 4 | Implemented | Baka app grid, show/hide/toggle launcher, focus and dismissal |
| 5 | Implemented | Calculator, clipboard, regression matrix and release build |

All five phases are implemented in separate local commits. Next verification is on real displays under niri, especially mixed scaling, reconnects and focused-output routing. Keep all workflow tracking local.

## Decisions and known risks

Phase 5 uses the approved fasteval 0.2.4 and the original Baka calculator and tests. Preserve the MIT notice. No custom pins. Iced 0.14 cannot confirm clipboard writes. Test by pasting. Use system-tray without direct zbus. The comment in src/tray.rs documents possible stale nested menus or missing siblings. Test changes with real apps before considering a workaround. Use a transparent overlay for menus, as native popup grabs failed on niri 26.04. Guard late launcher replies and avoid duplicate bars.

Phase 2 passed 10 tests, formatting, checks and Clippy. The sandbox blocks Unix sockets, so run socket tests outside it. A nested niri session showed four workspaces, highlighted the second on focus change and verified duplicate-instance rejection, quit and socket cleanup. The blocking niri reader notices cancellation on the next event or disconnect.

Phase 3 passes 20 tests. A nested session verified a click switched to workspace 2, the isolated tray fixture changed Play to Pause live, Enter activated it, and reopening and clicking outside cleared the overlay. The bar kept keyboard interactivity disabled. system-tray may miss nested changes and silent bus disconnects.

Phase 4 passes 49 tests. Nested niri verified repeated show created a single overlay, a typed search and Enter launched a temporary desktop entry, and hide and toggle left the bar alive. Example niri binding inside binds is `Mod+Space repeat=false { spawn "acul-shell" "toggle" "launcher"; }`. No user config changed.

Phase 5 passed 54 tests, formatting, all-target Cargo checks, strict Clippy and debug and release builds. The release executable ran from a separate working directory under nested niri. A temporary application and tray fixture verified search and launch, workspace click, tray menu activation, Escape, backdrop dismissal, quit and restart. Both result click and Enter copied 14 for 2 + 3 * 4, confirmed by wl-paste. Physical multi-display hotplug and third-party menu quirks remain unverified.

## Verification and closeout

Run cargo fmt --check, cargo check --locked --all-targets, cargo test --locked and cargo clippy --locked --all-targets from the root. Build with cargo build --locked and run target/debug/acul-shell in an isolated niri session with its own session bus. Invoke target/debug/acul-shell toggle launcher from that session. Run cargo build --locked --release for final verification. Record test counts and manual observations. Update this handoff with the next pending step. Keep work local unless explicitly asked to publish.

Use safe Rust 2024, simple state and typed errors. No new unapproved crates, required sidecars, README or AGENTS.md changes.
