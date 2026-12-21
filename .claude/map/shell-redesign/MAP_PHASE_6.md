# Phase 6 — Launcher presentation

**Prerequisite** 5 verified.

**Exit condition** The launcher alone dims the desktop. Its grid, calculator and controls remain functional beneath a consistent visual treatment.

## Implementation

1. In src/main.rs add a translucent fill below the launcher panel only. Preserve all three outside mouse actions and opaque panel handling. Leave the shared popup backdrop clear.
2. In src/launcher.rs layer a low-contrast original embedded src/launcher/contours.svg behind controls inside the panel bounds. Reuse one handle. Keep icons, grid scroll, focus and existing query ranking. Ensure decorative layers receive no pointer input.
3. When calculation exists, show the query and a large contrasting result with wrap or horizontal overflow handling. Clicking copies the same raw result and restores focus. Enter copies then closes. Keep the existing calculator parser and application cache. Run the initial release checks here.

### Current and proposed Rust excerpts

```rust
// Before in Shell::view
stack![backdrop, panel]
// After, with a decorative layer behind the same mouse area
stack![dim, backdrop, panel]
// Existing calculator event
Message::Copy(result.clone())
```

## Spot checks

| Input | Expected result |
|---|---|
| 2 + 3 * 4 | Large 14, clipboard contains only 14 |
| Invalid expression | Search results resume |
| Long expression and small output | Search and dismissal remain reachable |
| Open calendar | No launcher dimming |

**Limits** No blur dependency, carousel, selection changes or click semantics changes.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
```
