# caelum

A smooth, animated, dark desktop shell for Windows 11, written in Rust with
[GPUI](https://gpui.rs). It was inspired by the *caelestia-shell* Hyprland rice,
reworked for Windows with the bar at the bottom.

It runs on its own and doesn't touch Windhawk or Rainmeter.

## What you get

- **A bar on every monitor**, docked flush to the bottom edge. Maximized
  windows end exactly at its top, and curves at both screen edges sweep up
  and round off the corners of the windows above it (`corner_radius`).
- **Popouts grow out of the bar** as one solid shape, joined to it by concave
  curves, with a slight springy overshoot. Switching popouts morphs one into
  the next.

| Bar (left to right) | |
|---|---|
| **Launcher button** | app launcher (also **Alt+Space**, which opens on the monitor under the mouse) |
| **Workspaces** | Windows virtual desktops: click to switch, scroll to cycle |
| **Running apps** | the windows on *this* monitor. The focused app expands with its title. **Hover** for a live preview card that glides between icons. Click to focus or minimize, middle-click to close |
| **Badges** | apps asking for attention (a Discord DM, a flashing window) pulse with a dot. Titles like "(3) Inbox" show the count |
| **Clock** | dashboard: greeting clock, CPU/RAM/battery, calendar, now playing |
| **Media chip** | current track, play/pause, progress. Click for the media popout |
| **CPU / RAM**, **volume** (scroll to change it), **power** menu | |

All motion runs on spring physics (`src/anim.rs`), so it can be interrupted
mid-flight and keeps its velocity. Frame deltas are smoothed and never jump
after idling.

## Run

```powershell
cargo run --release
```

The release build has no console window. To quit, use the power popout and
choose **Quit bar**. The native taskbar comes back when caelum exits.

If caelum is ever killed hard and the taskbar stays hidden, run:

```powershell
.\target\release\caelum.exe --restore-taskbar
```

(Starting caelum again and quitting it normally also restores it.)

### Autostart

Press Win+R, type `shell:startup`, and put a shortcut to
`target\release\caelum.exe` in that folder.

## Config

The config file is `%APPDATA%\caelum\config.toml` and is created on first run:

```toml
bar_height = 44.0
radius = 18.0             # popout corner radius
corner_radius = 40.0      # screen-edge curves (0 = off)
hide_taskbar = true
launcher_hotkey = "alt+space"
clock_24h = true
hide_on_fullscreen = true # per monitor
apps_per_monitor = true   # each bar lists only its monitor's windows
previews = true
preview_delay_ms = 350
```

Colors are in `src/theme.rs`.

## How it works

- **Per monitor, two GPUI windows**: the bar (registered as a bottom *appbar*,
  shaped with a window region so clicks beside the curves fall through), and
  a transparent strip above it that hosts popouts and previews. The strip is
  only shown while something is open.
- Previews are **DWM thumbnails**: Windows composites the live window into
  the card, the same way the native taskbar does.
- Attention badges come from a **shell hook window** (`HSHELL_FLASH`), the
  notification explorer's taskbar receives.
- Monitor changes (plugging in, resolution) restart caelum automatically so
  every screen gets a correctly sized bar.
- **A worker thread** (`src/sys/`) does all the OS work: WinEvent hooks for
  focus and window changes (the bar reacts within a frame), virtual desktops
  read from the registry and switched with Ctrl+Win+Arrow, CPU and memory,
  volume through Core Audio, media through the Windows media controls (SMTC),
  and the app index from `shell:AppsFolder` (both Win32 and Store apps).
- The UI thread only renders.
