# Phase 4 — Sound controls

**Prerequisites**  Phase 2 provides controls. Land after phase 3 for single-owner shell wiring. Read AGENTS.md, the installed iced and Rust guides and MAP_PLAN.md including lifecycle contracts. Use the existing single Rust binary. One scoped commit after verification.

**Files**  Cargo.toml and Cargo.lock for approved serde_json 1.0.157 and Tokio process, io-util, sync and time. src/sound/backend.rs owns processes and parsing, src/sound.rs owns interaction. src/main.rs, src/bar.rs, src/controls.rs and embedded src/controls/sound*.svg handle UI.

## Implementation

There is no audio client. Construct processes directly, with an injectable executable in tests. Production uses pactl. This helper prepares the read command, leaving bounded reads and cancellation to the supervisor.

```rust
fn list_sinks(program: &std::path::Path) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(program);
    command.args(["--format=json", "list", "sinks"])
        .env("LC_ALL", "C")
        .kill_on_drop(true);
    command
}
```

1. Start one long-lived pactl subscribe per shell. Wait for subscription startup then read info, sinks and sources and repeat once if dirty during startup. Use LC_ALL=C, typed Serde JSON, validated names, indices, default names, descriptions, mute flags and channel volumes. Exclude source monitors. Treat absent defaults independently. Reject invalid names, option-like strings and invalid values. Bound list output to 2 MiB per command, cap lines and diagnostics, drain or redirect stderr and use two-second timeouts for finite commands. Kill and reap on cancellation and timeout. On tool failure show Audio unavailable with capped retry, no busy loop.

2. Coalesce server, sink and source events, including removal and self-echo. Allow one snapshot in flight and one pending refresh. Rebuild after disconnect. Keep per-target epochs tied to connection and device identity including index and name. Ignore stale reads during writes. Serialize writes per target, retaining only the latest desired value and issuing a final snapshot. Changes to ordinary volume never bump identity. Explicit device arguments only. Never invoke sh.

3. Place sound before bell. Recompute the shared island width for two buttons and assert the tray offsets. Left click opens the session-style menu, wheel adjusts the current sink by 5 percentage points, middle click toggles mute. Show current output, volume, mute and real microphone controls. Use set-sink-volume, set-source-volume, set-sink-mute, set-source-mute and set-default-sink. Cap requested volume at 100%, show existing boosted levels faithfully, avoid implicit unmute. Set the default for future streams without forcibly moving existing streams. Use a typed enum for direction and integer percentages. Block accidental scroll-through.

4. Test with typed JSON fixtures for missing fields, multichannel audio, hotplug and localization. Use a disposable Rust fixture executable in tests or re-exec the Rust test binary with a gated fake transport. Direct every process to it. Never send test writes to the desktop.

## Exit checks

| Scenario | Expected result |
|---|---|
| Drag 10→70→40 with subscription echoes | Final value 40 reaches original target |
| Default switches with pending change | Discard old queued values |
| No microphone or missing pactl | Output remains usable when possible, shell stays responsive |
| Two controls on 1280 px fixture | First tray anchor 1120, second 1150 |

Run the table checks plus the following commands. For approved direct dependency declarations, update the root lock entry with cargo check --offline first. Review the diff for unexpected packages. Isolate sockets, settings and service endpoints for integration checks.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

No media playback, stream mixer, alternate tools or unapproved crates. Record results and remaining manual checks in SESSION_HANDOFF.md. No live device changes, installation or push.
