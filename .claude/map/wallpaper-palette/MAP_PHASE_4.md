# Phase 4 — Track external wallpaper content

**Prerequisite** Phase 3 exposes the shared decoder, permit and extraction.

**Exit condition** wpaperd and native mode agree for identical images. Stable links cause metadata checks only.

## Implementation

1. In src/wallpaper.rs remove accent(path) and its filename tests. Remove any remaining references in src/background.rs. Keep Subscription::run_with identity as generation and sorted output ID/name pairs. On topology changes prune removed identities immediately. Retain last good presentations only for exact surviving pairs. Ignore old generations even if output names recur.
2. In the blocking poll validate one normal component for output names, resolve relative link targets against the link directory, canonicalize and require regular files. Track a revision containing resolved path, device, inode, length, mtime and ctime with nanoseconds via Linux MetadataExt isolated to this module. This is a cheap change detector, not a content hash. Preserve the two-second interval. Use a subscription-local cache tracking only current revisions plus one accepted presentation per live output. Evict old failures and disconnected entries.

```rust
// Before
fn sample(dir: &Path, names: &[String]) -> HashMap<String, Accent>
// Proposed
fn revision(link: &Path) -> std::io::Result<Revision>
fn sample(dir: &Path, names: &[String], cache: &mut Cache) -> HashMap<String, Scheme>
```

3. Move cache into spawn_blocking and return it with the result. Group outputs by revision, decode one representative per changed revision under picture.rs permit, analyze then release pixels. Check the link and file revision again for each output before publishing. Busy or changed while reading means retry next poll. Missing or corrupt files keep the previous accepted scheme, or sage on first load. Back off unchanged failures at 2, 4, 8, 16 then 30 seconds. A new revision resets backoff. Never block another output behind a failed file. Keep failure state even when no new sample is sent.
4. In src/main.rs ensure sync_outputs clears external tracking on native enable, resumes on disable and refreshes exports when the effective focused scheme changes. Preserve existing niri generation behavior. Test repeated identical inputs by counting actual decode calls in tests. Use temporary files and symlinks.

## Spot checks

| Input | Expected |
|---|---|
| Two links to one file | One decode for that revision in a stable subscription |
| 30 unchanged polls | No additional decodes or publishes |
| Replaced file with same name and length | Revision changes |
| Broken or relative link then recovery | Retain last good, then accept |
| Removed output returns under different ID | No inherited theme |
| Mode switch while decoding | One active decoder and no stale publication |

## Verification

Run at repository root. Add deterministic tests for the rows above where practical. Report manual checks separately. Use isolated temporary settings and no live desktop changes.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

**Limits** No disk palette cache, sampling in view, shell commands, extra watchers or runtime dependency on wpaperd.

Update the local handoff and commit this verified phase separately. Do not push.
