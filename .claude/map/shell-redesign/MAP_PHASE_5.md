# Phase 5 — Static constellation

**Prerequisite** 4 verified.

**Exit condition** Workspace stars remain individually clickable and represent active, occupied, empty and urgent states per output.

## Implementation

1. Keep src/bar.rs workspace_buttons as the integration point and use src/bar/constellation.rs for rendering. Use an iced row of equal-size buttons with a decorative thin connector behind them. Draw original small embedded vector star shapes with an accent halo around the active star. Vary star height slightly within a consistent button area. Keep hover and a numeric tooltip for identification.
2. Use Snapshot::for_output order and workspace.id for focus. Use is_active for local activity, active_window_id for occupancy and a separate non-color urgency mark. Do not hide empty targets. Keep the scrollable, sensor and empty input-region reset. Preserve stable geometry for later motion.

### Current and proposed Rust excerpts

```rust
// Existing dispatch
.on_press(Message::Focus(workspace.id))
// Proposed in bar/constellation.rs
pub(super) fn view(workspaces: &[niri_ipc::Workspace]) -> iced::Element<'_, crate::Message>
```

## Spot checks

| Input | Expected result |
|---|---|
| Active but unfocused output | Local halo remains |
| Urgent and active | Both marks remain visible |
| Last window closes | Smaller star with unchanged target |
| No workspaces | No phantom input area |

**Limits** No moving highlight, new niri reader, canvas dependency or focus-by-index.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
