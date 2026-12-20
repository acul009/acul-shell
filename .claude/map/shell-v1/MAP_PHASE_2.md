# Phase 2 · Commands and niri workspaces

Prerequisite — Phase 1 passes its checks. Read AGENTS.md, the Iced skill and the master plan.

## Goal and changes

Make quit and workspace switching functional without requiring other modules. Edit src/main.rs, src/ipc.rs and src/bar.rs. No desktop config edits.

1. Link ipc and parse Cli with clap::Parser before Wayland startup. Keep only the working quit path public this phase. Give a clear nonzero error when the resident process is absent. Bind a datagram socket in XDG_RUNTIME_DIR, reject missing runtime directory and guard singleton ownership with an exclusive File::try_lock on a private stable runtime lock file. Hold it throughout bind, stale recovery and cleanup. Only unlink stale socket nodes and only clean up an owned path. Reject truncated or unknown payloads. Test two concurrent starters and an ordinary file occupying the path.
2. The draft listens on an Arc<UnixDatagram> which lacks Hash. Give Subscription::run_with a stable identity by hashing the path only on a wrapper that also holds the bound Arc. Adapt the builder from the original argument to the following shape.

```rust
pub struct Listener {
    path: std::path::PathBuf,
    socket: std::sync::Arc<std::os::unix::net::UnixDatagram>,
}
impl std::hash::Hash for Listener {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        std::hash::Hash::hash(&self.path, state);
    }
}
```

Derive Clone on Listener. Retain the lock and path cleanup guard separately in daemon state. Use one listener, wake or terminate its worker on shutdown and keep work off the UI thread.
3. Replace one-shot workspace reads with a bounded reconnect loop around Socket::connect, Request::EventStream and WorkspacesState::apply. Clear stale state on loss and stop on receiver drop. Publish only changed workspace snapshots. Route by output name and sort by idx. Use is_active for local highlighting and retain is_focused for targeting. Send Action::FocusWorkspace via WorkspaceReferenceArg::Id on a separate socket. Surface errors without blocking the bar.
4. Update left input regions on workspace count changes. Add tests for grouping, ordering, stable IDs, command parsing and socket cleanup. Leave tray and launcher disconnected.

| Spot check | Expected |
|---|---|
| Two screens both have workspace 1 | Each shows only its local active set |
| Reorder then click a workspace | Correct stable ID focused |
| Duplicate start, stale socket, invalid datagram | One owner, safe recovery, no accidental commands |
| IPC disconnect then reconnect | Clock continues, stale groups clear, fresh groups return |
| acul-shell quit | Daemon exits and releases socket |

## Verification

Run these from the project root and record test counts and failures. Run the spot checks in an isolated niri session, reporting any untested cases.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets
```
