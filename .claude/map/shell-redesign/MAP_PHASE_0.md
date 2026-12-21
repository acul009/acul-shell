# Phase 0 — Hot-reloaded configuration

**Prerequisite** Clean baseline d03f909 or reviewed successor. User approved toml alongside serde.

**Exit condition** The daemon runs with embedded defaults and accepts valid edits without a restart or an extra required file.

## Implementation

1. Add serde with derive and toml to Cargo.toml, regenerate Cargo.lock through cargo check, then verify locked. Review transitive licensing. Use existing Tokio and std for polling.
2. Add src/config/default.toml and `include_str!("config/default.toml")` in src/config.rs. Use the same defaults when tables are omitted. Seed the directory and example with create_dir_all and create_new on daemon startup only. Respect absolute XDG_CONFIG_HOME, else absolute HOME/.config, then acul-shell/config.toml. No home or no permission still permits startup. Read existing read-only files.
3. Document this editable example in the embedded template. Leave the location and directory lines commented by default.

```toml
[background]
enabled = false
interval_seconds = 300
# directory = "/home/acul/Bilder/Wallpapers"

# [location]
# latitude = 52.52
# longitude = 13.405
```

4. The example city is illustrative. The location must use the machine’s local timezone. The background section takes effect in phase 11.
5. Deserialize private tables with unknown-field rejection. Convert to immutable Settings via TryFrom. Define config::Location with private coordinates and read-only accessors for phase 4. Carry a validated optional background directory and interval for phase 11. Validate both finite coordinates within ±90 and ±180, interval 1–86400 seconds, and an absolute accessible directory when enabled. No implicit tilde or command expansion. Redact raw TOML and coordinates from errors. Test the default file against Settings::default().
6. In src/main.rs store settings in Shell and register one Subscription::run(config::listen) mapped to a settings message. Poll once a second in a sequential worker using spawn_blocking. Reopen by path, read at most 64 KiB plus one byte, require two identical samples before replacing state. No I/O in view. Load the initial valid file promptly. Publish changed validated settings only. Keep the last good settings on deletion, bad edits or inaccessible folders. Retry failed validation even when bytes are unchanged, rate limiting repeated diagnostics. Dropping the subscription must stop polling.

### Current and proposed Rust excerpts

```rust
// Before in Shell::subscription
Subscription::run(bar::clock).map(Message::Clock)
// Add to the same batch
Subscription::run(config::listen).map(Message::Settings)
// src/config.rs
pub fn listen() -> impl iced::futures::Stream<Item = Settings>
fn parse(input: &str) -> Result<Settings, Error>
```

## Spot checks

| Input | Expected result |
|---|---|
| No file or read-only home | Starts with defaults, never overwrites a file |
| Existing read-only valid file | Loaded normally |
| Atomic rename then malformed edit | First valid change applied once, retained through errors |
| NaN, partial coordinates or zero interval | Reject entire candidate without printing its contents |
| Deleted then restored file | Last good value persists and reload resumes |

**Limits** No required sidecar, config-writing UI, filesystem watcher crate or changes to CLI wire messages. Use temporary test directories.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
