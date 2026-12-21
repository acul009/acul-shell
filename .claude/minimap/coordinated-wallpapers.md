# Minimap — Coordinated wallpapers

**Slug** coordinated-wallpapers
**Created** 2026-12-21

## Checklist

- [x] Phase 1 — Cache wallpaper summaries
- [x] Phase 2 — Choose compatible sets
- [x] Phase 3 — Publish images per display
- [x] Phase 4 — Crossfade coordinated sets
- [x] Phase 5 — Verify rotation and recovery

## Goal

At each configured interval, show different random wallpapers within a compatible group when possible. Choose images with similar colors, brightness and saturation. Give the shell, launcher stars, niri and Alacritty one stable accent for the whole set.

## Current state

At e35b4cd, src/background.rs tracks each surface by window ID and output ID/name. Rotation holds a single allocation and presentation. State::view takes no ID. State::ready accepts any ready surface. src/background/files.rs keeps eight alphabetical candidates after the cursor. src/picture.rs bounds PNG/JPEG decoding and shares one decoder permit. src/palette/extract.rs samples up to 16,384 pixels and corrects colors for contrast. src/main.rs uses one theme and publishes its scheme through src/export.rs. The existing background directory and interval hot reload. Native backgrounds are enabled locally and wpaperd was removed.

## Target state

Use a session-only metadata cache, a randomized anchor and a short list of compatible companions. Replace alphabetical rotation when native mode is enabled. Keep the existing switch, folder and interval. Add one optional hot-reloaded duration in the existing TOML table. A single display gets randomized rotation. Resolve outputs in a stable order and switch all ready displays and the shared presentation together. No focus-dependent palette changes.

```toml
[background]
crossfade_ms = 650 # milliseconds, 0 switches instantly
```

## Constraints

- AGENTS.md §§2–8, 12–13 require safe Rust, one executable, existing dependencies, normal checks and scoped changes. No README edits.
- Installed Rust style, OPAQUE and iced guides favor private validated summaries, child-owned state and blocking work outside views. Keep src/picture.rs limits and the existing per-output centered cover behavior.
- User decisions in this session require one commit per phase, local tracking and user-managed installation. Check the box in the corresponding verified commit. Never restart the live shell or change dotfiles as part of this plan.

## Out of scope

Persistent caches, external daemons, new runtime tools, per-monitor terminal themes, settings beyond crossfade duration and unrelated spacing changes. Distinctness means distinct source files, without comparing the visual content of separately saved copies.

## Phases

### Phase 1 — Cache wallpaper summaries

**Goal** Obtain reusable, comparable image features without holding decoded wallpaper buffers.

**Files** src/palette/extract.rs, src/background/files.rs, src/background.rs and src/picture.rs.

**Steps**
1. Extend the existing stratified sample pass with an opaque Summary carrying the validated scheme, raw RGB seed and dominant hue when present, mean luminance and mean saturation of opaque samples. Include neutrals in brightness. Preserve existing contrast and sage fallback tests.
2. On the blocking worker enumerate regular PNG/JPEGs and record path, device/inode, length and nanosecond mtime/ctime. Deduplicate hard links. Recheck revisions around decoding. Cache summaries and bounded retry deadlines only. Remove vanished revisions and reset on folder changes.
3. Show the first usable image promptly and seed the cache from that decode. Warm the cache incrementally under the shared decoder permit. Give foreground requests priority between files. Respect the existing eight-attempt bound, resume past failures and yield between batches. Do not let a scan block rotation or publish stale results. During this phase preserve current presentation behavior.

**Exit criteria** Tests show unchanged scans require zero analysis decodes, same-name replacement and removal invalidate entries, transparency and grayscale are safe and a valid ninth file is reached.

### Phase 2 — Choose compatible sets

**Goal** Plan distinct, varied sets with reproducible tests.

**Files** src/background/selection.rs, src/background/files.rs, src/background.rs and src/palette/extract.rs.

**Steps**
1. Work with a stable ordered list of ready outputs and valid revisions. Use a fresh standard-library RandomState and BuildHasher::hash_one per round to rank candidates. Inject fixed ranks for tests. Randomly select the anchor and avoid previous-round images where supply allows.
2. Rank unused files against the anchor by normalized circular hue distance, brightness difference and saturation difference with initial weights 50/30/20. Ignore hue for two neutrals, penalize a neutral/color mismatch. Use an initial maximum normalized distance of 0.25 to the anchor. Pick randomly among the closest three unused compatible images. Keep that cutoff even when the folder contains many unrelated images. Use all compatible files once before balanced reuse. One compatible file fills every display. With two, alternate them across additional displays. Avoid same-display repeats and relax recent history only within the compatible group.
3. Repair avoidable same-display repeats with pairwise swaps within the group before accepting the set. For one unique file keep its existing scheme. Otherwise average the raw RGB seeds of unique chromatic files with equal weights and pass the result through Scheme::from_seed once. If the mean of their unit hue vectors has length below 0.2 or the mean RGB spread drops below 40, use the anchor scheme. Use sage for all-neutral sets. Wire single-output random choice here and test the multi-output planner independently.

**Exit criteria** Cover hue wraparound, light versus dark, tied candidates, controlled variation, no files, one file, two compatible files on three outputs alongside unrelated images, isolated anchors, excess displays and stable input ordering.

### Phase 3 — Publish images per display

**Goal** Deliver one coordinated set without blanking a working monitor or exposing a partial palette.

**Files** src/background.rs, src/background/files.rs, src/main.rs and src/palette.rs.

**Steps**
1. Pass the background window ID through Shell::view. Resolve it to a ready output identity. Keep committed allocations by revision, assignments by output and one cached Presentation. Reuse an existing allocation for a retained revision or repeated file.
2. Snapshot the ready topology and source generation. Sequentially decode missing chosen images under the permit and call iced image::allocate with a live renderer. Tag replies with round, output and revision. Reset the 30-second watchdog per request. Recheck before accepting and drop obsolete work. Bound memory to the current and staged sets plus one decoding job.
3. After successful allocation of all unique revisions, publish the complete set and shared scheme once, then start the next interval. On failures discard the staged set, back off bad revisions and retry with alternatives. Keep the last good set or fallback panel at first start.
4. Include surface window IDs in the snapshot. Invalidate pending work immediately on newly ready or reopened surfaces, close, mismatched association, output replacement or settings change. Retain unaffected displays, assign newcomers a compatible image and release removed images. If a newcomer temporarily shares the first image, retry as soon as the cache gains another compatible summary. Disable clears pending and current images and restores sage. Keep niri and optional Alacritty exports synchronized with accepted sets only.

**Exit criteria** Simulate late replies, timeout, failure on the second image, reconnect with reused name, directory changes and disable. No stale allocation or temporary accent reaches the UI.

### Phase 4 — Crossfade coordinated sets

**Goal** Make wallpaper changes feel smooth across displays without animating the whole shell.

**Files** src/background.rs, src/background/files.rs, src/main.rs, src/config.rs and src/config/default.toml.

**Steps**
1. Add optional crossfade_ms to the existing background Options and embedded template. Parse nonnegative integer milliseconds, default to 650 when omitted and expose a Duration on validated Background. Zero swaps immediately without retaining old allocations or scheduling frames. Use elapsed time rather than adding arbitrary durations to Instant. Reject malformed or negative values through the existing last-good config path. A duration-only edit must update the next fade without triggering the source reset in Rotation::poll, clearing caches, restarting the interval or changing an ongoing fade.
2. After palette sampling and before Handle::from_rgba, flatten transparent pixels over PANEL in the worker. Once all target allocations are ready, snapshot the duration and start one shared timeline. Keep the outgoing image opaque and fade only the incoming image above it using smoothstep and iced image opacity. Both layers use centered cover. First load and unchanged assignments skip animation.
3. Use the existing window-scoped Frame subscription for changed background IDs only. Use one start time and a monotonic clock, even across different display refresh rates. Commit the new shared accent exactly once at the start. Never write exports per frame. Track each window through its final redraw. Drop old allocations and start the next interval only after every participant receives its final frame or disconnects.
4. Keep at most two complete sets. Finish or cancel the transition before staging another. On a folder edit settle the current incoming set before replanning. Remove disconnected surfaces immediately, show the new set on newly ready displays where possible, and clear both sets and subscriptions on disable. A late frame must not resurrect a retired surface.

**Exit criteria** Check omitted, zero, custom, invalid and mid-fade duration edits. Check opacity at start, midpoint and end including fully transparent source pixels, staggered final frames, removal of the final participant, no dark flash, idle subscription teardown, interruption, unchanged files and one export update. Verify visually in isolated niri.

### Phase 5 — Verify rotation and recovery

**Goal** Demonstrate coherent results and bounded costs.

**Files** src/background.rs, src/background/files.rs, src/background/selection.rs, src/palette/extract.rs, src/main.rs and this minimap.

**Steps**
1. Exercise true sets, repeat avoidance, warm-cache decode counts, replacement and cancellation in deterministic tests. Check one export snapshot per accepted palette, no writes for unchanged colors and no changes on focus alone.
2. In an isolated compositor use contrasting and closely related fixtures. Check per-display cover, late connection, first-renderer removal, one-file fallback, corrupt files and recovery. Measure peak memory and decode counts over repeated 4K rotations. Distinguish model tests from physical display verification. Record unavailable checks here.

**Exit criteria** All automated checks pass. Record visual results, resource measurements and any unverified conditions. Run a locked release build and check CLI help.

## Verification per commit

Run cargo fmt --check, cargo check --locked --all-targets, cargo test --locked --all-targets, cargo clippy --locked --all-targets -- -D warnings and git diff --check. Run ignored niri validation where available. Use temporary fixtures and local Unix socket access. No push.

## Critique log

Round 1 — 2026-12-21. The review found that a shared completion flag could strand the slower monitor mid-fade and that an opaque backing could hide the outgoing image early. Added per-window completion and worker-side alpha flattening. Also specified raw RGB retention, cancellation thresholds, swap repair, foreground priority and a cold-start retry on cache growth.

User approval — 2026-12-21. Keep the compatibility cutoff even for groups with only one or two files. Reuse those images before considering any incompatible wallpaper. Make the fade duration configurable and hot-reloadable in phase 4.

## Verification results

- An isolated nested niri session with one output showed a three-second transition from #428ED8 to #E06C5E through #937D9A. A hot edit to zero during the transition left it running through completion. A transparent image then rendered as #1D1C19.
- A temporary release build logged seven decodes over five publications in 14 seconds with four solid 3840 × 2160 PNGs, a one-second interval and 650 ms fades. That includes two additional cache fills. The highest sampled process RSS was 185200 KiB and the last was 153152 KiB. These numbers exclude separate GPU memory.
- Changing to a folder containing a corrupt PNG kept #4693D9 visible. Replacing it at the same path recovered to #428ED8 without restarting.
- Rust tests cover multi-output selection, cover geometry, stale replies after reconnect, renderer removal, staggered fade timing, revision changes and duplicate export suppression. Physical multi-monitor transitions, different refresh rates and mixed-scale hotplug remain unverified. No live desktop settings changed for these tests.
