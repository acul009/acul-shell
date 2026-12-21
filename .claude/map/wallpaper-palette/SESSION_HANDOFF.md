# Wallpaper palette handoff

acul-shell is a Rust 2024 iced binary with per-display bars, a launcher, popups and optional native wallpaper rotation. Native wallpaper pixels drive the shared accent on the existing dark base. The shell no longer tracks an external wallpaper daemon.

## Baseline and status

At a590ef6 the project had 7,336 Rust lines. Calendar work is concurrent and independent. The baseline all-target check passed. The normal suite passed 102 tests with one ignored niri validation, and all 103 passed with ignored tests included after scrollbar removal. See progress below for implemented phases. Keep tracking local without a GitHub milestone or project.

Read [the plan](MAP_PLAN.md), then start with the first pending phase if any.

1. [Extraction and contrast](MAP_PHASE_1.md) — verified
2. [Dynamic themes and niri](MAP_PHASE_2.md) — verified
3. [Native pairing](MAP_PHASE_3.md) — verified
4. [External tracking](MAP_PHASE_4.md) — verified, subsequently removed by request in 53da94a
5. [Optional Alacritty export](MAP_PHASE_5.md) — verified
6. [Visual and performance verification](MAP_PHASE_6.md) — verified

## Current implementation

Read AGENTS.md, the installed iced skill and Rust guides. Start at src/palette/extract.rs for the sampler, src/palette.rs for theme roles, src/picture.rs for bounded decoding, src/background.rs for image acceptance and src/export.rs for managed publication. All outputs share one native wallpaper. Native mode off uses sage. The phase documents describe the original scope. The user subsequently requested removal of wpaperd support, so external tracking and focused-output accent transitions are superseded. No filename presets remain.

The user enabled native rotation and requested stopping wpaperd. Both live displays had native layers before the old daemon stopped. The user handles installation. Leave the system package, install scripts and Alacritty config alone. Setup for optional terminal sync is described in src/config/default.toml.

## Checks and handoff

Use cargo check --locked --all-targets and cargo test --locked --all-targets. Local socket tests require Unix socket access. Run cargo fmt --check, cargo clippy --locked --all-targets -- -D warnings, cargo build --locked --release and git diff --check before finishing. Inspect target/release/acul-shell --help. Use isolated niri only for GUI testing. Record actual verification and outstanding risks here, update phase status and review the diff. Commit each completed phase separately including its handoff update. No live configuration changes or pushes.

### Phase 1

All 112 tests including ignored checks passed, as did format, all-target check, strict Clippy and diff checks. Ten local wallpapers showed that a minimum RGB spread of 16 selected their shared dark backdrop. Raised it to 40 and tested a slate background with a colorful detail. Sampling stays test-only until its production consumer is ready.

### Phase 2

113 tests passed including niri validation. Format, all-target check, strict Clippy and diff checks passed. Shell consumers use the validated foreground and selection tint. External and native sources still use stem inputs until migrated.

### Phase 3

All 114 tests passed with ignored checks, formatting, Clippy, diff and all-target check. A shared permit bounds decodes. Native allocations and their derived presentation are stored together. Real renderer integration follows in phase 6.

### Phase 4

All 114 tests passed including ignored checks. Formatting, strict Clippy, diff and all-target checks passed. Verified shared file deduplication, 30 idle polls, same-size replacement, invalid targets, output changes and stale samples. Both providers now use image content.

### Phase 5

116 tests passed including ignored validation. Format, all-target check, strict Clippy and diff checks passed. In one running isolated Alacritty 0.17 instance, the cursor changed from #6B92B6 to #C97879 and back. Disabling restored the fixture fallback #33DD44 while niri stayed blue. Verified with reload logs and screenshot pixels. Existing live terminal configuration was left alone.

### Phase 6

Verified the release build and CLI help, all-target check, formatting, strict Clippy, diff checks and 117 tests including local sockets and niri validation. The 4,096-seed round-trip test exposed a rounding overshoot that could prevent updating the generated Alacritty file. The RGB spread cap now holds after rounding. Renaming identical images has no effect on palette.

All ten local wallpapers passed the role checks. Primary against HOVER ranged from 4.55 to 5.53 and TEXT against selection tint from 7.83 to 8.10. Examples include #81A1C1 for nord_alone_tree, #6B92B6 for nord_buildings, #729ABB for cpu_city, #7393B7 for ign_yourName and #C97879 for ign_access_control. These checks cover known solid colors. Translucent backgrounds depend on underlying content. In nested niri the launcher was visibly translucent over a bright terminal and dark wallpaper. The new star field follows the palette.

On an AMD Ryzen 9 5950X using 31 release samples per generated PNG, median / p95 times in milliseconds were 0.153 / 0.159 decode and 0.255 / 0.260 analysis at 320×180, 21.776 / 21.901 decode and 0.579 / 0.731 analysis at 3840×2160. The test process peaked at 70,912 KiB. An isolated instrumented release build with an accelerated 50 ms poll alternated 151 wallpaper allocations and peaked at 251,596 KiB process RSS. Request to callback median / p95 was 49.48 / 50.10 ms for small images and 24.47 / 24.70 ms for 4K. These durations include waiting for the event loop and tracked the poll interval. They do not measure raw GPU time. No sustained VRAM or mixed-scale physical display test of the final binary. The user handles installation.
