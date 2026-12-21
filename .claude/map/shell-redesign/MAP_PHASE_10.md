# Phase 10 — Carousel transitions

**Prerequisite** 9 verified without animation. Third dedicated hard phase.

**Exit condition** Changes of selection smoothly move and resize icons while logical selection and Submit stay synchronized.

## Implementation

1. In src/launcher/carousel.rs compute a fractional slot center and interpolate icon size and emphasis from distance. Use the existing iced responsive layout, stack and pin with ordinary buttons. Bound work to visible slots plus one neighbor either side even after a large jump. Clip edges. Reuse image handles. Avoid custom widgets unless actual measurements demonstrate a blocker.
2. In src/launcher.rs keep the logical selection immediate and distinct from motion. Start a roughly 180 ms transition on navigation, retarget from current position on reversal, snap on result replacement, calculator entry, open or close. Keep title and Enter tied to logical selection. Preserve normal button interaction and the comment in launch.
3. In src/main.rs scope ticks to the current launcher window, using the existing active-motion pattern. Stop on dismissal even though apps cache persists. Check frame costs with many installed apps and confirm idle subscription removal.

### Current and proposed Rust excerpts

```rust
// Before in the static strip
let center = position as f32;
// Proposed sampling method in launcher/carousel.rs
fn center(&self, now: std::time::Instant) -> f32
// Phase 9 remains the source of truth
let tile = self.selected_tile();
```

## Spot checks

| Input | Expected result |
|---|---|
| Rapid opposite navigation | No discontinuity or queued animation backlog |
| Enter during motion | Current logical highlight launches once |
| Filter or close during movement | Motion cleared and old ticks ignored |
| 1000 apps | At most seven rendered slots |

**Limits** No new renderer dependency, press-time semantics, selection-lifetime redesign or idle animation.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
