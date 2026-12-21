# Phase 11 — Native wallpaper surfaces

**Prerequisite** 10 complete. Configuration and output accents from 0 and 2 verified. Test only in an isolated compositor without a competing wallpaper provider.

**Exit condition** Opt-in acul-shell backgrounds can replace the existing wpaperd setup on two displays. Disabling restores external accent tracking. No mandatory wallpaper files.

## Implementation

1. In src/main.rs consume phase 0 background settings. Default disabled. When enabled with a valid directory, use src/background.rs to enumerate regular PNG and JPEG files off-thread in ascending filename order. Start with the first and share a single five-minute rotation by default, using interval_seconds. Center without stretching, crop overflow, fill unused space with the base color. Use an isolated test session to compare against wpaperd center. Reconcile additions and removals each cycle. Empty/unreadable folders keep the previous image or fallback color, and corrupted files are skipped with bounded backoff.
2. Separate background IDs from bars, launcher and popup. Register before issuing NewLayerShell, intercept Opened, Associated, Closed, Updated and Removed before bar fallback, and check both output ID and name against live bars. Use a distinct namespace, all anchors, Background, no keyboard, no input, exclusive zone -1. Handle hotplug, scale, name mismatch, canceled late opens and timeout. Reconcile at most one background per output. Never treat a background as a new bar.
3. Read bounded image bytes off-thread, validate dimensions and size before large allocations and use fresh handles on file replacement. Start with a 32 MiB compressed and 16 megapixel decoded limit. Test 4K. Verify dimensions safely with supported decoder APIs. If a direct decoder dependency is necessary, ask before adding it. Avoid writing a custom decoder. Invoke iced::widget::image::allocate only with a live surface. Retain the successful Allocation and render its handle. Keep one current plus at most one pending load for the synchronized rotation. Generation-check directory edits, disabled mode and completions. A watchdog must prevent a dropped reply from blocking recovery without accumulating retries. Inspect installed iced_exwlshell 0.21.4 window.rs:1641 and iced_core image.rs before assuming renderer sharing. Test first-window closure, second monitor readiness and tiny-skia blocking. If allocation stalls or produces blank frames, retain the previous presentation and report the renderer limitation before rollout.
4. In src/wallpaper.rs reuse the filename map. Commit the new accent with the accepted image and suspend external reads while native mode is active. Reject late external results. On valid hot reload change the folder without restarting. On disable tear down only owned surfaces, cancel timer and release allocations, then resume external link tracking. Test invalid edits and removal while loading.
5. Document an explicit manual cutover for later approval. In a separate session verify niri msg layers, desktop clicks, overview, bar focus and memory across rotations. Only after approval disable the existing wpaperd startup entry and enable the native setting. Rollback disables native mode and restores the original wpaperd startup. Never kill a process, restart niri, write symlinks or edit live startup as a test.

### Current and proposed Rust excerpts

```rust
// Existing overlays use Layer::Overlay and exclusive keyboard input.
// Dedicated settings for a background
let settings = NewLayerShellSettings {
    layer: Layer::Background,
    anchor: Anchor::all(),
    size: LayerSize::FILL,
    exclusive_zone: Some(-1),
    output_option: OutputOption::OutputName(name),
    events_transparent: true,
    keyboard_interactivity: KeyboardInteractivity::None,
    namespace: Some("acul-shell-background".into()),
    ..Default::default()
};
// Return a mapped task from update, retaining the Allocation on success
iced::widget::image::allocate(iced::widget::image::Handle::from_bytes(bytes))
```

## Spot checks

| Input | Expected result |
|---|---|
| Default configuration | No native surface, wpaperd links still drive accents |
| Two displays with different scales | One input-transparent background each, bars unchanged |
| Folder edited during allocation | Old reply ignored, old image held until successful swap |
| Empty or corrupt folder | Bounded retries and no accent mismatch |
| Disable during hotplug | No leaked surface, stale replies or duplicate bar |
| Same filename replaced | Fresh pixels on next load, memory remains bounded |

**Limits** No permanent runtime dependence on wpaperd, transitions, video wallpapers, control of other processes or automatic changes to desktop configuration.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release
```
