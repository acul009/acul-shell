# Phase 1 · Resident bars and local clock

Prerequisite — Review AGENTS.md, the Iced skill and the master plan. Preserve all untracked sources.

## Goal and changes

Replace the Hello World entry point in src/main.rs with a resident iced_exwlshell::daemon. Create src/bar.rs for bar layout, time formatting and tests. Leave the unrelated drafts disconnected. The exit criterion is exactly one correctly reserved transparent bar per connected output, including after reconnect.

1. Replace the stub with a fallible entry point. Build an ExWlSettings with a shell::channel() sender, keep its receiver in state and subscribe through listen(). Adopt the installed iced_exwlshell 0.21.4 README daemon example, including #[to_exwlshell_message]. Keep the default clipboard worker. Use this layer configuration from iced_exwlshell::settings and reexport.

```rust
let layer_settings = LayerShellSettings {
    start_mode: StartMode::AllScreens,
    size: LayerSize::fill_width(40),
    exclusive_zone: 40,
    anchor: Anchor::Top | Anchor::Left | Anchor::Right,
    keyboard_interactivity: KeyboardInteractivity::None,
    ..Default::default()
};
```

2. Use one window-aware view and one shared clock subscription. Maintain a map keyed by iced::window::Id to optional output name, handle replay, reassociation and Closed idempotently. Keep the daemon alive with zero windows. The runtime creates bars automatically. Do not duplicate them on OutputAdded. Render only the clock until a bar has an output name.
3. Clear transparently via daemon style. Implement the center and two bounded sides in logical units using a centered stack or equal side slots. Use chrono::Local::now().format("%a, %b %d  %H:%M").to_string(), update on minute changes and handle suspend. Center remains fixed even with unequal sides. Use a dark #1e1e2e background at 90%, 32 high, radius 10, horizontal padding 12 and 4 outer inset.
4. Calculate occupied logical rectangles per window from actual layout, e.g. sensor on_show/on_resize and known alignment. Send SetInputRegion { id, callback } when they change. Add occupied rectangles only. Do not multiply by output scale. Recompute on geometry changes and when side groups are added. Unit-test centering and output reassociation. No new dependencies or configuration.

| Spot check | Expected |
|---|---|
| Two outputs, unplug both, reconnect one | 2 → 0 → 1 bars, process stays alive |
| Fixed local 09:07 and minute rollover | Padded time, exactly one clock update per change |
| 100%, 125%, 200% | Gaps pass input, 40 logical pixels reserved, no keyboard grab |

## Verification

Run these from the project root and record test counts and failures. Run the spot checks in an isolated niri session, reporting any untested cases.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets
```
