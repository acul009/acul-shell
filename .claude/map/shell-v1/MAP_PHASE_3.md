# Phase 3 · Tray and live context menus

Prerequisite — Phase 2 passes its checks. Read AGENTS.md, the Iced skill and the master plan.

## Goal and changes

Edit src/main.rs, src/bar.rs and src/tray.rs. Add src/tray/menu.rs. Keep the cache caveat in src/tray.rs. Add no dependencies. Never add GTK or another service.

1. Connect the draft to one Tokio-backed system_tray::client::Client. Subscribe before taking a snapshot. Replace the discarded recv result with handling for Add, Remove, Update, Lagged and Closed. Take short locked snapshots, resolve icon files outside the lock and reuse unchanged handles. Hide passive items, keep stable order, omit empty containers, update logical input bounds. Test invalid dimensions, ARGB to RGBA and missing icon fallback. Keep the right side tray-only. Primary and middle buttons send Default and Secondary. Menu-only primary presses and all supported right presses open the menu.
2. On the press, use the originating bar ID and local logical icon rectangle to send the generated NewPopUp action immediately. Adapt the installed example to the following settings, where x and y are logical integer offsets.

```rust
let settings = iced_exwlshell::actions::IcedNewPopupSettings::new(
    parent, PixelSize::px(280, 360), Position::new(x, y), PixelSize::px(20, 20)
);
```

Keep position constraints and bound size to available space. Create one scrollable popup with navigable submenu levels. The runtime captures the input serial during creation. Never await D-Bus first. Clear unconfirmed opens on timeout, and close on parent loss, dismissal, app removal, menu path change or disconnect. Track window ID separately from bars.
3. Track the open session by popup ID, service address and menu path. Keep a tree, navigation path, selected ID and generation. Call Client::about_to_show_menuitem with 0 for root and the item ID on submenu entry. Bound calls, show unavailable state on failure and ignore late completions. Use the existing subscription to follow UpdateEvent::Menu and MenuDiff. Read the updated client snapshot on changes or lag. The client already applies diffs. Do not apply twice. No direct zbus or full layout workaround.
4. The crate's cache may substitute a subtree for the root and miss nested properties. Reject outdated sessions and revisions. Never refresh icons on menu-only events. Preserve selection by ID, truncate lost branches and avoid firing a replaced row. Render separators, check and radio states, hidden and disabled entries. Skip invalid targets during press-only keyboard navigation. Provide Back, arrows, Enter and Escape. Recheck the entire path before sending ActivateRequest::MenuItem { address, menu_path, submenu_id }. Close on successful selection. Handle errors without shutting down the daemon.
5. Test the reducer with synthetic trees and delayed replies. Exercise a controllable app on an isolated bus and niri, including popup focus from a non-keyboard-interactive bar. Do not start a second tray watcher on the user's session.

| Spot check | Expected |
|---|---|
| Play becomes Pause while open | Label changes in place, no popup recreation |
| Submenu property burst, out-of-order signals, partial layout | Reflect available cache, record missing siblings or stale toggles for follow-up |
| Disabled row, disappeared parent, late response after reopen | No stale activation, path repaired |
| Menu-only icon on secondary display near edge | Primary opens on correct output, navigation and dismissal work |
| Escape, outside click, display removal, app exit | Popup and subscriptions clear, surviving bar remains |
| Slow bus or failed popup creation | UI responsive, pending state expires |

## Verification

Run these from the project root and record test counts and failures. Run the spot checks in an isolated niri session, reporting any untested cases.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets
```
