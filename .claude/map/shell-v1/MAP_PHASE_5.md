# Phase 5 · Calculator and v1 release checks

Prerequisite — Phase 4 passes its checks. Read AGENTS.md, the Iced skill and the master plan.

## Goal and changes

The user approved fasteval 0.2.4. Add it with cargo add fasteval@0.2.4, updating Cargo.toml and Cargo.lock. Copy ../baka-launcher/model/src/calculator.rs into src/launcher/calculator.rs, keeping its MIT attribution and tests. Edit src/launcher.rs and src/main.rs. Keep the single executable and avoid any dependency on the sibling checkout at runtime.

1. Replace unconditional application search with calculator-first evaluation on query change. Preserve the result across asynchronous catalog completion. Invalid expressions return to normal search. Never submit stale application indices while a result is visible. Use the original pure function.

```rust
pub fn evaluate(query: &str) -> Option<String> {
    fasteval::ez_eval(query, &mut fasteval::EmptyNamespace)
        .ok()
        .map(|value| value.to_string())
}
```

2. Show the formatted result as a copyable button. Click requests a write and keeps focus. Enter writes then requests dismissal for the current overlay ID. Introduce CloseLauncher(iced::window::Id) in this phase and validate it on receipt. Unlike Baka's Git Iced, 0.14 offers no write acknowledgement. Do not promise success or use iced::exit here.

```rust
iced::clipboard::write::<Message>(result)
    .chain(iced::Task::done(Message::CloseLauncher(id)))
```

3. Port the relevant calculator cases from ../baka-launcher/src/launcher/tests.rs:555–674. Exercise near-simultaneous scan and query, result precedence, invalid input and dismissal. Verify paste in a separate app. Exercise the complete v1 matrix below and record observations in SESSION_HANDOFF.md. Do not add pins, startup installers or modify live desktop settings.

| Spot check | Expected |
|---|---|
| 2 + 3 * 4, sin(pi()/2), 1k + 25 | 14, 1, 1025 |
| 2 + or firefox | Normal search, no stale result |
| Click result, then Enter | First write stays open, second dismisses only overlay, paste matches |
| Mixed scale, hotplug, workspace switch, time rollover | Correct local active groups, centered synchronized clocks, live tray |
| Play changes to Pause and app disappears | Update follows cache, popup closes on removal |
| Missing service, duplicate start, quit and restart | No duplicate daemon or leaked controls |

Build with cargo build --locked --release. In an isolated niri session verify the binary runs without project assets and responds to show, hide, toggle and quit.

## Verification

Run these from the project root and record test counts and failures. Run the spot checks in an isolated niri session, reporting any untested cases.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets
```
