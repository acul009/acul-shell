# Shell redesign

Planning baseline `d03f909` on master. Scope is the existing acul-shell Rust 2024 binary. Implement simple work first. Verify a usable shell before starting any of the three originally identified hard phases. The tray always has its own translucent container, independently scrollable and separate from the session control. Three visual groups can contain more than three boxes.

## Current behavior and target

The iced 0.14 daemon in src/main.rs owns per-window bars, a shared launcher catalog and one transient popup. Layer-shell handles routing, cancellation and exclusive input. Keep these paths, including focus loss, Escape, outside dismissal, late events and removal of the parent output. src/bar.rs measures 40 logical pixels with 4 px insets, gaps and inner padding. Keep these, a truly centered clock, and click-through gaps. Preserve the session button and all existing actions. src/tray.rs handles third-party icons, attention and menus. No independent battery, audio or network provider exists.

src/palette.rs supplies a global Kanagawa Dragon theme plus hard-coded accents. Resolve accent per output from the existing wpaperd links. Keep the dark base and sage fallback. src/calendar.rs already has a Monday-first German month, separate today and displayed month, keyboard controls and midnight refresh. Add a shared illustrated moon and optional local sun times. src/launcher.rs currently uses the first ranked tile for highlight and Enter. Keep search, caching, execution and calculator semantics as presentation evolves.

## Phases and files

Each row is a separately buildable change. Execute in numerical order, including phase 7 only if requested. No hard phase starts before the simpler work is complete or explicitly skipped.

| ID | Deliverable and completion check | Files under src unless noted |
|---|---|---|
| 0 | [Configuration](MAP_PHASE_0.md) — optional XDG config directory, TOML file, validated hot reload and embedded defaults. | root Cargo.toml, Cargo.lock, main.rs, config.rs, config/default.toml |
| 1 | [Bar styling](MAP_PHASE_1.md) — consistent typography, monochrome shell icons, dedicated tray, custom session control. Preserve icon identity and attention. | bar.rs, tray.rs, session.svg, palette.rs |
| 2 | [Wallpaper accents](MAP_PHASE_2.md) — map filenames per output, refresh safely, theme every surface. | main.rs, palette.rs, wallpaper.rs, bar.rs, calendar.rs, launcher.rs, session.rs, tray/menu.rs |
| 3 | [Moon](MAP_PHASE_3.md) — offline phase estimate and reusable original illustration at clock and panel sizes. | sky.rs, main.rs, bar.rs, sky/ |
| 4 | [Calendar](MAP_PHASE_4.md) — large moon, German headings, local sunrise and sunset, short reveal. | calendar.rs, main.rs, sky.rs, sky/sun.rs |
| 5 | [Static constellation](MAP_PHASE_5.md) — output-local stars, glow and connectors, stable workspace clicks. | bar.rs, bar/constellation.rs |
| 6 | [Launcher styling](MAP_PHASE_6.md) — dimmed backdrop, contours and oversized equations on the existing grid. | main.rs, launcher.rs, launcher/contours.svg |
| 7 | [Optional desktop](MAP_PHASE_7.md) — separately reviewed niri, Alacritty and Neovim styling proposals. No live edits by default. | phase document and approved external configuration only |
| 8 | [Traveling light](MAP_PHASE_8.md) — hard. Animate workspace changes independently per bar. | main.rs, bar.rs, bar/constellation.rs |
| 9 | [Carousel](MAP_PHASE_9.md) — hard. Replace grid with an accessible, selectable, static horizontal strip. | main.rs, launcher.rs, launcher/carousel.rs |
| 10 | [Carousel motion](MAP_PHASE_10.md) — hard. Animate position, scale and emphasis without changing launch identity. | main.rs, launcher.rs, launcher/carousel.rs |
| 11 | [Native background](MAP_PHASE_11.md) — opt-in shell-owned wallpapers and synchronized accents. | main.rs, wallpaper.rs, background.rs (consume config.rs) |

Dependencies follow 0 → 1 → 2 → 3 → 4 → 5 → 6 → 8 → 9 → 10 → 11. Phase 7 branches from 6 and never blocks 8 when omitted. This is a conservative execution order to avoid concurrent changes to main.rs. Phases 0–6 stand alone as the initial release.

## Constraints and defaults

- Follow AGENTS.md, the installed iced skill and Rust guides. Prefer small concrete types, private validated state, local Message enums and mapped tasks. Keep expensive computation and I/O outside view. Use safe Rust and existing crates, embedded SVGs and existing fonts. Serde and the explicitly approved toml crate are the only planned new direct dependencies. No required asset file, external service, install step or language. Review Cargo feature changes for new dependencies before adoption.
- Use existing optional wpaperd state, with no wallpaper decoding until phase 11. Default mappings are nord_alone_tree → misty sage #87A987, nord_buildings → arctic blue #7FB4CA, cpu_city → muted amber #C4A474 and ign_yourName → dusty violet #A292B3. All other names use sage. Direct switch initially.
- Local solar data depends on explicit coordinates. Use the optional location table in the hot-reloaded config. Never infer location from language, send it over the network or log it. Keep the moon independent of location. Calendar astronomy refers to today even when browsing another month. Label this explicitly.
- No always-running frame timer. Derive time progress from monotonic instants. Stop subscriptions when animations finish and ignore replies for obsolete surfaces. Keep the existing minute clock and slow wallpaper check separate.
- Out of scope are native locking, replacing the compositor, new system telemetry, automatic image color extraction, changing application icon colors indiscriminately, and editing live desktop files during shell implementation. Do not change README.md or AGENTS.md.

## Cross-phase contracts

- Phase 0 uses serde with toml (explicitly approved). Resolve an absolute XDG_CONFIG_HOME or HOME/.config, then acul-shell/config.toml. Seed a documented example without overwriting existing files and use embedded defaults on missing or unreadable files. One sequential Tokio worker polls content every second off the UI thread, reopens by path after atomic saves, caps input, debounces and validates the whole candidate. Ignore unchanged content. Retain the last accepted config on malformed edits, missing file after startup, or unavailable directories. Retry recovery. No watcher dependency. Phase 4 consumes location changes immediately. Phase 11 consumes background settings including folder changes, tags pending loads and keeps the last image on failed replacements.

- Phase 2 resolves the popup through its parent bar and the launcher through its captured output. Reject stale samples after output reassociation or removal. Phase 8 follows is_active by stable ID on that output, never focused state or index. Reset on reorder, output loss or disconnect.
- Phases 3–4 use dated reference fixtures. Target eight phase labels within 24 hours of principal events and ordinary solar events within five minutes at mid-latitudes. Require finite latitude and longitude in range, conversion per event across DST and UTC day boundaries, distinct unavailable and polar states, and a German Heute heading independent of the browsed month. Compute outside view.
- Phase 9 ties selection to the current ordered results. Leave iced click behavior and existing launch safeguards unchanged. Enter activates exactly the highlight, preserving text editing, calculator precedence and duplicate-launch protection. Phase 10 retains that contract throughout motion.

- Phase 11 adds an explicit opt-in wallpaper directory. Default remains existing wpaperd integration. Register pending surface IDs before dispatch and handle them before the bar fallback on Opened. In native mode render a noninteractive Background surface per named output with no reserved space. Reproduce the current centered ascending five-minute rotation, synchronized on both displays. Resolve accents from the displayed filename without reading stale links. Use iced::widget::image::allocate and hold the returned Allocation during presentation. The installed iced_exwlshell 0.21.4 window.rs:1641–1652 selects the first renderer. Test cross-window behavior before assuming readiness. Bound concurrent work and stale replies, recover gracefully from failures, and coordinate an opt-in switch and rollback without stopping the user’s daemon during development.

- Phase 9 uses Up and Down plus wheel so Left and Right remain text editing. Phase 10 bounds the rendered slots and tests rapid reversals. Phase 11 checks Associated by name and ID even for explicitly requested outputs. Allocate only after a live window exists, with watchdog and bounded retries. Test same-path replacements with fresh byte handles and measure both wgpu and tiny-skia.

## Verification

Run cargo fmt --check, cargo check --locked --all-targets, cargo test --locked and cargo clippy --locked --all-targets -- -D warnings per phase. Run cargo build --locked --release at release boundaries. Verify the 68 existing tests stay covered, adding deterministic state, geometry and time tests. On an isolated niri session check two displays, mixed scale, small output, empty and overflowing tray, hotplug and rapid dismiss/reopen. Verify no animation wakeups at rest. Record manual checks as pending if unavailable.

## TODO before dispatch

- [ ] Re-read AGENTS.md, ~/.codex/guides/{RUST_STYLE,OPAQUE,ICED,PUSH_STATE_DOWN,DECISIONS}.md and ~/.codex/skills/iced/SKILL.md. Check for additional local guidance.
- [ ] Check git status and HEAD, verify paths and cited symbols against current source, and review prior phase outcomes.
- [ ] Verify the baseline, dependency permissions and any phase-specific inputs. Keep desktop changes opt-in.

## Appendix A — dispatch prompt

> Implement only the selected phase of .claude/map/shell-redesign. Read AGENTS.md, the Rust, OPAQUE and iced guides and skill, this MAP_PLAN.md, latest handoff and the assigned phase in that order. Check actual sources, local instructions and git status before editing. Follow existing safe Rust patterns. Keep invariants private, avoid aliased imports, composite type names, wildcard arms hiding app messages, production unwrap, speculative traits, shims and placeholders. Check for stale comments. Run the phase checks and report exact outcomes, changed files, limitations and any manual steps still pending. Never trigger live power actions, restart the running shell, change live configuration or push as validation. Ask before adding dependencies beyond the approved serde and toml or making a material uncovered design decision. Preserve user changes. Commit only when requested and omit AI attribution.

## Appendix B — resume

Use /goon shell-redesign. Read goon.yaml, the newest SESSION_HANDOFF and the plan. Match the first pending phase to its entry checks. Use Appendix A with that phase document. Keep optional phase 7 separate and update progress through /handoff.

## Critique resolution log

- Initial scope. The user restored the hard parts as separate later phases. The tray remains independent of the session control. Existing German calendar, equal padding and shell behavior are baseline requirements.
- Review 1. Added selection consistency, output ownership, stale reply handling, animation resets and measurable astronomical checks to the contracts above.
- Review 2 approved the original ten phases. User then requested a native wallpaper phase and suggested iced allocation. Added phase 11 with explicit renderer verification.
- FOSS comparison. [Waybar clock](https://github.com/Alexays/Waybar/blob/master/src/modules/clock.cpp#L170-L205) and [calendar caching](https://github.com/Alexays/Waybar/blob/master/src/modules/clock.cpp#L413-L439) favor one time sample and reuse. Keep our explicit German civil month. In 3–4 use one clock sample for all labels, refresh after resume and repeated hours, and cache solar values. [Waybar niri workspaces](https://github.com/Alexays/Waybar/blob/master/src/modules/niri/workspaces.cpp#L90-L118) and [status rules](https://github.com/Alexays/Waybar/blob/master/src/modules/niri/workspaces.cpp#L276-L293) highlight the value of preserving active empty workspaces and urgency. Use an independent urgency mark in 5, keeping our shared sorted snapshot. No travel on status-only changes in 8. No code imported.
- Review 3 approved native wallpaper with the surface-ID guard. User then requested XDG config with TOML hot reload and approved toml. Phase 0 replaces environment-only coordinates and provides the future wallpaper settings.
- Expert pass. Added hotplug and rendering checks above. Installed iced_exwlshell 0.21.4 window.rs:1641 selects the first window. A missing window can drop the allocation reply. Keep the prior image and accent until success and cap work on timeouts. [wpaperd modes](https://github.com/danyspin97/wpaperd#configuration) inform the centered crop test.
- Review 4 approved the config addition. Read existing read-only files, redact parser excerpts, and use embedded fallback only when no valid file is available.
- User clarification supersedes the stale-click suggestion in review 1. No new click validation, pointer capture or freezing. Existing catalog reloads hide the tiles. Keep the scope on selection and presentation.
