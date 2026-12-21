# Phase 7 — Optional desktop coordination

**Prerequisite** 6 verified and desktop scope chosen explicitly. Otherwise record skipped and proceed to 8.

**Exit condition** Reviewable, reversible styling proposals for niri, Alacritty and Neovim, separate from the shell binary.

## Implementation

1. Inspect the current ~/.config/niri/config.kdl, ~/.config/alacritty/alacritty.toml and ~/.config/nvim/ configuration without altering them. Start from the sage and slate values in src/palette.rs. Record proposed changes and rollback in the phase handoff.
2. Use [niri layout](https://niri-wm.github.io/niri/Configuration:-Layout.html) for a sage-to-slate focus gradient and restrained shadow. Compare [animation options](https://niri-wm.github.io/niri/Configuration:-Animations.html) for workspace and window timing. Opacity permits see-through and is not true dimming. Leave it unchanged unless the user approves that approximation.
3. Prepare matching terminal colors and a Neovim theme specification. Preserve bindings, plugins and unrelated overrides. Obtain explicit permission for live files and for any non-Rust implementation such as Lua. Validate isolated niri config copies via niri validate -c <copy> after verifying installed flags. Review legibility on light and dark wallpapers.

### Current and proposed Rust excerpts

```rust
// Existing palette reference, unchanged in this phase
pub const SAGE: Color = Color::from_rgb8(0x87, 0xa9, 0x87);
// No new Rust API. Desktop settings remain external.
```

## Spot checks

| Input | Expected result |
|---|---|
| Phase skipped | Phase 8 available after 6 |
| Niri dry validation | Clean parse, original startup commands preserved |
| Rollback | Original settings restored from reviewed copies |

**Limits** No automatic config rewrites, new plugins, live reloads of user programs or publishing changes. The standard Rust checks below verify the unchanged shell only.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
