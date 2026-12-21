# Wallpaper palette


**Scope update.** After phase 4 the user retired wpaperd support. The final implementation uses native rotation only and shares one wallpaper across displays. The original external tracking and focus-specific checks below are historical. See SESSION_HANDOFF.md for actual validation.
## Goal and boundaries

Generate a coordinated accent family from the actual wallpaper. Keep Kanagawa Dragon panels, text and semantic colors stable. Prefer small built-in Rust using existing dependencies. Compare mature Rust alternatives and actual tool implementations before finalizing. Niche crates are excluded. No new dependency without explicit approval. No external runtime generator, persistent cache, shell installation, daemon changes, live config edits, editor theming or full ANSI recoloring. Keep local tracking.

## Baseline

At a590ef6, src/wallpaper.rs matches three stems plus sage and samples wpaperd links every two seconds. src/background/files.rs already decodes bounded, oriented PNG/JPEG pixels. Native mode publishes one shared image only on iced allocation success. Shell::theme follows each output, including parented menus and the launcher. Shell::sync_colors drives global niri from focus. Four LazyLock themes and a four-render fragment whitelist assume finite choices. Calendar and tray use fixed ON_SAGE. Installed Alacritty 0.17 has inline cursor and selection values with higher precedence than imports.

## Ordered work and tests

Use a linear dependency chain 1 → 2 → 3 → 4 → 5 → 6. Each phase compiles and passes independently.

1. **Extraction** in src/palette.rs and src/palette/extract.rs. Add an opaque RGB8 value with private fields and equality. Sample up to 128 by 128 evenly spaced cell centers from borrowed oriented RGBA8, use only fully opaque samples. Count 36 circular hue bins with RGB sums, score three-bin neighborhoods by population and bounded chroma, ignore rare outliers and resolve ties deterministically. Bound saturation and lift dark candidates. Generate primary, readable foreground and a subtle tinted selection surface. Require 4.5:1 for text pairs and 3:1 for indicators against known opaque surfaces using linearized sRGB relative luminance. Fall back to the tested sage family for grayscale, transparent or unusable inputs. Synthetic tests and visual swatches before rollout. Exercise new code under tests until wired.
2. **Dynamic themes and niri** in src/palette.rs, src/niri.rs, src/main.rs, src/wallpaper.rs, src/background.rs, src/calendar.rs, src/session.rs, src/tray/menu.rs and src/launcher/carousel.rs. Replace finite Accent with validated bytes and cache iced themes at acceptance. Keep current stem inputs until the two sources migrate. Use primary for active markers and focus, on-accent text for solid fills and tint for selection. Before any arbitrary color write, recognize an exact canonical fragment by parsing its color and regenerating all bytes. Preserve existing file safeguards, header-only disable, coalescing and unchanged-write elision. Test repeated arbitrary writes, disabled, old canonical colors, refused edits and output routing.
3. **Native** in src/main.rs, src/palette/extract.rs, src/background.rs, src/background/files.rs and a shared src/picture.rs. Move bounded decoder without loosening limits. Analyze before consuming pixels into Handle. Carry colors alongside pending work, commit with the successful current allocation only. Reject stale generations and keep the previous pair on failure. Test timeout, replacement, disable and stale completion.
4. **External** in src/wallpaper.rs, src/picture.rs, src/background.rs and src/main.rs. Remove filename mapping. Resolve wpaperd links relative to link parent, cache by resolved target plus device, inode, length and high-resolution modification time. Revalidate after decode and coalesce shared files across outputs. Bound work to one decode across mode changes. Keep last good values per surviving output through transient failures, retry with bounded backoff and reject stale subscription results. Test hotplug, swaps, rename, corrupt files, idle ticks and mode transitions.
5. **Optional terminal** in src/config.rs, src/config/default.toml, src/main.rs, src/niri.rs and src/export.rs. Add independent sync_alacritty default false and generate only Alacritty cursor and selection values in a managed TOML fragment. Use the same focused snapshot as niri and independent write outcomes. Keep ANSI and primary text/background unchanged. Document ordered fallback and generated imports, removing overlapping main-file keys only during separately approved setup. Verify repeated atomic saves in an already running isolated terminal and rollback. No IPC calls or edits to real dotfiles.
6. **Verification** in focused module tests and local handoff. Include per-output and focus transitions, cold start, contrast, bounded decode counts and renderer timing, representative wallpapers and isolated niri/Alacritty reload checks. Record gaps separately from passing results.

## Before dispatch

- [ ] Verify baseline paths, signatures, locked dependency versions and worktree changes.
- [ ] Read AGENTS.md, installed Rust and iced guides and the next phase. Confirm dependency scope.
- [ ] Use temporary fixtures and an isolated compositor. Keep live settings intact.

## Appendix A — dispatch prompt

Read AGENTS.md, installed airstrike guides including RUST_STYLE, OPAQUE and PUSH_STATE_DOWN, iced skill, this plan, current handoff and assigned phase in order. Implement just that phase. Apply smart-constructor-newtype to validated colors, concrete types and child-owned state. Preserve the single binary, embedded assets and safe Rust. Avoid mod.rs, blanket wildcard arms, unchecked unwraps, speculative traits, shims and placeholders. Check names, invariants, comments, file scope and stale asynchronous work. Run the goon.yaml checks. Use no live session actions or real config writes. Report uncovered design decisions, tests, limitations and changed files. After verification, commit only the completed phase in one dedicated commit. Use git log to identify the resulting commit on resume. No attribution lines or push.

## Appendix B — resume

For /goon wallpaper-palette read goon.yaml, SESSION_HANDOFF.md, MAP_PLAN.md and the first pending phase. Check prerequisites and baseline then dispatch with Appendix A. Record verification in the handoff before the phase commit.

## Review log

Exploration identified the four-value niri validator and Alacritty import precedence. Both are explicit gates above.

Plan review approved. Gate extraction-only code under cfg(test) while unused. Move the decode permit above both producers, retain colors by exact output identity, cover both sync_niri guards and preseed the Alacritty import for testing.

### Reference comparison

- [Matugen source](https://github.com/InioX/matugen/blob/main/src/color/color.rs) in get_scored_colors_from_image downsizes to 112×112, uses Celebi with 128 colors and then ranks. [Wallust backends](https://explosion-mental.codeberg.page/wallust/parameters/backend.html) separate reduced input from [palette construction](https://explosion-mental.codeberg.page/wallust/parameters/palette.html). Keep a similarly bounded sample and separate role checks. Our pixel sampling does not reduce initial decode cost.
- [Google extraction](https://github.com/material-foundation/material-color-utilities/blob/main/typescript/utils/image_utils.ts#L60-L95) discards transparent and partially transparent pixels. [Scoring](https://github.com/material-foundation/material-color-utilities/blob/main/typescript/score/score.ts#L56-L114) combines population across neighboring hues and rewards chroma. Adopt the circular neighborhood idea to handle gradients and reds around zero. Use a single hue histogram in place of the draft RGB bins. We need one seed and can skip multi-color clustering. RGB hue is an approximation, so review swatches.
- [color_quant 1.1](https://docs.rs/color_quant/1.1.0/color_quant/struct.NeuQuant.html) is MIT and already transitive via image and GIF. Its recommended 64+ colors require further ranking. [color-thief](https://crates.io/crates/color-thief) is MIT and provides candidates, still leaving scoring and accessible roles. [material-colors](https://docs.rs/material-colors/latest/material_colors/) is MIT/Apache-2.0 and adds a broader scheme model plus quantization dependencies. No compelling need for direct dependencies. Registry downloads alone do not prove direct adoption. Use original Rust and existing image only.
- Follow W3C [text](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) and [indicator](https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html) targets for known pairs. Review translucent backdrops separately. [Alacritty import precedence and live reload](https://alacritty.org/config-alacritty.html) require testing with the generated file present on startup.

Expert review confirmed the approach. Count neutrals in support, test periodic patterns, verify session text after rounding, share a decoder permit outside the subscription hash and separate successful export from failed intent. Phase 5 includes bounded retries for independent targets.
