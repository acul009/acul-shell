# System controls handoff

acul-shell is a Rust 2024 iced shell for niri. At 88509a1 it has a centered moon clock, six-week calendar, power popup, scrollable tray, launcher, coordinated backgrounds and palette exports. The baseline passes 133 tests including ignored checks, strict Clippy and a release build. See the status below for implementation progress.

## Status at phase 6

Read MAP_PLAN.md and MAP_PHASE_N.md in this directory. The goal is [tray] [sound · Ethernet · bell] [power]. User approved native in-memory notifications with zbus, pactl for audio, direct serde_json and Ethernet via NetworkManager. No Wi-Fi, playback, database or extra notification daemon. No GitHub tracking or deployment.

1. Verified — notification service on a private test bus
2. Verified — bar controls and grouped history
3. Verified — passive popups and production ownership
4. Verified — volume, output and microphone controls
5. Verified — wired status, address copy and rates
6. Verified — recovery and integration checks

## Implementation notes

The shell owns the notification service only when the name is free. Passive surfaces are routed before bar windows. The tray offset includes all three controls. Wired traffic sampling runs while its menu is open. See MAP_PLAN.md for isolated test results and outstanding manual checks.

## Commands and handoff

Run cargo fmt --check, cargo check --locked --all-targets, cargo test --locked --all-targets, cargo clippy --locked --all-targets -- -D warnings and git diff --check. Use cargo build --locked --release and target/release/acul-shell --help for the binary. Follow the phase doc for private integration tests. Never launch another shell on the live bus. Use an isolated temporary desktop and test backends.

Keep validated state private, compose child messages with map, avoid unsafe Rust, mod.rs, unbounded workers and blocking views. After verification record tests, limitations and the next step here. Make one scoped commit per phase. Leave unrelated edits alone. No push or live config changes. Use /handoff at session end.

Phase 1 — 139 tests passed including private session bus, format, check and strict Clippy. Production ownership remains disabled until phase 3.

Phase 2 — 140 tests passed. Bell and history use the shared popup lifecycle and tray offsets. Delivery activates in phase 3.

Phase 3 — 142 tests, strict Clippy and release passed. Nested niri with a private bus accepted two notify-send messages, showed cards and expired both. A subsequent screenshot generated its own niri notification.

Phase 4 — 145 tests passed. Rechecked audio tests and strict Clippy after touchpad scaling. Backend tested with fake pactl, no live writes.

Phase 5 — 151 tests passed including simulated NetworkManager ownership loss and private bus integration. Wired status is read-only.

Phase 6 — 156 tests passed including ignored checks. See MAP_PLAN.md for nested niri results and remaining manual checks.
