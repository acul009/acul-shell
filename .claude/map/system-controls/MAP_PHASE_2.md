# Phase 2 — Bell, grouped history and controls island

**Prerequisites**  Phase 1 verified. The bus adapter remains test-only. Read AGENTS.md, the installed iced and Rust guides and MAP_PLAN.md including lifecycle contracts. Use the existing single Rust binary. One scoped commit after verification.

**Files**  src/bar.rs for the right-hand row, region, icon_x and tests. src/controls.rs for a single layout and button description. src/controls/bell.svg embedded with include_bytes!. src/notifications.rs and src/notifications/center.rs for view state. src/main.rs for Content, Menu, Message, open_menu, subscription, update and view.

## Implementation

Replace the fixed offset with one calculation for the rendered controls. Initially one button. Use 24 px targets, 4 px gaps, 4 px padding and existing 20 px artwork. In src/bar.rs the old expression and its replacement are

```rust
// Before: const TRAY_END: i32 = INSET + BOX_SIZE + GAP;
const fn tray_end(count: i32) -> i32 {
    let width = 2 * PADDING + count * CONTENT_SIZE + (count - 1) * GAP;
    INSET + BOX_SIZE + GAP + width + GAP
}
```

1. Use the same positive button count for row, tray offset and hit tests. Keep the 32 px power button at the right edge, then the controls island to its left and the shrinkable scrollable tray before it. Give the island its own input rectangle. Update both State::measure and State::icon_x including scroll. Suppress the tray first when space runs out. Measure or derive actual clipped rectangles on narrow outputs. Do not shift the middle clock or reserve extra vertical space.

2. Expose shared notification snapshots outside the popup, with an unavailable initial state until phase 3. Use a typed sender and window-keyed child messages. Follow the session popup lifecycle, Escape, cancellation, timeout, outside click, output association and focus loss. Clamp the panel to the parent output beneath its button at bar::HEIGHT + 6. Use PANEL at 92%, rounded 14 px corners, 14 px padding and existing stars::view(settings.stars) for the empty state only.

3. Display newest groups first with plain text, timestamp and bounded icons. Provide scroll for long lists, dismissal, clear all, explicit named/default actions and session-local DND. Surface DND and unread state independently. Commands carry exact active keys, and clear-all targets only displayed snapshot records. Acknowledge read state only after the matching center has opened and been associated, including incoming visible records. Keep historical items inert and remove transient items on close. Test through a local sender and fixtures.

4. Keep service handlers that have no production consumer behind cfg(test). Promote only code used by the UI. Ensure no warnings or dead-code allowances are needed.

## Exit checks

| Scenario | Expected result |
|---|---|
| 1280 px output, 62 px tray, one bell | Original 1184/1214 anchors become 1148/1178, 30 px scroll brings second to 1148 |
| No tray, popup cancelled before Opened | Bell still operable, unread state unchanged |
| Old action or new arrival during clear | Replacement and newer messages survive |
| Empty center and stars disabled | No star timer |

Run the table checks plus the following commands. For approved direct dependency declarations, update the root lock entry with cargo check --offline first. Review the diff for unexpected packages. Isolate sockets, settings and service endpoints for integration checks.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

Do not claim the session bus or add inert audio and network buttons. Record results and remaining manual checks in SESSION_HANDOFF.md. No live device changes, installation or push.
