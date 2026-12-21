# Phase 5 — Opt-in Alacritty export

**Prerequisite** Phase 4 supplies the focused scheme for both sources.

**Exit condition** An existing terminal can follow wallpaper and focus changes independently of niri. Disabling restores configured fallback colors.

## Implementation

1. Add sync_alacritty default false to src/config/default.toml and src/config.rs Document, Settings, conversion and tests. Accept omitted fields. In src/main.rs use the same focused snapshot as niri. Replace both niri-only guards on Wallpaper and Workspaces. Settings changes must still clear disabled exports. React to native acceptance and changed topology too.
2. Extract common protected publication from src/niri.rs into src/export.rs. Use concrete destination values and separate state per file. Keep niri formatting in niri.rs and small TOML rendering in export.rs. Use a generated header, fixed uppercase RGB syntax and exact re-render verification per destination. Include only cursor text and cursor color, selection text and background. Set selection text to fixed TEXT and background to tint. Test with toml::from_str. No edits to user-owned configs. Preserve existing niri optional include behavior.

```rust
// Current guard on two events
if self.settings.sync_niri { return self.sync_colors(); }
// Proposed
if self.settings.sync_niri || self.settings.sync_alacritty {
    return self.sync_colors();
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Destination { Niri, Alacritty }
```

3. Track desired, in-flight and last successful target per destination. One writer each. Coalesce to latest intent, including disable. Retry transient errors with capped exponential delay up to 30 seconds, cancel obsolete retries by generation. Do not retry ownership conflicts until new intent. Identical bytes skip writes. On disable keep the managed file header-only for watchers. Avoid creating files when absent and disabled.
4. Document opt-in in the template. For an isolated fixture, move only existing cursor and selection tables into fallback.toml adjacent to Alacritty config. Keep primary, normal, bright, opacity and unrelated fields intact. Preseed the managed fragment with the exact disabled header. In the main Alacritty config merge imports into the existing general table, retaining unrelated imports. Main-file keys take precedence.

```toml
[general]
live_config_reload = true
import = ["fallback.toml", "~/.config/acul-shell/alacritty-colors.toml"]
```

Use the actual absolute generated path for nondefault XDG_CONFIG_HOME. Start the isolated terminal after this one-time setup. Inspect an already open window across two atomic replacements and disable. If live watching fails, report it and investigate before claiming support. Roll back by disabling sync, restoring original inline tables and removing only the two setup imports. No real dotfile edits without separate approval.

## Spot checks

| Input | Expected |
|---|---|
| Both flags absent | No terminal fragment created |
| Only terminal enabled, switch focus | Cursor and selection follow new output |
| niri write fails, terminal succeeds | Independent success, retry only failed file |
| Disable during write | Header-only final file, fallback restored |
| Edited fragment or symlink | Refuse overwrite |
| Repeated updates | Existing terminal shows changes, ANSI stays fixed |

## Verification

Run at repository root. Add deterministic tests for the rows above where practical. Report manual checks separately. Use isolated temporary settings and no live desktop changes.

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
git diff --check
```

**Limits** No IPC, arbitrary templates, new dependencies, permanent setup, editor export or terminal restart on palette changes.

Update the local handoff and commit this verified phase separately. Do not push.
