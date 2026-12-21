# Wallpaper palette handoff

acul-shell is a Rust 2024 iced binary with per-display bars, a launcher, popups and optional native wallpaper rotation. The current theme matches filenames. This map replaces that lookup with pixel-derived accents on the existing dark base.

## Baseline and status

At a590ef6 the project had 7,336 Rust lines. Calendar work is concurrent and independent. The baseline all-target check passed. The normal suite passed 102 tests with one ignored niri validation, and all 103 passed with ignored tests included after scrollbar removal. See progress below for implemented phases. Keep tracking local without a GitHub milestone or project.

Read [the plan](MAP_PLAN.md), then start with the first pending phase if any.

1. [Extraction and contrast](MAP_PHASE_1.md) — verified
2. [Dynamic themes and niri](MAP_PHASE_2.md) — verified
3. [Native pairing](MAP_PHASE_3.md) — verified
4. [External tracking](MAP_PHASE_4.md) — verified
5. [Optional Alacritty export](MAP_PHASE_5.md) — verified
6. [Visual and performance verification](MAP_PHASE_6.md) — pending

## Starting work

Read AGENTS.md, the installed iced skill and Rust guides, then src/palette.rs for current roles, src/wallpaper.rs for external links, src/background/files.rs for bounded decoding, src/background.rs for image acceptance, src/main.rs for routing and src/niri.rs for publication.

Start with a pure test-gated Rust sampler on borrowed image::RgbaImage. Do not add dependencies. Test neutral fallback, periodic inputs, hue wraparound, area support and contrast after rounding. Keep theme construction and filesystem work out of views. The current niri ownership check accepts only four generated active colors. Change that before any arbitrary write. Alacritty main-file values override imports. Test hot reload with an isolated preseeded fixture.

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
