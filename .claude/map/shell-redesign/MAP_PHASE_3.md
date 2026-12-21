# Phase 3 — One clock and illustrated moon

**Prerequisite** 2 verified.

**Exit condition** The bar and a reusable larger illustration reflect the same current lunar phase offline.

## Implementation

1. In src/bar.rs replace string-only clock events with a chrono DateTime<Local> sample when the UTC minute changes. Retain the one-second check, detect system time jumps and offset changes. In src/main.rs initialize and refresh the clock label, current date, lunar state and existing calendar from one sample, also on popup open. Keep German 24-hour formatting.
2. Create src/sky.rs with a validated phase value. Start with elapsed UTC days since 2024-04-08 18:21 UTC divided by the mean synodic period of 29.53059 days. Use rem_euclid(1.0), round to nearest eighth and wrap at 8. This is a visual approximation. Validate before shipping against [USNO principal phases](https://aa.usno.navy.mil/calculated/moon/phases?date=2024-04-06&format=p&nump=4), plus an independent later lunation. Target principal centers within 24 hours on the fixtures. Refine the estimate if that fails.
3. Create eight original embedded SVGs under src/sky/ with consistent disc, subtle crater marks and changing lit limb. Right lit while waxing, left while waning for the German presentation. Retain handles outside view. Include a small moon inside the existing center button with equal padding, preserving its single click target. Reuse the artwork in phase 4.

### Current and proposed Rust excerpts

```rust
// Before
Clock(String)
// After in main.rs
Clock(chrono::DateTime<chrono::Local>)
// sky.rs
pub fn phase(at: chrono::DateTime<chrono::Utc>) -> Phase
pub fn illustration(phase: Phase) -> iced::widget::svg::Handle
```

## Spot checks

| Input | Expected result |
|---|---|
| 2024-04-08 18:21 UTC | Neumond |
| 2024-04-15 19:13 UTC | Erstes Viertel |
| 2024-04-23 23:49 UTC | Vollmond |
| 2024-05-01 11:27 UTC | Letztes Viertel |
| Resume across midnight or repeated local hour | Correct sampled label and phase without duplicate workers |

**Limits** No online API, new drawing dependency or moon calculation inside view.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
