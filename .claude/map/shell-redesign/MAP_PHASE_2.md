# Phase 2 — Accents by output

**Prerequisite** 1 verified.

**Exit condition** Each output, popup and launcher displays the correct accent without reading wallpaper pixels.

## Implementation

1. Create src/wallpaper.rs. Read the symlink target with std::fs::read_link under absolute XDG_STATE_HOME or HOME/.local/state, then wpaperd/wallpapers/<output>. Accept single normal output components only. Compare exact file stems. Missing or unknown links use sage. Use a single bounded off-thread poll every two seconds over a sorted deduplicated output list. Publish only changes, including removal.
2. In src/main.rs resolve a window to its bar output, popup parent or launcher output. Tag results with the output identity and association generation, discard stale replies and clear removed keys. Keep a fresh association from inheriting an obsolete sample. Allow 11 to supply the displayed filename instead.
3. In src/palette.rs map nord_alone_tree to #87A987, nord_buildings #7FB4CA, cpu_city #C4A474, ign_yourName #A292B3. Cache the small set of iced themes. Set primary and contrasting foreground, retaining the dark base. Replace direct accent reads in src/bar.rs, src/calendar.rs, src/launcher.rs, src/session.rs and src/tray/menu.rs with the resolved theme palette. Check hover, focus and selected text contrast.

### Current and proposed Rust excerpts

```rust
// Before
.theme(palette::theme())
// After in daemon setup
.theme(Shell::theme)
// Shell method
fn theme(&self, id: window::Id) -> Option<iced::Theme>
// wallpaper.rs
fn accent(path: &std::path::Path) -> palette::Accent
```

## Spot checks

| Input | Expected result |
|---|---|
| DP-1 cpu_city.png, DP-2 nord_buildings.png | Amber and blue, menus inherit parent |
| Unknown arch-chan.png or no daemon | Sage |
| Unplug then late reply | No stale color on reconnected output |

**Limits** No pixel clustering, live desktop writes, forced daemon install or wallpaper renderer yet.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
