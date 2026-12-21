# Phase 6 — Verify visual quality and cost

**Prerequisite** Phases 1–5 complete.

**Exit condition** Reproducible tests and manual observations distinguish working features from unverified environments.

## Implementation

1. Extend tests in src/palette/extract.rs, src/background.rs, src/wallpaper.rs, src/main.rs, src/niri.rs and src/export.rs only where coverage is missing. Replace any remaining expectations about filenames with same-pixel invariance and same-name replacement checks. Test contrast on final role bytes, including session text on HOVER, foreground on primary and TEXT on tint.

```rust
// Previous assumption
assert_eq!(accent(Path::new(file)), expected);
// New invariant for two decoded copies
assert_eq!(analyze(&original), analyze(&renamed));
```

2. Use generated fixtures and optionally existing local wallpaper files read-only. Compare nord_alone_tree, nord_buildings, cpu_city, ign_yourName and a JPEG against sage fallback. Record primary and tint swatches, support and contrast, avoiding claims of matching the old curated hues. Review real launcher, menu, calendar and translucent bar against bright and dark scenes. Inspect niri focus and terminal colors in an isolated session. Do not claim contrast against arbitrary underlying windows.
3. In release mode time at least 30 runs on small and 4K fixtures. Separate decode, analysis and allocation. Report median and p95, dimensions, hardware, peak memory observations, decode count for unchanged polls and writes under repeated focus switches. Confirm one blocking decode at a time during rapid mode changes. Do not commit machine-specific performance thresholds or personal images.
4. Run cargo build --locked --release and target/release/acul-shell --help. When niri is available run cargo test --locked --all-targets -- --include-ignored with local socket access. Verify two outputs where possible, repeated atomic replacement in a running Alacritty and recovery after disable. Record exact outcomes, limits and remaining actions in .claude/map/wallpaper-palette/SESSION_HANDOFF.md.

## Spot checks

| Input | Expected |
|---|---|
| Same pixels via both sources | Same role bytes |
| Alternating focused displays | Local colors stay per output, both exports follow focus |
| Grayscale, tiny logo or transparent input | Tested fallback |
| Idle polling after warm-up | Zero extra decodes or writes |
| Rename and invalid edit during load | No stale completion wins |

## Verification

Run at repository root. Add deterministic tests for the rows above where practical. Report manual checks separately. Use isolated temporary settings and no live desktop changes.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

**Limits** No live desktop deployment, screenshot assets in Git, speculative optimization or unrelated cleanup.

Update the local handoff and commit this verified phase separately. Do not push.
