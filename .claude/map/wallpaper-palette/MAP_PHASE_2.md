# Phase 2 — Dynamic iced roles and niri

**Prerequisite** Phase 1 tested. Keep analyze gated until phase 3.

**Exit condition** Arbitrary validated colors can replace one another without rebuilding a theme per render or weakening file ownership.

## Implementation

1. In src/palette.rs and src/palette/extract.rs expose Scheme with read-only role accessors. Expose palette::extract to crate siblings. Replace Accent enum and four static themes with Scheme plus a cached presentation containing Scheme and iced::Theme. Use Theme::custom_with_fn and iced::theme::palette::Extended::generate, assigning primary.base and primary.weak pairs from the validated foreground and tint. Verify actual Pair fields after construction. Keep a cached default sage presentation. Store only current presentations. Compare compact bytes in subscriptions and messages.
2. In src/wallpaper.rs keep the stem match temporarily, returning Scheme::from_seed for the existing RGB constants. Cache accepted presentations by output. In src/background.rs cache one on successful allocation using the current path until phase 3. Update src/main.rs Shell::theme to clone cached themes and sync_colors to take the focused Scheme. Preserve popup parent and launcher output rules. In src/calendar.rs and src/tray/menu.rs replace ON_SAGE with the base pair. In src/launcher/carousel.rs use weak tint behind the selected icon and retain the strong outline. Inspect src/session.rs for primary text on HOVER. Keep existing color if the tested role already passes.

```rust
// Current
pub fn theme(self) -> Theme
// Proposed presentation methods
pub fn theme(&self) -> iced::Theme
pub fn scheme(&self) -> Scheme
// Style closure
let selected = theme.extended_palette().primary.base;
let (fill, text) = (selected.color, selected.text);
```

3. In src/niri.rs replace Active(Accent) with Active(Scheme). Render from primary bytes directly. Replace four-preset validation before writing any dynamic value. Extract exactly one uppercase #RRGGBB at the generated active field, parse into raw bytes without normalization, re-render the complete canonical KDL and require byte equality. Do not construct a trusted Scheme from disk. Accept the exact header alone for disabled. Preserve the existing size bound, regular-file check, second read, exclusive temporary creation, atomic replacement and identical-content skip. This validates format, not provenance.
4. Add unit tests around Shell routing and generated files. Validate optional includes with the existing ignored niri test using temporary files.

## Spot checks

| Input | Expected |
|---|---|
| Two different arbitrary colors then disable | Both updates accepted, header remains |
| Existing sage fragment then new color | Updates without manual removal |
| Extra text, mismatch between active fields, symlink, oversized file | Refuse overwrite |
| Launcher on B, popup parent A | Each gets its own theme |
| Selected calendar day and session text | Validated pairs after RGB8 rounding |

## Verification

Run at repository root. Add deterministic tests for the rows above where practical. Report manual checks separately. Use isolated temporary settings and no live desktop changes.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

**Limits** No new config keys, external decodes or writes to the real niri configuration.

Update the local handoff and commit this verified phase separately. Do not push.
