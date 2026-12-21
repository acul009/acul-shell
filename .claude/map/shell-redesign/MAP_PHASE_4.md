# Phase 4 — German calendar and solar events

**Prerequisite** 3 verified. Phase 0 provides optional coordinates.

**Exit condition** The centered panel reveals the large shared moon, prominent German month and year, Monday-first dates, today and local sun events where available.

## Implementation

1. Add src/sky/sun.rs declared from src/sky.rs. Use the [NOAA solar equations](https://www.gml.noaa.gov/grad/solcalc/solareqns.PDF) with east-positive longitude, 90.833° zenith and leap-year handling. Compute UTC events for neighboring dates, convert each using its own local offset, and retain events on the requested local civil date. Preserve UTC day rollover. Handle absent single events and polar day/night explicitly, including near-zero denominators. Do not silently clamp out-of-domain values to invented times.
2. In src/sky.rs introduce Today holding the phase, reusable illustration handle and optional solar events. In src/main.rs cache results by location and current local date, invalidating on valid settings, timezone or date changes. Do not query location. Use explicit fixed-offset or injected conversion fixtures for deterministic tests, including a DST transition. Compare ordinary cases within five minutes against recorded [USNO daily data](https://aa.usno.navy.mil/data/RS_OneDay) with source date, zone and coordinates.
3. In src/calendar.rs retain State::refresh and month navigation. Label the astronomy block Heute with current moon name, Sonnenaufgang and Sonnenuntergang even when browsing another month. Hide solar times without coordinates. Keep the date highlight and Heute button. Make six-week layouts usable on short displays with bounded scrolling.
4. Add a short top-centered reveal in src/main.rs on confirmed popup open. Use monotonic time and clipped content, matching hit area to the visible panel. Subscribe only during the reveal, cancel when closed or replaced. Ignore unrelated output and stale ticks.

### Current and proposed Rust excerpts

```rust
// Existing calendar month logic remains
pub fn refresh(&mut self, today: NaiveDate)
// Proposed in sky/sun.rs
pub fn events(day: chrono::NaiveDate, location: &crate::config::Location) -> Events
// Proposed in calendar.rs
pub fn view(&self, sky: &crate::sky::Today) -> Element<'_, Message>
```

## Spot checks

| Input | Expected result |
|---|---|
| No location | Moon and German dates still appear |
| Berlin 52.52 N 13.405 E, 21 June 2026 UTC+2 | Approximately 04:43 and 21:33, verify with cited table |
| Tromsø in June and December | Distinct polar day and night |
| March 2026 | Sunday start, six weeks, Mo first |
| Navigate away then change location | Solar block updates for today, browsed month stays put |

**Limits** No calendar service, event management, guessed location or replacement popup lifecycle.

## Verification

Use the repository root. Add deterministic tests for the applicable rows. Record compositor checks separately, including any that could not run. Preserve the independent tray and session containers.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```
