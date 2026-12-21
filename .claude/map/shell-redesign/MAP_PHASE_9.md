# Phase 9 — Functional carousel

**Prerequisite** 8 complete. Second dedicated hard phase.

**Exit condition** A nonanimated horizontal carousel replaces the grid with explicit keyboard and wheel selection. Enter starts the indicated app.

## Implementation

1. In src/launcher.rs add selected position in visible results. Reset to first or none when filtering, opening or applying a scan. Keep tile indices separate from positions. Remove GRID-only snap_to and adjust tests counting tasks. Preserve loading, errors, 60-second catalog reuse, empty state and calculator precedence. Leave existing click behavior and the comment in launch intact. No stale-click fix or press-time freeze.
2. In src/main.rs map Up and Down for the current launcher window only. Check iced text_input event capture and test with focus. Use one keyboard path so Enter submits once and Left/Right, Home and End still edit text. Add wheel handling over the strip in src/launcher/carousel.rs with line/pixel normalization, clamped ends and no movement on empty results.
3. Render at most five slots centered on the selection, with empty space at boundaries. Target 112, 72 and 48 px icons for center and neighbors, shrinking on narrow outputs. Show the selected app name prominently and optional generic_name. Use existing raster and SVG handles. Map each button directly to its existing Launch(tile_index). Keep duplicate-launch prevention and error recovery.

### Current and proposed Rust excerpts

```rust
// Before in Submit
self.visible.first()
// After in launcher::State
fn selected_tile(&self) -> Option<usize> {
    self.visible.get(self.selected?).copied()
}
// Add to launcher::State
selected: Option<usize>,
```

## Spot checks

| Input | Expected result |
|---|---|
| Visible [4,1,7], position 1 | Highlight and Enter target tile 1 |
| Type then navigate with Up/Down | Cursor editing still works, first result initially selected |
| No results or calculator | No selection or launch |
| Single result and repeated scroll | Bounded, no wrap |
| One click | Same activation behavior as before |

**Limits** No carousel tween yet. No press tracking, custom click cancellation, command parser edits or catalog protocol changes.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
