# Phase 3 — Passive notification cards and live delivery

**Prerequisites**  Phases 1 and 2 verified. Read AGENTS.md, the installed iced and Rust guides and MAP_PLAN.md including lifecycle contracts. Use the existing single Rust binary. One scoped commit after verification.

**Files**  src/main.rs for subscription, window lifecycle, focus and frames. src/notifications.rs for delivery policy, src/notifications/bus.rs for runtime connection and src/notifications/toasts.rs for the stack.

## Implementation

The existing overlay takes keyboard focus. Use separate layer settings for a bounded stack. Import the same reexports as background.rs and use a live output name and nonzero height.

```rust
let settings = NewLayerShellSettings {
    layer: Layer::Overlay,
    anchor: Anchor::Top | Anchor::Right,
    size: LayerSize::px(328, height),
    exclusive_zone: Some(-1),
    output_option: OutputOption::OutputName(name),
    keyboard_interactivity: KeyboardInteractivity::None,
    namespace: Some("acul-shell-notifications".into()),
    ..Default::default()
};
```

1. Track a maximum of three visible cards, newest first. Anchor 6 px below the 36 px bar and 4 px from the edge via the layer margin. Limit interactive bounds to visible cards with SetInputRegion. Shrink or dismiss overflow into the center. Animate entry and exit with short eased slide and fade, clipped and noninteractive during exit. Use scoped Frame ticks for moving window IDs only. Application icon or fallback, plain summary, body, dismissal and action buttons stay legible on a bright wallpaper.

2. Resolve focused_output once per stack, with a separate nonblocking permit retained inside the blocking query so timeout cannot accumulate stuck workers. Fall back immediately when busy, or after a short timeout to a stable sorted live output. Ignore obsolete lookup replies. No available output means center only. Register IDs before creation. Intercept Opened, Associated, Closed, Frame, view and late events before generic bar routing. Reuse cancellation bookkeeping, detect parent loss and mismatched output IDs, release hover and close stale surfaces. Fall back to center after two seconds without presentation.

3. Normal DND suppresses ordinary popups, critical notifications may bypass it. Open menus or launcher suppress new cards and retire visible ones into history without replay. On replacement re-evaluate DND, urgency, transient and visibility. Start visible timers only once ready. Start hidden and overflow timers on acceptance, resume remaining time on mouse exit or lost surfaces. Do not expire critical or zero-timeout messages. Transient items never enter the archive. Keep action invocation and close ordered and revision-checked.

4. Only now wire production subscription to a dedicated session connection. Feed watch snapshots into iced::stream::channel and bounded commands back to the actor. On loss clear obsolete interactive state and retry without interfering with other owners. Advertise body and actions only as supported, no markup, sound or durable persistence. Run private bus tests and nested niri with a client fixture. Never claim the user's live name in tests.

## Exit checks

| Scenario | Expected result |
|---|---|
| Burst during stalled compositor | At most one stuck focus call, no bar leaks |
| Pointer between cards or typing elsewhere | Underlying application keeps focus and input |
| Replacement changes urgency during DND | Old popup disappears if now suppressed |
| Late Opened after closure or unplug | No phantom bar, timer or window |
| Exit complete | No idle frame stream |

Run the table checks plus the following commands. For approved direct dependency declarations, update the root lock entry with cargo check --offline first. Review the diff for unexpected packages. Isolate sockets, settings and service endpoints for integration checks.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

Do not reuse the full-screen menu backdrop for passive windows or display a second copy per output. Record results and remaining manual checks in SESSION_HANDOFF.md. No live device changes, installation or push.
