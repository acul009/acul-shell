# Phase 1 — Bar geometry and visual polish

**Prerequisite** 0 verified.

**Exit condition** Three anchored groups, with the tray in its own box and the power button in another. The tray alone disappears when empty.

## Implementation

1. In src/bar.rs keep HEIGHT 40, BOX_SIZE 32, INSET, GAP and PADDING 4, centered sensor and equal Fill sides. Use the existing pill and menu_button functions. Tune text size, line height and weight using iced fonts already available. Reserve the clock moon for 3.
2. Update src/session.svg as an original monochrome power glyph embedded at the current 20 px size. Keep a visible hover and the existing confirmation path. Share muted, panel and contrast values in src/palette.rs.
3. In src/tray.rs keep row scroll and primary, middle and context actions. Use monochrome for shell-owned symbols. Preserve supplied app logos, fallback letters, status and attention. Keep icon_offset aligned to measured positions. Recheck State::measure and icon_x when empty, narrow and scrolled.

### Current and proposed Rust excerpts

```rust
// Existing independent row must survive the styling
row![container(tray).align_right(Fill).clip(true), session]
// Proposed typography within the existing clock button
text(clock).size(15).height(CONTENT_SIZE as f32).align_y(Center)
```

## Spot checks

| Input | Expected result |
|---|---|
| No tray items | Session remains square and clickable |
| 1280 wide, tray width 62, offset 30 | Second icon starts at x=1184 |
| Mixed 1× and 1.5× displays | Clock centered, transparent gaps pass input through |

**Limits** No combined right-hand pill, new status services, external fonts or changes to power commands.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
