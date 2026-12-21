# System controls for acul-shell

## Starting point and design

At 60b2d7b this single Rust 2024 binary uses iced 0.14, iced_exwlshell, Tokio and a niri IPC client. src/main.rs owns one exclusive menu on a named output and routes typed child messages by window ID. src/bar.rs measures the tray and uses TRAY_END for both input and popups. src/tray.rs demonstrates reconnecting listeners. No shell notification server, volume controls or network observer exist. The user's session had no notification owner at inspection. Always check at runtime.

Keep the clock fixed at center. On the right show [tray] [sound · Ethernet · bell] [power]. Monochrome icons share a compact rounded island. Each opens its own dark translucent menu beneath the corresponding button with the calendar gap. Use the existing palette and optional stars only in the empty notification center. Handle absence gracefully and avoid invisible click targets. Audio and network use system services. Notifications run inside this binary and vanish at exit.

## Constraints and sequencing

Use AGENTS.md, installed iced skill and Rust guides. No unsafe, database, new daemon, installer or unapproved crates. User approved direct zbus, pactl as an optional runtime tool and NetworkManager over D-Bus. User approved direct serde_json for pactl JSON in phase 4. Keep approved dependencies explicit. Validate external data at ingestion with private types (`smart-constructor-newtype`). Give each feature its own state and typed messages. No blocking in views, network fetches for icons or per-frame processes. No playback, Wi-Fi, network editing, persistent history, tray redesign or changes to dotfiles. Each phase builds independently and gets a local commit. Serialize shared wiring in numerical order.

1. **Notification service** — Cargo.toml, Cargo.lock, src/main.rs, src/notifications.rs and src/notifications/bus.rs. Own org.freedesktop.Notifications on the session bus only while ready. Use zbus 5.19 with Tokio, explicit DoNotQueue and no replacement. Retry boundedly on disconnect or conflict. One bounded actor serializes requests, nonzero IDs, atomic replacement, expiry, user actions, close signals, transient and resident hints. Expose read-only snapshots and a typed command sender. Never carry raw replies through Clone + Debug shell events. Advertise only working capabilities. Limit text, images and retained entries, redact logs. Unit and private bus tests.
2. **Controls and notification center** — src/bar.rs, src/main.rs, src/controls.rs, embedded SVGs, src/notifications.rs and src/notifications/center.rs. Depends on 1. Initially show only bell, extend the same measured geometry in 4 and 5. Update tray offset, hit regions, scrolling, popup anchors and tests together. Preserve session island, 36 px height and centered clock. Group recent messages by application, show unread dot, allow dismissal, clear all, explicit actions and DND. Read only on successful visible open. Expired history is inert. Do not retain transient messages after close.
3. **Notification popups** — src/notifications/toasts.rs, src/notifications.rs, src/main.rs (reuse focused_output). Depends on 2. Bounded animated stack on focused output with deterministic fallback. No keyboard capture or full-screen input. Separate ownership and lifecycle from menu and bars. Pause positive/default expiry on hover, honor zero timeout and critical urgency. DND suppresses ordinary popups and keeps history. Avoid covering open menus. Handle late replies, hotplug and renderer loss. Stop animation timers at rest.
4. **Sound** — Cargo.toml, Cargo.lock, src/sound.rs, src/sound/backend.rs, src/controls.rs, src/bar.rs, src/main.rs and SVGs. Depends on 2. Use pactl with explicit arguments and bounded async processes. Read sink and real microphone defaults, display volume and mute, change output, support wheel, middle-click mute, sliders and microphone mute/volume. Coalesce writes, refresh on external changes, tolerate absent tools and restart. No shell interpolation. Validate against fixtures and a fake process.
5. **Wired network** — src/network.rs, src/network/backend.rs, src/controls.rs, src/bar.rs, src/main.rs and SVGs. Depends on 2 and follows 4 for final ordering. NetworkManager system bus, Ethernet only. Show connected, disconnected or unavailable, selected interface, IP, link speed and menu-only RX/TX rates. Copy address on click. Track object replacement, multiple links, counters and restart. Never equate carrier with Internet reachability.
6. **Integration and recovery** — tests next to affected modules and this handoff. Depends on 1–5. Verify menu cancellation, geometry on narrow and wide displays, focus safety, DND and actions, bus contention, hotplug, reconnect and bounded idle work in isolation. Record what was simulated and what was observed.

## Lifecycle contracts

Phase 1 runs only on an injected private bus in tests. Phase 2 exposes the bell and history with fixtures and an honest unavailable state. Enable ordinary name acquisition only in phase 3 with working delivery. Register the object first, request the name without queuing or replacing, then announce readiness. On name loss invalidate the generation, retire active items, keep only inert nontransient history and reconnect with capped backoff. Use immediate bounded admission before waiting on method replies. UI commands, pending focus lookups, timers and actions carry service generation, ID and revision. Replacement changes revision, resets hover and invalidates outstanding work. Test stale actions after reconnect and a hovered replacement.

Phase 4 targets an immutable device name and direction plus snapshot generation. Drop stale queued writes on default change, disappearance or reconnect. Refresh authoritative state after writes. Phase 5 reads /sys/class/net/<interface>/statistics/{rx_bytes,tx_bytes} for the validated Ethernet interface in a worker only while visible. Use actual monotonic time, discard zero intervals and reset baselines on identity changes, reopen, read failure or decreasing counters.

## Reference decisions

- [Protocol](https://specifications.freedesktop.org/notification/latest/protocol.html), [hints](https://specifications.freedesktop.org/notification/latest/hints.html) and [urgency](https://specifications.freedesktop.org/notification/latest/urgency-levels.html) govern ID, expiry and action semantics. Follow [mako replacement](https://github.com/emersion/mako/blob/d87aa6fe266f76248784eb024db9ae8584ea4a86/dbus/xdg.c#L107-L131) and [timer reset](https://github.com/emersion/mako/blob/d87aa6fe266f76248784eb024db9ae8584ea4a86/dbus/xdg.c#L379-L409). Validate before swapping, drop omitted hints and actions, no closure event on replacement. Return the requested nonzero replacement ID, allocating an unused one for zero. Reject a foreign live ID.
- [SwayNC](https://github.com/ErikReider/SwayNotificationCenter/blob/25044b7ba9880df4e443385516a7aabe8868e953/src/notiDaemon/notiDaemon.vala#L248-L260) removes the old popup on a center-only replacement. Reapply DND, urgency and transient rules every time.
- [Waybar audio](https://github.com/Alexays/Waybar/blob/5be86bc23f09cb9ae8d73cff5c56aa50c669e1cc/src/util/audio_backend.cpp#L205-L225) informs refreshes after default, sink and source events. Use one supervised [pactl](https://man.archlinux.org/man/pactl.1.en) subscription and at most one snapshot in flight plus a dirty bit.
- [Waybar networking](https://github.com/Alexays/Waybar/blob/5be86bc23f09cb9ae8d73cff5c56aa50c669e1cc/src/modules/network.cpp#L385-L405) separates sampling from refreshes. Only periodic ticks may consume deltas. Read [device state](https://networkmanager.pages.freedesktop.org/NetworkManager/NetworkManager/gdbus-org.freedesktop.NetworkManager.Device.html), [speed](https://networkmanager.pages.freedesktop.org/NetworkManager/NetworkManager/gdbus-org.freedesktop.NetworkManager.Device.Wired.html) and [addresses](https://networkmanager.pages.freedesktop.org/NetworkManager/NetworkManager/gdbus-org.freedesktop.NetworkManager.IP4Config.html) from NetworkManager.

## Resource and race policy

Use independent budgets of 64 active items, 100 inactive history entries and 8 MiB decoded icon data overall. Validate before allocating. Reject excess creations with a D-Bus limits error, still allow replacement, evict oldest inactive history first and use a fallback icon if needed. No unbounded signal tasks. Keep replies independent of UI speed with a latest-value watch channel and shared snapshots. Client operations require the original unique sender. A monotonically increasing service-wide revision plus connection generation protects against ID reuse.

Visible timers start on presentation. Center-only, suppressed or overflow items start on acceptance. Give pending surfaces two seconds to appear before switching to center-only. Never replay suppressed notifications on reopening. Resume hover timers on loss. Resolve niri focus once per stack with a permit held inside the blocking call even after timeout. Fall back immediately when busy. Audio identity epochs change independently of refresh serials, so self-generated events cannot erase the last slider intent.

## Testing

Use pure reducers and fixtures, private dbus-run-session, temporary XDG roots, fake pactl and a private NetworkManager test service. Use nested niri for input and surface tests. Never claim the live session name, alter a physical device or install anything. Run the checklist in Appendix A per phase.

## TODO before dispatch

- [ ] Read current AGENTS.md, iced skill, Rust guides and handoff. Check the working tree for unrelated edits.
- [ ] Recheck Cargo features, zbus API, pactl capabilities, notification specification, NetworkManager properties and every symbol referenced by the phase.
- [ ] Confirm allowed dependencies and isolate test bus, shell socket, settings, exports and output targets.

## Appendix A — dispatch prompt

Read AGENTS.md, ~/.codex/skills/iced/SKILL.md, ~/.codex/guides/{RUST_STYLE,ICED,OPAQUE,PUSH_STATE_DOWN}.md, MAP_PLAN.md, SESSION_HANDOFF.md and the assigned MAP_PHASE_N.md in order. Check for local instructions and feedback. Implement only that phase. Keep existing edits. Use child-owned iced state, explicit events and validated types. Self-review names, stale IDs, wildcard arms, unchecked unwraps, comments, idle costs and cancellation. Avoid trait frameworks for closed choices, compatibility shims, placeholder macros and attribution lines. Stop and report real uncovered design decisions or missing approvals. Run cargo fmt --check, cargo check --locked --all-targets, cargo test --locked --all-targets, cargo clippy --locked --all-targets -- -D warnings and git diff --check. Run ignored tests in isolation where supported and cargo build --locked --release at integration. Do not run live device changes, replace a daemon, deploy, push or edit README.md. Report files, tests, limitations and decisions. Coordinator verifies and commits just the phase and its handoff update.

## Appendix B — resume

Use /goon system-controls. Read goon.yaml, SESSION_HANDOFF.md and this plan. Select the first pending numbered phase whose dependencies passed, verify the dispatch checklist, then use Appendix A and its phase document. Keep tracking local. Update the handoff after verification. Use /handoff at session end.

## Critique resolution log

Draft based on source exploration. Separate passive popup lifecycle and shared bar geometry are explicit requirements.

Round 1 — Gate live delivery until phase 3, bound admission and identify revisions. Specify sound target identity and Linux rate counters. Add regression cases for each.

Round 2 — Reviewer approved the revised plan. FOSS comparison added replacement visibility, supervised audio refresh and tick-only byte sampling.

Expert pass — Added bounded focus work, separate retention budgets, delivery-aware expiry, sender checks, watch snapshots and device epochs. Phase 6 exercises stalls and event bursts.

## Integration results

All 156 tests passed including ignored checks. A busy focus permit rejected 100 requests in the model. Tray tests cover 640 and 1280 logical pixels and resetting the scroll offset. Formatting, check, strict Clippy, release build and CLI help passed.

Nested niri used a private bus and fake audio. Previews covered grouped history, DND, clear, audio and unavailable Ethernet. During a 32-message burst the passive layer reported no keyboard interactivity. RSS measured 89,008 KiB during delivery and 89,104 KiB after expiry. The layer disappeared and CPU ticks stayed unchanged over two idle seconds. The shell exited on quit. No pactl process remained at follow-up. Separate read-only queries found two outputs, a microphone and a 1 Gbit/s wired link.

Remaining manual checks include physical monitor hotplug, click-through and keyboard focus with another client, wallpaper contrast across displays and live audio device changes. No real stalled compositor or prolonged bus backpressure was injected.
