# Phase 4 · Focused Baka launcher

Prerequisite — Phase 3 passes its checks. Read AGENTS.md, the Iced skill and the master plan.

## Goal and changes

Edit src/main.rs, src/ipc.rs and src/launcher.rs. Link src/launcher/{catalog,entry,launch,search}.rs, preserving application.svg and LICENSE in that directory. Fix integration and tests in those files where needed. Keep the existing Iced 0.14 dependency. Exit when the same binary controls one searchable app grid that opens on the focused output and dismisses without affecting the bars.

1. Extend the phase 2 quit command with show launcher, hide launcher and toggle launcher. Use the existing clap shapes in the draft. Use explicit idempotent show/hide and a toggle that also cancels a pending open. Close a tray popup first. Resolve the name of the focused workspace's output on invocation. When unresolved query niri Request::FocusedOutput off-thread and ignore obsolete responses. With no available output, stay closed. Supply this example binding in handoff notes only.

```kdl
Mod+Space repeat=false { spawn "acul-shell" "toggle" "launcher"; }
```

2. Replace the stub launcher view route with an overlay identified by a fresh window ID. Use the generated NewLayerShell action with the following fields. Center the existing bounded grid on a transparent backdrop. Only this overlay grabs the keyboard.

```rust
let settings = NewLayerShellSettings {
    output_option: OutputOption::OutputName(name),
    anchor: Anchor::all(),
    size: LayerSize::FILL,
    layer: Layer::Overlay,
    keyboard_interactivity: KeyboardInteractivity::Exclusive,
    exclusive_zone: Some(-1),
    ..Default::default()
};
```

3. Confirm WindowOutputChanged against the requested name and close a misrouted overlay on removal. Focus the search field on open, dismiss on Escape, backdrop click, focus loss or successful launch. Use iced::window::close(id) for this window. Keep the daemon alive. Avoid handling both key press and release.
4. Adapt Launcher::load and loaded to the root update. Use a single scan per opening. Reject stale window IDs before applying results. Keep large payloads out of repeated widget clones. Preserve Baka's fixed ordering, embedded fallback icon and direct argv launch. Replace the synchronous open path with visible-index validation, a busy guard and tokio::task::spawn_blocking. Reap children without blocking. Restore search focus and error text on failure. Port Baka's behavioral tests in ../baka-launcher/src/launcher/tests.rs:101–276. No pin persistence or calculator yet.

| Spot check | Expected |
|---|---|
| Show twice, hide twice | One overlay then none |
| Toggle while scan or focus lookup runs | Obsolete results discarded |
| Menu on A, launcher requested on B | Menu closes, keyboard goes to B, both bars survive |
| Enter twice on one match | One launch |
| Missing executable, no match, very long label | Recoverable UI, no unrelated launch or overflow |
| Unplug target, Escape or click backdrop | Overlay closes, previous focus restored |

## Verification

Run these from the project root and record test counts and failures. Run the spot checks in an isolated niri session, reporting any untested cases.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets
```
