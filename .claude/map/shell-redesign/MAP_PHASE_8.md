# Phase 8 — Traveling workspace highlight

**Prerequisite** 6 complete and 7 completed or skipped. First dedicated hard phase.

**Exit condition** A short glow travels between active workspace stars only on the affected display, then becomes fully idle.

## Implementation

1. In src/main.rs compare previous and incoming Snapshot::for_output at Message::Workspaces before replacing the snapshot. Identify local active workspace by stable ID. In src/bar.rs store optional motion per bar. Snap on initial population, reordered or replaced IDs, disconnect, output reassociation or disappearance. Ignore occupancy, urgency and global focus-only changes.
2. In src/bar/constellation.rs map star centers to the same scrollable content coordinates as the buttons. Keep decoration behind the controls. Interpolate from the currently displayed position to the destination over about 250 ms with smoothstep. Retarget from the current sample during rapid switches. Allow clipping while scrolled.
3. Use a single short-lived iced time subscription in Shell::subscription while any bar moves. Store monotonic samples in update. Ignore old timestamps and settle on long pauses. Clear motion on close. Test elapsed time deterministically with injected Instant values.

### Current and proposed Rust excerpts

```rust
// Before
Message::Workspaces(workspaces) => self.workspaces = workspaces,
// New bar::State method before assignment
fn transition(&mut self, before: &[niri_ipc::Workspace], after: &[niri_ipc::Workspace], now: std::time::Instant)
// Smoothstep on a clamped progress value
let eased = t * t * (3.0 - 2.0 * t);
```

## Spot checks

| Input | Expected result |
|---|---|
| A to B at 125 ms of 250 | Halfway |
| A to B to A rapidly | Continuous retarget |
| DP-1 changes, DP-2 stable | Only DP-1 moves |
| Reorder or hotplug | Snap to valid target, no lingering tick |

**Limits** Keep bar dimensions and all focus actions. No ongoing frame polling after settling.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
