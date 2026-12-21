# Phase 5 — Ethernet status and rates

**Prerequisites**  Phases 2 and 4 provide geometry and final order. Reuse zbus from phase 1. Read AGENTS.md, the installed iced and Rust guides and MAP_PLAN.md including lifecycle contracts. Use the existing single Rust binary. One scoped commit after verification.

**Files**  src/network/backend.rs for system bus, sysfs and snapshots. src/network.rs for rate calculation and menu. src/main.rs, src/bar.rs, src/controls.rs and embedded src/controls/ethernet*.svg for integration.

## Implementation

Replace no network observer with a read-only service. Keep the pure delta calculation separate from sampling.

```rust
fn bytes_per_second(before: u64, after: u64, elapsed: std::time::Duration) -> Option<f64> {
    let delta = after.checked_sub(before)?;
    (!elapsed.is_zero()).then(|| delta as f64 / elapsed.as_secs_f64())
}
```

1. Connect to the system bus, watch org.freedesktop.NetworkManager ownership and DeviceAdded, DeviceRemoved and PropertiesChanged. Subscribe before taking a snapshot. Filter DeviceType 1 and require the wired interface, excluding Wi-Fi and loopback. Track state, Carrier, Speed, Interface, IpInterface and active IP configuration paths. Use IPv4 and IPv6 AddressData, parse into std::net::IpAddr and handle root paths and invalidated properties. Prefer activated primary wired device, then activated Ethernet, then carrier, then stable interface name with object path as tie breaker. Show the selected device. Carrier alone is not activation or proof of Internet access.

2. Coalesce refreshes and limit outstanding calls with deadlines. Discard events from obsolete owner and device generations. Distinguish unavailable service, no wired hardware, disconnected and activated states. Reconnect with capped backoff. Test via an injected private bus address and fake service. Do not write to NetworkManager.

3. Insert Ethernet between sound and bell, giving 88 px width for three buttons. Use existing menu routing, panel and keyboard patterns. Show local addresses, link speed in Mbit/s when known, and download/upload rates with explicit units. Copy an individual address with iced::clipboard::write, guarded by current window and device. Avoid stale clipboard actions after an interface change.

4. With the network menu visible, sample rx_bytes and tx_bytes once per second using /sys/class/net/<interface>/statistics in spawn_blocking. Validate one normal filename component. Inject the root for tests. Allow one paired read at a time, tagged by menu ID, device epoch and sample time. Use Instant and actual elapsed time. Reset on menu close, new link, missing files, resets or nonpositive interval. D-Bus refreshes must not consume samples.

## Exit checks

| Scenario | Expected result |
|---|---|
| Two adapters with one activated | Prefer activated wired device |
| Only Wi-Fi remains | No wired connection, no Wi-Fi controls |
| 1024 bytes in 2 seconds | 512 B/s despite unrelated signals |
| Menu closes during read | No late display update or further ticks |
| Three controls and 62 px tray | First two icons at 1092 and 1122 for 1280 px width |

Run the table checks plus the following commands. For approved direct dependency declarations, update the root lock entry with cargo check --offline first. Review the diff for unexpected packages. Isolate sockets, settings and service endpoints for integration checks.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

No connectivity probes, DNS, interface modification or credentials. Record results and remaining manual checks in SESSION_HANDOFF.md. No live device changes, installation or push.
