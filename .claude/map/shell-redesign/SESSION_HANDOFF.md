# Shell redesign handoff

acul-shell is a Rust 2024 single executable for niri. It uses iced 0.14 and iced_exwlshell for per-output bars, popups and the application launcher. The redesign preserves the independent tray and session containers, German calendar and existing click behavior.

## Baseline and tracking

Planning started at d03f909 on master, 4,767 Rust lines and 68 tests. The only application edit during planning is a two-line comment in src/launcher.rs explaining normal iced button release behavior. All 68 tests, formatting, all-target check and strict Clippy passed. No feature or live desktop changes made. No release build or visual checks were performed for this planning pass.

Use local phase files and this handoff. The Git remote is acul009/acul-shell. No milestone assigned or GitHub items created. The gh CLI was unavailable. Preserve the earlier shell-v1 map.

## Progress

| Phase | Work | Status |
|---|---|---|
| 0 | [Configuration](MAP_PHASE_0.md) | Implemented |
| 1 | [Bar styling](MAP_PHASE_1.md) | Implemented |
| 2 | [Wallpaper accents](MAP_PHASE_2.md) | Implemented |
| 3 | [Moon](MAP_PHASE_3.md) | Implemented |
| 4 | [Calendar](MAP_PHASE_4.md) | Implemented |
| 5 | [Static constellation](MAP_PHASE_5.md) | Implemented |
| 6 | [Launcher styling](MAP_PHASE_6.md) | Implemented |
| 7 | [Optional desktop](MAP_PHASE_7.md) | Only approved niri palette sync implemented |
| 8 | [Traveling light](MAP_PHASE_8.md) | Implemented |
| 9 | [Carousel](MAP_PHASE_9.md) | Implemented |
| 10 | [Carousel motion](MAP_PHASE_10.md) | Implemented |
| 11 | [Native background](MAP_PHASE_11.md) | Implemented |

## Verification and rollout

Implementation complete. No install or restart. Cargo formatting, locked all-target check, strict Clippy, release build, CLI help and git diff --check passed. All 103 tests passed including Unix sockets and niri validation.

In isolated single-output niri, checked background and bar layers, launcher, calendar via a temporary auto-open harness, wallpaper folder reload switching blue to amber, niri reloading its generated fragment, and native background teardown. Final SVG stroke opacity optimization and late decode guard were built and tested after the preview. Two physical displays, mixed scales, renderer recovery on first-display disconnect, sustained memory use and session actions remain unverified.

The user approved live palette configuration. The validated niri config includes ~/.config/acul-shell/niri-colors.kdl after layout. The shell config has sync_niri enabled and native background disabled. Starting the rebuilt shell publishes focused-output colors. Set sync_niri to false to clear generated overrides. The calendar needs optional local coordinates for sunrise and sunset.

Leave wpaperd in charge until a separate cutover is approved. For cutover, disable its startup entry and enable the configured background directory in acul-shell for the next session. Roll back by disabling native background and restoring the wpaperd entry. Leave terminal and editor themes alone. Preserve the existing launcher click behavior.
