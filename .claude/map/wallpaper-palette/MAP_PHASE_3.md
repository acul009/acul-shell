# Phase 3 — Native wallpaper pairing

**Prerequisite** Phase 2 provides Scheme and cached themes.

**Exit condition** An accepted wallpaper and its accent always come from the same pixels. Native mode performs one decode per attempted file.

## Implementation

1. Register mod picture in src/main.rs. Move bounded single-file decoding from src/background/files.rs to src/picture.rs. Retain regular files, PNG/JPEG content checks, 32 MiB input, 8192 per axis, 16 million pixels, decoder limit and orientation. Keep sorted traversal, eight attempts and error cursor in files.rs. Enable analyze in src/palette/extract.rs and remove remaining test gates on production extraction.
2. Centralize the decode permit in picture.rs with a static tokio::sync::Semaphore initialized by const_new(1). Replace Rotation.decoder. Acquire with try_acquire before pending is set, hold inside spawn_blocking across scanning and processing. Busy means defer on next tick. Do not add a lock to subscription identity. Sample borrowed pixels before moving the buffer into the iced handle.

```rust
// Current files.rs
fn decode(path: &Path) -> Option<Handle>
// Shared picture.rs
pub(crate) fn decode(path: &Path) -> Option<image::RgbaImage>
// files.rs after orientation, using external image for pixels and iced for Handle
let scheme = crate::palette::extract::analyze(&pixels);
let handle = Handle::from_rgba(pixels.width(), pixels.height(), pixels.into_raw());
```

3. In src/background.rs carry Scheme in Decoded and Allocated alongside generation and path. Change files::next success to a concrete struct containing path, handle and scheme. Update tuple-based tests. On matching generation with ready surfaces, request iced allocation. Only swap the current allocation and presentation together on success. A stale completion, failed allocation, lost surface or timeout must never publish a candidate. Keep old pair on source edits until replacement, release both on disable. Keep existing map of external stems in wallpaper.rs for now.
4. Factor acceptance logic to test with generations and safe data. Use a real isolated compositor for successful renderer allocation. Never construct fake iced allocations with unsafe code.

## Spot checks

| Input | Expected |
|---|---|
| Same path, replaced pixels | New handle and new scheme |
| Folder edit during decode or allocation | Late result ignored |
| Renderer timeout or corrupt file | Last good pair retained, bounded retry |
| Disable, then delayed completion | No native palette restored |
| Large PNG | One decode, at most 16384 color samples |

## Verification

Run at repository root. Add deterministic tests for the rows above where practical. Report manual checks separately. Use isolated temporary settings and no live desktop changes.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

**Limits** No second image read, background changes before allocation, renderer replacement or live wallpaper cutover.

Update the local handoff and commit this verified phase separately. Do not push.
