# Phase 1 — Extract and validate colors

**Prerequisite** Baseline a590ef6 and existing image 0.25.10.

**Exit condition** Identical pixels produce identical validated roles independent of path. Existing UI stays unchanged.

## Implementation

1. In src/palette.rs keep production Accent unchanged for this phase. Add src/palette/extract.rs behind cfg(test) until integration. Keep bytes private. Use an opaque scheme built by transformation. Only pixel analysis stays gated until phase 3. The starting point and intended API are

```rust
// Current
fn theme(primary: Color) -> Theme

// New, in palette/extract.rs
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Scheme {
    primary: [u8; 3],
    foreground: [u8; 3],
    tint: [u8; 3],
}
pub(crate) fn analyze(pixels: &image::RgbaImage) -> Scheme
impl Scheme {
    pub(crate) fn from_seed(rgb: [u8; 3]) -> Self
}
```

2. Empty image → sage. Partition each axis into min(length,128) nonempty cells using u64 intermediates. Take one deterministic stratified sample per cell, varying the offset within each cell using a fixed coordinate hash to avoid repeated stripes. Never allocate a full thumbnail. Ignore alpha below 255. Count every opaque sample toward support. Skip hue calculation when max minus min channel is below 16. Compute HSV hue in degrees with the standard max-channel branches and rem_euclid(360). Accumulate RGB sums, count and summed channel spread capped at 96 per sample in 36 ten-degree bins with u32 totals.
3. For each bin combine it and its two cyclic neighbors. Reject support at or below 1% of all opaque samples. Rank by 96 × count + summed capped spread. Prefer greater center population then lower index on ties. Use the winning neighborhood mean RGB, or sage if none. The constants are initial design choices. Review them against real images before locking fixtures.
4. Limit channel spread to 96 by scaling around the midpoint of min and max. Try the resulting seed then mix toward white in 1/32 increments until the rounded bytes pass. Use existing ON_SAGE as dark foreground and tint by blending 16% primary into PANEL in sRGB. Require primary text against PANEL and HOVER, foreground on primary and TEXT on tint all ≥4.5:1. Primary against tint and known adjacent indicator surfaces must reach 3:1. Test the sage fallback directly and avoid recursive fallback. Keep semantic colors stable.
5. For contrast, normalize each rounded byte to c in [0,1]. Linearize as c/12.92 for c ≤0.04045, otherwise ((c+0.055)/1.055)^2.4. Relative luminance weights are 0.2126, 0.7152 and 0.0722. Divide lighter plus 0.05 by darker plus 0.05 without rounding ratios. Test synthetic swatches, muted and dark colors, and inspect local wallpaper swatches without committing user images.

## Spot checks

| Input | Expected |
|---|---|
| Empty, transparent, monochrome or 1% logo on gray | Sage |
| Red gradient spanning 359° and 1° | One red family |
| Blue field with tiny neon detail | Blue wins |
| 1×4096, periodic stripes, solid dark blue | Bounded, deterministic, no division by zero |
| Black and white contrast | 21:1 |

## Verification

Run at repository root. Add deterministic tests for the rows above where practical. Report manual checks separately. Use isolated temporary settings and no live desktop changes.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

**Limits** No new crates, file IO in analysis, HCT implementation or user-facing changes.

Update the local handoff and commit this verified phase separately. Do not push.
