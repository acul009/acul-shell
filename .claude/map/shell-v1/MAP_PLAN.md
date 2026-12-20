# acul-shell v1

Reviewed plan · 2026-12-20 · local single-crate project

## Starting point

The current binary in src/main.rs prints Hello World. cargo test --locked --offline reports zero tests. Cargo.toml pins compatible series for Iced 0.14, iced_exwlshell and iced_wayland_subscriber 0.21.4, niri-ipc 26.4 and system-tray 0.8.9. Cargo.lock records exact versions. The working tree is untracked on master, with no remote. Preserve it.

src/ipc.rs, src/tray.rs, src/launcher.rs and src/launcher/ are drafts outside the module tree. They reference a missing root Message. Their code, including copied tests, has yet to compile in this project. The parser, search, launch helper, catalog, icon and MIT notice came from ../baka-launcher. Its current GUI uses Git Iced. Port behavior to released Iced instead of importing that runtime. No calculator has been copied yet.

## Target and constraints

One safe Rust 2024 executable, one Iced daemon, one shared state, one transparent top bar per connected output, at most one launcher. Clients invoke the same executable from niri shortcuts. Respect AGENTS.md, the installed Iced skill and Rust style guide. Embed fallback assets, use already installed desktop entries and system icon themes, and keep the transient control socket in XDG_RUNTIME_DIR. No installation steps or required config. No new dependencies outside the approved stack without permission. The user approved MIT-licensed fasteval 0.2.4, the exact evaluator used by Baka. https://docs.rs/crate/fasteval/latest

## Phases and ownership

Each phase builds and tests independently on top of the preceding phase. Link draft modules only once their message types exist. Keep generated Wayland actions at the daemon boundary. Keep heavyweight payloads out of cloned widget messages.

1. **Surface lifecycle and clock** · src/main.rs, src/bar.rs. Replace the stub with iced_exwlshell::daemon. Pass a single shell broadcast channel to ExWlSettings. Use StartMode::AllScreens for automatic surfaces including hotplug. Never also create bars on OutputAdded. Map window IDs to output names from the replaying shell subscription. Reconcile metadata updates, missing associations and removals. Each top layer anchors left, right and top, reserves 40 logical pixels, requests no keyboard focus and clears transparently. Center a local chrono date and HH:MM independently of side widths. Use 32 px rounded dark containers (#1e1e2e at 90%, radius 10, padding 12 horizontally, outer inset 4). Leave unoccupied sides clear. Bound side widths to avoid overlap. Test transparent gaps and input regions separately.
2. **Control and workspaces** · src/main.rs, src/ipc.rs, src/bar.rs. Parse clap before Wayland initialization. Command clients send one local datagram and exit. Bind the resident socket exactly once with ownership-safe stale recovery and cleanup. Reject concurrent owners, unknown and oversized messages. Use a stable hashable subscription identity, since Arc<UnixDatagram> fails Subscription::run_with's Hash bound. Wire quit now. Until phase 4 expose only implemented commands. Apply niri EventStream to WorkspacesState on one worker, clear stale state on disconnect and retry with bounded delay. Group by output name, sort by idx, mark is_active locally, and focus by stable ID via a separate request socket. Never show another output's workspaces during association races.
3. **Shared tray** · src/main.rs, src/bar.rs, src/tray.rs. One SNI client, initial snapshot and updates for all windows. Release locks before icon resolution. Hide passive items and empty containers. Validate ARGB dimensions, convert to RGBA, resolve themed SVG/PNG and provide a fallback. Stable order, primary and middle actions, errors visible in logs. Recover from lag and connection loss. Keep the right side tray-only. Include live DBusMenu popups on right click and primary click for menu-only apps. Anchor to the originating bar, support nested submenus, enabled and visible states, separators, toggles, keyboard navigation, Escape and outside dismissal. Notify the app on open. Reconcile live updates by item ID, prune removed branches and reject stale actions. Close on output or item loss. Validate mixed scales and edge placement.
4. **Launcher and commands** · src/main.rs, src/ipc.rs, src/launcher.rs, src/launcher/{catalog,entry,launch,search}.rs, application.svg and LICENSE. Enable show launcher, hide launcher and toggle launcher. Choose the focused workspace's output name at invocation, fall back to a focused-output query when unresolved, handle no outputs. Open a single keyboard-exclusive overlay on that named output with no reserved space. Focus search upon opening. Keep launcher and bar IDs distinct. Close only the overlay on Escape, dismissal, successful launch or output loss. Reject stale scan and focus replies by request/window identity. Reuse Baka's search ordering, fixed defaults, icon grid and direct process launching. Keep scans off the UI thread, reap children and surface errors. Enter opens the first match. Test rapid toggles, focus restoration and multi-display removal.
5. **Calculator and release checks** · src/launcher/calculator.rs, src/launcher.rs, src/main.rs, Cargo.toml, Cargo.lock. Add fasteval 0.2.4 and copy ../baka-launcher/model/src/calculator.rs and its tests. Evaluate before searching. Valid calculations replace app results. Invalid input returns to search. Clicking the result requests a clipboard write and stays open. Enter writes then dismisses the overlay. Keep clipboard support enabled. Iced 0.14 write returns Task<T> without a success event, so sequence dismissal with Task::chain and avoid false success feedback. Verify by pasting elsewhere. Finish with the full regression matrix.
### Live menu contract for phase 3

Add src/tray/menu.rs. Use one scrollable popup with navigable submenu levels. Open immediately from the press with IcedNewPopupSettings::new and the originating bar ID and local anchor. The runtime captures the input serial for the grab (iced_exwlshell 0.21.4 window.rs:1201). Never delay creation for a bus reply. Display loading or unavailable state while waiting. Close the popup before opening the launcher in phase 4.

Key an open session by window ID, tray address and object path. Maintain a recursive tree with an ID path for navigation. Guard actions by session and current tree generation, checking enabled and visible ancestors. Reject clicks on superseded revisions. On an update retain the nearest valid selection and truncate disappeared levels. End the session on removal, dismissal, service loss or output loss.

The system-tray 0.8.9 cache can replace a full menu with a subtree (client.rs:638–661, data.rs:63–70). Its diff helper handles ordered top-level updates only (data.rs:118–125). Per user direction, retain the comment in src/tray.rs and use only system-tray. Call about_to_show_menuitem and follow Menu and MenuDiff events, recover lag from items(). Record any stale nested entries or lost siblings for later investigation.

Test nested and out-of-order property changes, partial layout signals, lag, removal during refresh, disabled or disappearing actions, stale replies and menu-only icons. Exercise Escape and outside dismissal on the secondary display, then show the launcher over an open menu and verify both bars survive.

## Dependency order and verification

Execute 1 → 2 → 3 → 4 → 5 serially because edits converge in main.rs. Tray and launcher share only the daemon foundation. Each step runs cargo fmt --check, cargo check --locked --all-targets, cargo test --locked and cargo clippy --locked --all-targets. Confirm new tests actually run. Unit-test output routing, clock formatting with fixed input, workspace grouping and focus IDs, command parsing and socket ownership in temporary directories, icon conversion, launcher transitions and calculator fallback. Exercise multiple views from the same model to catch duplicate subscriptions.

Use an isolated niri session and session bus for manual validation. Check two outputs with different scales, different active workspaces, asymmetric widths, hotplug, reconnect, one bar per display and the 40 px exclusive zone. Check time rollover, tray registration/removal and activation, keyboard-only launch and calculator paste. Check missing services and duplicate daemon startup. Verify normal quit and restart. Record actual results separately from untested cases. Do not edit the user's niri config.

## Exclusions

No configurable pins, settings, notifications, extra right-side indicators, legacy XEmbed bridge, lock screen or wallpaper service. Keep scope to v1. No README or AGENTS.md edits. No GitHub tracking assumed.

## TODO before dispatch

- [x] Record user scope decisions and complete MAP critiques and cross-reference audit.
- [x] Re-read AGENTS.md, ~/.codex/guides/RUST_STYLE.md and ~/.codex/skills/iced/SKILL.md.
- [x] Check git status and verify draft paths, Baka sources, lockfile versions and installed API names.
- [x] Confirm latest handoff, phase prerequisites and baseline test counts.

## Appendix A · Phase dispatch prompt

> Read AGENTS.md, the installed Rust and Iced guidance, .claude/map/shell-v1/MAP_PLAN.md, SESSION_HANDOFF.md and your assigned MAP_PHASE_N.md in that order. Verify paths against the working tree. Implement only that phase. Preserve user edits. Run the phase's documented checks and isolated smoke tests. Avoid changing live session settings, external publishing or adding unauthorized dependencies. Use safe Rust, explicit errors and simple concrete state. Review names, unexpected wildcard arms, unwraps, duplicate subscriptions, stale comments, obsolete compatibility code and placeholders. Do not commit or push unless asked. Report changed paths, tests actually run, failures and remaining risks. Stop and report any uncovered decision that materially changes scope or needs permission.

## Appendix B · Resume

On /goon shell-v1 read goon.yaml and SESSION_HANDOFF.md, then the master plan and first pending phase. Verify prerequisites and working tree, use Appendix A and update the handoff after verification.

## Critique resolution log

- Exploration identified automatic hotplug, socket subscription identity, disconnected modules and clipboard API differences. Incorporated in phases 1, 2, 4 and 5.
- User approved fasteval and requested dynamic tray menus.
- Review 1 — addressed subtree replacement, incomplete diffs, input serial timing, menu lifecycle and live test coverage in the phase 3 contract, subject to the later user decision below.
- FOSS comparison — Baka launcher.rs:215–243,630 and launcher/tests.rs:101–276,555–674 motivate visible-index and busy guards, off-thread spawn, retry and focus on failure, stale completion protection, long-label tests and press-only submission in phases 4–5. Keep the resident daemon alive at zero outputs, unlike ../exwlshelleventloop/iced_examples/multi_window/src/main.rs:114–141. Its workspace_bar/src/main.rs:32–43,101–104 uses only the active display. Our windows retain their output identities. Adapt input_regions/src/main.rs:43–58 to 0.21.4 SetInputRegion { id, callback } for click-through gaps. Phase 1 measures actual logical container bounds per view. Recompute on resize, scale and changes to side groups in phases 2–3. Avoid duplicating key press and release handlers from application_launcher/src/main.rs:145–167.
- Expert review — subscribe to client events before taking snapshots. Bound calls, cancel on close and avoid icon reloads on menu changes. Expire unconfirmed popup creation and test keyboard delivery. Check launcher placement after hotplug. Use logical input coordinates even when the region API exposes physical sizes. Cover 125% and 200% in phases 1, 3 and 4.
- Scope decision — user deferred direct zbus and full refresh work. Live menus use best-effort system-tray updates. Keep the limitation documented in code.
- Cross-reference audit — phases 1–5 each include implementation steps, checks and boundaries. Phase 3 owns popup dismissal and phase 4 wires it to launcher opening. Full layout recovery is explicitly deferred. No unresolved phase dependency gaps.
