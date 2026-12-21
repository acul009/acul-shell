# Phase 6 — Integration and recovery

**Prerequisites**  Phases 1 through 5 compiled and tested. Read AGENTS.md, the installed iced and Rust guides and MAP_PLAN.md including lifecycle contracts. Use the existing single Rust binary. One scoped commit after verification.

**Files**  src/main.rs and src/bar.rs test modules, src/notifications.rs and its bus, center and toasts modules, src/sound/backend.rs, src/network/backend.rs, MAP_PLAN.md verification notes and SESSION_HANDOFF.md.

## Implementation

Extend the existing tray regression using the final island width and the current 1280 px fixture. Keep the existing session and calendar regression cases.

```rust
// Before controls, the first two anchors were 1184 and 1214.
assert_eq!(state.icon_x(0), Some(1092));
assert_eq!(state.icon_x(1), Some(1122));
let scrolled = State { offset: 30., ..state };
assert_eq!(scrolled.icon_x(1), Some(1092));
```

1. Exercise all menu and toast races against the existing Shell test helpers. Cover narrow and normal widths, empty and overflowing tray, right-aligned session action, outside click, Escape, cancellation before opening, stale completions and loss of the parent. Verify disabled stars and stable center.

2. Run isolated clients on a private session bus, fake NetworkManager with injected system connection and fake pactl. Ensure test processes cannot see real credentials or issue desktop writes. Verify owner contention, DND replacement, resident actions, hostile inputs, no duplicate close and actor backpressure. Inject stalled focus and delay UI consumption. Reconnect audio and network during changes. Assert bounded tasks and no feedback loops.

3. Use a temporary XDG_RUNTIME_DIR, XDG_CONFIG_HOME and XDG_STATE_HOME, private D-Bus and nested niri. Ensure the shell uses only test backends, empty temporary exports and a unique IPC path. Verify keyboard focus in another client while cards appear, click-through gaps, menu alignment, dark and bright wallpapers, animated dismissal and no frame subscription after settling. Test physical hotplug only if explicitly available. Distinguish model and visual checks.

4. Run cargo build --locked --release and target/release/acul-shell --help. Record idle and burst measurements, surviving processes and tests skipped. Update handoff with phase outcomes and outstanding manual verification.

## Exit checks

| Scenario | Expected result |
|---|---|
| 64 active requests and one extra | Bound holds, existing items replaceable |
| 100 consecutive focus requests during stall | One worker retained, immediate fallback |
| Repeated close and output loss | No orphan windows, listeners or hover pauses |
| Missing pactl, then restored | Shell and unrelated controls unaffected |
| Signal bursts between samples | Rates use only sample ticks |
| No active popup animations | No toast ticks or network rate reads |

Run the table checks plus the following commands. For approved direct dependency declarations, update the root lock entry with cargo check --offline first. Review the diff for unexpected packages. Isolate sockets, settings and service endpoints for integration checks.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

No new product scope, live desktop reconfiguration, benchmarks against private messages or destructive action tests. Record results and remaining manual checks in SESSION_HANDOFF.md. No live device changes, installation or push.
