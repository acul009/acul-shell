# Phase 1 — Native notification service

**Prerequisites**  Start here. No earlier phase. Read AGENTS.md, the installed iced and Rust guides and MAP_PLAN.md including lifecycle contracts. Use the existing single Rust binary. One scoped commit after verification.

**Files**  Cargo.toml and Cargo.lock for zbus 5.19 (default features off, tokio on) and explicit Tokio sync/time features. src/main.rs declares the module behind cfg(test) until the UI can consume it. src/notifications.rs owns validated state, timers, messages and snapshots. src/notifications/bus.rs owns the interface, signals and connection.

## Implementation

The shell currently has only the tray client. Start with a private test harness taking an injected connection. After registering the interface at /org/freedesktop/Notifications, acquire the name explicitly.

```rust
async fn claim(bus: &zbus::Connection) -> zbus::Result<zbus::fdo::RequestNameReply> {
    bus.request_name_with_flags(
        "org.freedesktop.Notifications",
        zbus::fdo::RequestNameFlags::DoNotQueue.into(),
    ).await
}
```

1. Implement the [standard interface](https://specifications.freedesktop.org/notification/latest/protocol.html) with GetCapabilities, GetServerInformation, Notify, CloseNotification, NotificationClosed and ActionInvoked. Subscribe to disconnect/name loss before acquisition. Refuse NameTaken and back off from one to thirty seconds. Never queue or replace another owner.

2. Use one Tokio task for decisions. Bound ingress with try_send and a capacity of 64, one-shot method replies, a bounded ordered signal writer and latest-value watch snapshots of Arc data. Keep replies independent of UI consumption. Reserve signal capacity before mutations that require it, reject overload explicitly and fail a stalled connection without blocking the actor. Bound text, action pairs and hint image dimensions before copying. Suggested limits are 256 bytes for titles, 4 KiB bodies, eight actions, 256-square decoded icons and 8 MiB total. Fall back to an embedded symbol on bad image data. No arbitrary URL or local path reads. Never log client text.

3. Use private active keys of generation, nonzero u32 ID and monotonic revision plus unique bus sender. Increment new IDs, skip collisions and handle wrap. Validate live sender on replace and close. Unknown nonzero replacements start a fresh entry under the requested ID. Reject unknown closes. Replace atomically, removing previous timers, omitted fields and stale actions. Keep 64 active entries and 100 inert records with oldest-first archive eviction. Reject excess new live entries, allow replacement. On owner loss archive nontransients without actions, drop transients and invalidate old keys.

4. Use monotonic deadlines. Default 5 s, positive values in milliseconds, zero or critical stays until dismissed. Begin at presentation, or acceptance for hidden entries. Reject malformed negative values below -1. Transient entries bypass history. Emit close reasons 1 expiry, 2 dismissal, 3 caller close, 4 otherwise. ActionInvoked precedes closure unless resident. Check revision on every queued event. Implement the transition logic independently of windows.

5. Exercise two independent clients on a private dbus-run-session with a test-only explicit address and a guard against the desktop bus. Add an ignored test named notifications_private_bus and run it via dbus-run-session -- cargo test --locked notifications_private_bus -- --ignored. Keep production disconnected in this phase.

## Exit checks

| Scenario | Expected result |
|---|---|
| Two owners race | Second cannot displace first |
| Replace hovered item then old timer fires | New content survives, old actions ignored |
| Foreign close, overflow or invalid image | No existing item is corrupted |
| Stalled UI and reconnect | Replies bounded, old commands inert |

Run the table checks plus the following commands. For approved direct dependency declarations, update the root lock entry with cargo check --offline first. Review the diff for unexpected packages. Isolate sockets, settings and service endpoints for integration checks.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

Do not register on the live bus or expose UI yet. Record results and remaining manual checks in SESSION_HANDOFF.md. No live device changes, installation or push.
