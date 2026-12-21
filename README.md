# acul-shell

Desktop shell for niri.

## Features

- Floating bar with workspaces, system tray and power menu
- App launcher with a calculator
- Calendar with moon phases, sunrise and sunset
- Notifications with history and do not disturb
- Audio controls, microphone selection and Ethernet status
- Matching wallpapers across monitors with color sync for niri and Alacritty

## Install

Make sure niri has `~/.cargo/bin` on its `PATH`.

```sh
cargo install --locked --git https://github.com/acul009/acul-shell.git
```

## Runtime

- Linux, niri (Wayland), D-Bus
- Sound needs `pactl` and PulseAudio or PipeWire with `pipewire-pulse`
- Ethernet needs NetworkManager
- Power menu needs `systemctl` and `loginctl`. Locking needs a listener like swayidle with swaylock.
- Terminal apps need a terminal like Alacritty, foot or kitty
- Stop any other notification daemon or wallpaper setter if using ours

## ~/.config/niri/config.kdl

Merge the shortcut into `binds`. Put the include after `layout`.

```kdl
spawn-at-startup "acul-shell"

binds {
    Mod+Space { spawn "acul-shell" "toggle" "launcher"; }
}

include "~/.config/acul-shell/niri-colors.kdl" optional=true
```

## ~/.config/acul-shell/config.toml

Created on first run. Hot reloads. Use an existing absolute wallpaper path.

```toml
sync_niri = true
sync_alacritty = true

[background]
enabled = true
directory = "/home/you/Pictures/Wallpapers"
interval_seconds = 300
crossfade_ms = 650

[stars]
enabled = true
speed = 1.0
sparkle_frequency = 1.0

[location]
latitude = 52.52
longitude = 13.405
```

## ~/.config/alacritty/alacritty.toml

Run acul-shell with sync enabled first. Add the generated file last in your imports.
Move any existing `[colors.cursor]` and `[colors.selection]` to an earlier import.

```toml
[general]
live_config_reload = true
import = ["~/.config/acul-shell/alacritty-colors.toml"]
```
