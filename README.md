# caelum

A smooth, animated, dark desktop shell for Windows 11, written in Rust with
[GPUI](https://gpui.rs). It replaces the native taskbar with a bar at the
bottom of every monitor, and popouts that grow out of that bar: a launcher, a
dashboard, a media player, a volume mixer, a network panel, a settings flyout
with the system tray, and a power menu.

It was inspired by the *caelestia-shell* Hyprland rice and reworked for
Windows. It runs on its own and doesn't need Windhawk, Rainmeter or Explorer
patches. Quitting caelum gives you the normal taskbar back.

- [Requirements](#requirements)
- [Build and run](#build-and-run)
- [Using caelum](#using-caelum)
  - [The bar](#the-bar) · [The launcher](#the-launcher) · [Popouts](#popouts) ·
    [Settings flyout](#settings-flyout) · [Right-click menus](#right-click-menus) ·
    [Window previews](#window-previews) · [Badges and attention](#badges-and-attention) ·
    [Themes](#themes) · [Icon theme](#icon-theme) · [Multiple monitors](#multiple-monitors)
- [Configuration](#configuration)
- [How it works](#how-it-works)
- [Project layout](#project-layout)
- [Troubleshooting and debugging](#troubleshooting-and-debugging)
- [Development](#development)

---

## Requirements

- **Windows 11**.
- **Rust 1.85 or newer** (the crate uses edition 2024).
- `curl.exe`, which ships with Windows. caelum uses it for weather, Jisho and
  DeepL requests.

Optional, for single features:

| Feature | Needs |
|---|---|
| File search in the launcher | Windows Search indexing turned on (the default) |
| `:c` clipboard history | Clipboard history turned on (*Settings → System → Clipboard*, the one **Win + V** shows) |
| Readings and romaji in `:j` | The Japanese input method installed |
| Translations in `:j` | A DeepL API key (`deepl_key`) |
| Themed taskbar icons | The Papirus icon theme copied into the data folder (see [Icon theme](#icon-theme)) |

## Build and run

```powershell
cargo run --release
```

This builds two things into `target\release\`:

- `caelum.exe`, the shell;
- `caelum_hook.dll`, a small helper (the `hook/` crate). Keep it next to
  `caelum.exe`. See [Badges and attention](#badges-and-attention) for why.

The release build has no console window. **To quit**, open the power popout
and choose **Quit bar**, or right-click the bar and choose **Quit caelum**, or
type `> quit` in the launcher. The native taskbar comes back when caelum exits.

If caelum is ever killed hard and the native taskbar stays hidden, run:

```powershell
.\target\release\caelum.exe --restore-taskbar
```

Starting caelum again and quitting it normally also restores it.

### Autostart

A release build starts with Windows. The first time it runs, it adds itself to
`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, pointing at whichever
`caelum.exe` is running (and updated if you move it). Switch it off or on
again with **Start with Windows** in the Settings flyout. Task Manager's
*Startup apps* page works too. Debug builds (`cargo run`) never register
themselves.

Only one caelum runs at a time. Starting a second one just exits.

---

## Using caelum

### The bar

One bar per monitor, docked flush to the bottom edge. It's registered with
Windows as an *appbar*, so maximized windows end exactly at its top. Tapered
curves at both screen edges sweep up and round off the corners of the screen
above the bar (`corner_width`, `corner_height`, `corner_taper`). Clicks beside
the curves fall through to the windows underneath.

From left to right:

| Element | What it does |
|---|---|
| **Shell** | Opens Windows Terminal in your user folder (plain `cmd` if Terminal isn't installed). |
| **Launcher** | Opens the [launcher](#the-launcher). The hotkey (default **Win + Space**) opens it on the monitor under the mouse. |
| **Workspaces** | Windows' virtual desktops. Click one to switch, scroll to cycle. |
| **App dock** | Your taskbar-pinned apps, a thin separator, then the other open windows on *this* monitor. Icons only, with a dock-style magnification wave on hover. |
| **Clock** | Click for the dashboard. |
| **Now playing** | The current track with play/pause and progress, plus a small visualizer. Click for the media popout, right-click for play/pause, next and previous. |
| **Performance** | CPU and RAM meters. Click for the performance tab. |
| **Volume** | Icon and level. Click for the volume mixer, **scroll** to change the level in 2 % steps, right-click for Windows' sound shortcuts. |
| **Network** | Wi-Fi bars or Ethernet glyph (yellow when there's no internet). Click for the network panel, right-click for Windows' network shortcuts. |
| **Settings** | The [settings flyout](#settings-flyout) (includes the system tray). Always shown. |
| **Power** | The power menu. Always shown. |

Every element except Settings and Power can be hidden **per screen** in the
Settings flyout.

**App dock interactions**

| Action | Result |
|---|---|
| Click a running app | Focuses it, or minimizes it if it's already in front. With several windows, each click cycles to the next. |
| Click a pinned app that isn't running | Starts it. |
| Middle-click | Pinned app: starts a new instance (like Windows). Unpinned window: closes it. |
| Right-click | The app's menu: its jump list (tasks and recent files), the app itself, pin/unpin, close. |
| Drag and drop | Reorders icons. The order is saved. |
| Hover | A live [preview](#window-previews) after a short delay. |

Pinned apps are read from Explorer's own pinned-taskbar folder, so pinning in
caelum and pinning in Windows are the same thing. Changes are picked up
within a few seconds. With `icon_grayscale = true`, icons are drawn in black
and white and the focused app shows in colour.

### The launcher

The launcher flies out of the middle of the bar.

**Empty**, it shows your start page: titled groups of apps and folders from
`launcher_home` in the config.

**Typing** searches everything at once and ranks it in one list:

- **apps**: everything in `shell:AppsFolder` (Win32 and Store apps), matched by
  name, initials (`vsc` → Visual Studio Code), word starts and subsequences;
- **open windows**: switch to them instead of starting the app again;
- **files and folders** in your user folder, through the Windows Search index
  (from 2 characters on; dot folders, AppData, `node_modules`, `target` and
  similar noise are skipped);
- **Windows settings pages** (`display`, `bluetooth`, `night light`, …);
- **math**: `2+2`, `(3,5 * 4)^2`, `sqrt(2)`, `2pi`, `17 % 5`. Enter copies the
  result.

Apps you launch often float to the top (launch counts are saved).

**Prefixes switch the mode:**

| Prefix | Mode |
|---|---|
| `>` | caelum's own commands: open any popout, power actions, media controls, mute, switch or step virtual desktops, change theme, switch input language, toggle the Japanese IME, toggle the translucent bar, restart or quit caelum |
| `:r` | Reaction images from `reaction_dir` (subfolders included), as a masonry gallery. **Enter** copies the image as a file, so GIFs keep moving when pasted into Discord or a chat. Still images are copied as a picture too. |
| `:c` | The Windows clipboard history. Enter puts an entry back on the clipboard. |
| `:j` | Japanese: romaji → hiragana and katakana (`taberu` → たべる / タベル), a jisho.org dictionary lookup, and with a `deepl_key` a DeepL translation (Japanese → English, anything else → Japanese) with readings and romaji. |

**Keys**

| Key | Action |
|---|---|
| ↑ ↓, Page Up / Page Down | Move the selection (arrow keys move through the gallery's grid) |
| Enter | Open / run / copy the selected result |
| Ctrl + Enter | Show the selected file in Explorer |
| Tab or Ctrl + K | More actions for the result: run as administrator, show in folder, open with, open in terminal, copy path, copy file, close window, uninstall, delete from clipboard history, copy reading, open on jisho.org |
| Esc | Close the action panel, then the launcher |

### Popouts

Popouts grow out of the bar as one solid shape, joined to it by concave
curves, with a slight springy overshoot. Switching from one popout to another
morphs the surface into the new size instead of closing and reopening.
Clicking anywhere else closes them. With `blur = true` the screen behind them
is blurred and dimmed (`dim`).

- **Dashboard** (click the clock) has three tabs:
  - *Dashboard*: weather (Open-Meteo, refreshed every 15 minutes), uptime, a
    calendar (arrows to change month), CPU / memory / storage, and a mini
    player with a small dancing pixel character.
  - *Media*: the cover art inside a radial audio visualizer, a squiggly
    progress line, transport controls, and the character dancing on the beat.
  - *Performance*: CPU, memory and storage gauges.
- **Media** (click the music chip): the media tab on its own.
- **Volume**: the master volume plus one slider per app that is playing sound
  (drag or scroll, click the icon to mute).
- **Network**: connection type and internet status, a live graph of the last
  minute of download and upload, and nearby Wi-Fi networks (paged). Clicking a
  network you've used before connects to it. Other networks open Windows' own
  Wi-Fi list. Wi-Fi scanning only runs while this panel is open.
- **Power**: Lock, Sleep, Sign out, Restart, Shut down, and Quit bar. Sign
  out, Restart and Shut down need a second click to confirm.

### Settings flyout

Opened with the gear on the bar (or right-click the bar → *Caelum settings*).
If something is wrong with your setup (a config file with a mistake, a hotkey
caelum doesn't understand), a red banner at the top says so.

- **Profile header**: the configured avatar (see `avatar`) with a kaomoji
  speech bubble, a greeting, your account's full name, `user@host`, Windows
  version and build, and uptime.
- **System tray**: the notification-area icons of your apps. Left-click and
  right-click behave as in Windows' tray (right-click opens the app's own
  menu). Hover shows the tooltip in the card header.
- **Enabled UI elements, this screen**: one card per bar element. Click a card
  to show or hide that element **on the current monitor only**. The change
  shows immediately and is saved.
- **Translucent bar** (per screen): the bar becomes see-through, and popouts
  on that screen blur the whole screen behind them.
- **Start with Windows**: see [Autostart](#autostart).
- **Theme**: pick one of the [themes](#themes).
- **Keyboard**: your installed input languages. Click one to switch. With the
  Japanese IME installed, there's also its A / あ toggle.
- **Mood**: a rotating kaomoji card, just for fun.

### Right-click menus

caelum draws all right-click menus itself, in its own style, at the cursor:

- **Bar background**: Task Manager, Caelum settings, Windows taskbar settings,
  Quit caelum.
- **App icon**: the app's jump list (*Tasks* and *Recent*, exactly what the
  Windows taskbar shows), launch the app, pin/unpin, close (all) windows.
- **Music chip**: play/pause, next, previous.
- **Volume / network icons**: the same shortcuts Windows offers (volume mixer,
  sound settings, troubleshooters, network settings, and so on).

### Window previews

Hovering an app icon (after `preview_delay_ms`) shows a card with a **live**
preview of each of the app's windows. Windows composites the real window into
the card (a DWM thumbnail, the same mechanism the native taskbar uses). When
you move along the dock, the card glides to the next icon instead of popping.
Minimized windows can't be composited, so caelum keeps their last-seen frame
and shows that instead. Turn previews off with `previews = false`.

### Badges and attention

- **Flashing windows** (an app calling `FlashWindowEx`, like a Discord DM)
  pulse with a dot until you focus them.
- **Overlay badges**: the small icons apps put on their taskbar button
  (Discord's red dot, Outlook's envelope, Teams' status) are shown on the dock
  icon, and so are counts in titles like "(3) Inbox".

Apps that started *before* caelum (Discord at logon, for example) keep
sending their badges to Explorer's hidden taskbar. `caelum_hook.dll` forwards
those to caelum. Without the DLL, such badges appear only after the app
restarts.

### Themes

Four palettes, switchable from Settings or with `> theme`:

| Theme | Look |
|---|---|
| **Default** | Dark Material-You palette inspired by caelestia |
| **Midnight** | Near-black with cool blue accents |
| **Rosé** | Warm dark with pink and mauve accents |
| **Retro** | Midnight's colours with sharp corners, Geist Mono / Geist Pixel type (bundled), and animated dithered waves behind the bar and popouts |

The choice is saved and survives restarts.

### Icon theme

With `icon_theme = true`, the dock's app icons come from
`%USERPROFILE%\.config\caelum\icons\`, in this order:

1. your own overrides: `<exe name>.svg` or `.png` (for example `discord.png`);
2. the [Papirus](https://github.com/PapirusDevelopmentTeam/papirus-icon-theme)
   icon theme, if you clone it to `icons\papirus\`, matched by exe name, app
   name and a few Windows aliases. `icon_mono = true` prefers Papirus'
   monochrome icons.

Apps without a match keep their real icon. Icons elsewhere in Windows are
never touched.

### Multiple monitors

Every monitor gets its own bar and its own popout layer. With
`apps_per_monitor = true`, each dock lists only the windows on its monitor.
Per-screen choices (hidden elements, translucent bar) are remembered per
monitor. When you plug in or unplug a monitor or change a resolution, caelum
restarts itself so every screen gets a correctly sized bar.

With `hide_on_fullscreen = true`, a monitor's bar hides while a fullscreen app
(game, video) is in front on that monitor.

---

## Configuration

Everything caelum stores lives in **`%USERPROFILE%\.config\caelum\`**. This is
deliberately not under AppData, because Windows silently redirects AppData
writes for processes started by packaged apps. Files from an older
`%APPDATA%\caelum` folder are copied over once.

`config.toml` is yours to edit. caelum creates it on first run, and when a
newer version brings new options, adds just those (your comments and
everything else stay as they are). If the file has a mistake, caelum never
overwrites it: it copies it to `config.toml.bad`, runs with the defaults, and
shows the problem at the top of the Settings flyout (and in `caelum.log`).
[`config.example.toml`](config.example.toml) shows every option with a
comment.

### `config.toml`

| Key | Default | Meaning |
|---|---|---|
| `bar_height` | `44.0` | Bar height in logical pixels |
| `radius` | `18.0` | Corner radius of popouts |
| `corner_width` | `130.0` | How far the screen-edge curves run along the bar (`0` = no curves) |
| `corner_height` | `120.0` | How far the curves climb up the screen edges |
| `corner_taper` | `0.35` | Curve shape: `0.5` smooth sweep, lower is a tighter bend with longer thin tails, towards `1` straighter |
| `hide_taskbar` | `true` | Hide the native taskbar while caelum runs |
| `launcher_hotkey` | `"win+space"` | Launcher hotkey, such as `"alt+space"` or `"ctrl+shift+k"`. Modifiers are `ctrl`, `alt`, `shift`, `win`. Keys are a letter or digit, `f1`–`f24`, `space`, `enter`, `tab`, `esc`, `backspace`, `insert`, `delete`, `home`, `end`, `pageup`, `pagedown` or an arrow (`up`, `down`, `left`, `right`). An invalid hotkey is reported in Settings. Combos Windows reserves (Win + Space normally switches input language) are intercepted, so Windows no longer sees them. |
| `clock_24h` | `true` | 24-hour clock |
| `hide_on_fullscreen` | `true` | Hide a monitor's bar while a fullscreen app is in front on it |
| `apps_per_monitor` | `true` | Each dock lists only its monitor's windows |
| `blur` | `true` | Blur the screen behind popouts (never behind previews) |
| `dim` | `0.05` | How much to darken the screen behind popouts (0–1) |
| `user_name` | `""` | Name shown on the dashboard. Empty = your Windows account's name |
| `avatar` | `""` | Profile picture (png/jpg). Empty = `avatar.png` / `.jpg` in the data folder, if present |
| `weather_city`, `weather_lat`, `weather_lon` | `""`, `0.0`, `0.0` | Location for the weather card. Both coordinates `0` = no weather |
| `icon_theme` | `true` | Use the [icon theme](#icon-theme) for dock icons |
| `icon_grayscale` | `true` | Black-and-white dock icons (the focused app in colour) |
| `icon_mono` | `true` | Prefer Papirus' monochrome icons |
| `previews` | `true` | Live window previews on hover |
| `preview_delay_ms` | `350` | Hover delay before the first preview |
| `reaction_dir` | `'~\Pictures\Reaction Images'` | Folder for the launcher's `:r` mode |
| `deepl_key` | `""` | DeepL API key for `:j` translations. Free keys end in `:fx`. Empty = no translations. |
| `[[launcher_home]]` | *Apps* and *Folders* | The launcher's start page, see below |

`~` means your user folder, and `%VAR%` is replaced by that environment
variable. Changes take effect after restarting caelum (`> restart`).

**Start page groups:**

```toml
[[launcher_home]]
title = "Games"
items = ["League | League of Legends", "VALORANT", "Deadlock"]

[[launcher_home]]
title = "Folders"
items = ["Documents | ~\\Documents", "Downloads | ~\\Downloads"]
```

Each item is either an app by its Start menu name, or a path to a folder or
program. `Label | target` gives an item its own name.

### Other files in the data folder

These are written by caelum. You don't need to edit them.

| File | Holds |
|---|---|
| `state.toml` | What caelum remembers between runs: the theme, your dock order, launcher launch counts, and per screen the hidden bar elements and translucency. Saved in the background, atomically. |
| `caelum.log`, `caelum.old.log` | This run's log and the previous run's |
| `config.toml.bad` | A copy of a config file that had a mistake (see above) |
| `taskbar_restore` | The native taskbar's original auto-hide state (only while caelum hides it, used for crash recovery) |
| `icons\` | Your icon overrides and the optional Papirus theme |

Older versions kept the contents of `state.toml` in separate files
(`theme.txt`, `order.txt`, `usage.txt`, `translucent.txt`,
`taskbar-elements.toml`, `autostart-initialized`). They're merged into
`state.toml` once and then removed.

Per-screen choices follow the physical monitor (its device path), so
changing a resolution or rearranging screens keeps them.

---

## How it works

### Threads

The UI thread **only renders**. Everything that talks to Windows runs on
background threads in `src/sys/`, which talk to the UI over two channels:

- `Update`: worker → UI ("the window list changed", "here are file results").
  The UI applies each one to a shared `Shell` state that every bar and popout
  observes.
- `Cmd`: UI → worker ("focus this window", "set volume to 40 %").

| Thread | Job |
|---|---|
| `caelum-worker` | The main loop (`sys/worker/`). Runs commands and polls windows, desktops, CPU and RAM, volume, mixer, media, network, keyboard, and so on, each on its own timer. Only sends updates when something changed. Anything that can block for long runs on one of the threads below instead. |
| `caelum-events` | A Win32 message loop that owns the WinEvent hooks (focus, windows appearing or disappearing, title changes, so the bar reacts within a frame), the shell hook window (flashing, display changes), the registered hotkey, the tray window and the taskband window |
| `caelum-hotkey` | The low-level keyboard hook for hotkeys Windows reserves. It runs alone, because Windows drops a slow hook. Hotkey presses go straight to the UI, so the launcher opens even while the worker is busy. |
| `caelum-launch` | Starts apps, files and URIs (`ShellExecute`, on a single-threaded COM apartment as the shell requires) |
| `caelum-apps` | Builds the app index (names first, then icons) and watches the pinned folder |
| `caelum-files` | Windows Search queries. While you type, only the newest query is searched. |
| `caelum-thumbs`, `caelum-cliphist`, `caelum-jisho` | Launcher services: thumbnails and reaction images, clipboard history and copying files, dictionary and translation |
| `caelum-snapshot` | Captures last frames of windows for previews of minimized windows (`PrintWindow` can hang on a frozen app, so it never runs on the worker) |
| `caelum-audio` | WASAPI loopback capture, FFT, visualizer bands and tempo |
| `caelum-weather` | The weather refresh |
| `caelum-prefs` | Writes `state.toml` in the background |
| `caelum-menu` | One short-lived thread per right-click menu: builds it, waits for your pick, runs it |

If any thread panics, caelum logs it, gives the taskbar back and exits,
instead of running on half broken.

### Windows per monitor

Each monitor gets **two GPUI windows**:

1. **The bar.** A topmost tool window, registered as a bottom appbar so the
   work area shrinks. It's shaped with a window region (bar rectangle plus the
   two edge curves), so clicks outside that shape go to the windows below.
2. **The overlay.** A transparent strip covering the rest of the screen, which
   hosts popouts and previews. It's only shown while something is open. Its
   DWM accent switches between acrylic blur and fully transparent, depending
   on the popout.

Our own windows are moved and shown from the worker thread, so Win32 never
re-enters GPUI's window procedure mid-frame. After moving between monitors
with different DPI, the exact physical placement is applied again once GPUI
has settled.

### Hiding the native taskbar

Before changing anything, caelum writes the taskbar's original auto-hide
state to `taskbar_restore`. It then switches the taskbar to auto-hide and
hides Explorer's taskbar windows, re-hiding them every two seconds because
Explorer shows them again after restarts. On exit, after a panic, or with
`--restore-taskbar`, the saved state is put back, the taskbars are shown, and
Explorer is told to recompute the work area.

### System tray

Apps add tray icons by sending `WM_COPYDATA` to the first `Shell_TrayWnd`
window they find. caelum creates its own topmost `Shell_TrayWnd` (the approach
ManagedShell, Cairo and RetroBar use) and broadcasts `TaskbarCreated`, which
makes every running app add its icons again, this time to caelum. Appbar
messages are forwarded to Explorer's real taskbar. Clicks in the Settings tray
card are sent to the app exactly as a click in the notification area would be.
On exit, caelum's window goes away and a second broadcast hands every icon
back to Explorer.

### Overlay badges

An app's `ITaskbarList3::SetOverlayIcon` finds the taskbar through the
`TaskbandHWND` property of `Shell_TrayWnd` and sends it undocumented private
messages. caelum points that property at its own hidden window while it runs
(and restores it on exit). For apps that bound to Explorer before caelum
started, `caelum_hook.dll` is loaded into Explorer's taskbar thread with
`SetWindowsHookEx` and forwards the same two messages (icon and description)
to caelum. It never panics or blocks for long, and it does nothing else.

### Workspaces, media, audio

- **Virtual desktops** have no public API to list them, but Explorer mirrors
  them in the registry (`VirtualDesktopIDs`). Switching sends
  **Ctrl + Win + ←/→**, which keeps Windows' own animation and works across
  Windows builds.
- **Media** comes from the Windows media controls (SMTC, the same source as
  the volume flyout), so it works with Spotify, browsers and most players.
- **Visualizer and beat**: caelum captures what the speakers play (WASAPI
  loopback), runs an FFT and publishes 28 smoothed log-spaced bands that the
  UI reads every frame, without going through the update channel. A tempo
  tracker finds the beat from bass and treble onsets (autocorrelation over 8
  seconds), and the dancing character follows it.
- **Volume** uses Core Audio: the default endpoint, plus one session per app
  for the mixer.

### Launcher internals

- Apps come from `shell:AppsFolder`, files from the Windows Search index
  (`ISearchFolderItemFactory`), thumbnails from the shell's
  `IShellItemImageFactory`.
- Clipboard history uses WinRT's `Clipboard.GetHistoryItemsAsync`.
- Readings of Japanese text come from the Microsoft IME's morphological
  analyzer (`IFELanguage`). Romaji → kana is a built-in table (`ui/kana.rs`).
- Copying a reaction image puts a real file on the clipboard (`CF_HDROP` +
  "Preferred DropEffect: copy"), plus a DIB and PNG for apps that only take
  pictures.

### Animation

All motion runs on spring physics (`src/anim.rs`), so any animation can be
interrupted mid-flight and keeps its velocity. Frame deltas are smoothed and
never jump after idling. Bars only request new frames while something is
moving. The media chip's visualizer redraws on a 30 fps timer instead of every
display frame.

---

## Project layout

```
Cargo.toml              the caelum binary + the hook crate (one workspace)
config.example.toml     every config option, with comments
hook/                   caelum_hook.dll: forwards badges from Explorer's taskbar thread
src/
  main.rs               picks a command-line tool (cli.rs) or the shell (app.rs)
  cli.rs                --restore-taskbar, --dump-jumplist
  app.rs                start-up, one bar + overlay window per monitor, restart, quit
  config.rs             config.toml and the data folder
  prefs.rs              state.toml: what caelum remembers between runs
  logger.rs             caelum.log
  anim.rs theme.rs      springs and frame clock; palettes, fonts and icon glyphs
  state/                Shell, the shared state every window observes
    apply.rs            taking in the worker's updates
    popout.rs           which popout is open, hover previews, right-click menus
    choices.rs          dock order, per-screen elements, theme, input language, …
    elements.rs         the bar elements that can be hidden per screen
  sys/                  everything that talks to Windows (background threads)
    mod.rs              Update and Cmd (the UI's channels), starting the threads
    worker/             the worker loop: commands, timers, the IME, window placement
    events.rs hotkey.rs WinEvent / shell hooks and their message loop; the launcher hotkey
    shell.rs window.rs  appbar, taskbar hiding and restore, placement, blur; hidden windows
    tray.rs taskband.rs system tray host; overlay badge receiver
    launch.rs com.rs    starting apps and files; COM set-up per thread
    windows_list.rs apps.rs pinned.rs jumplist.rs menu.rs   windows, app index, pins, jump lists, menus
    media.rs audio.rs tempo.rs stats.rs mixer.rs            media, visualizer, beat, CPU/RAM, volume
    network.rs netstats.rs weather.rs                       connectivity, throughput and Wi-Fi, weather
    files.rs extras.rs jreading.rs                          file search, thumbnails, clipboard, Jisho/DeepL, readings
    desktops.rs keyboard.rs power.rs profile.rs sensors.rs autostart.rs snapshot.rs thumb.rs icons.rs iconpack.rs
  ui/
    bar/                the bar: left (shell, launcher, workspaces), center (clock, media), status, dock
    overlay.rs          the popout surface (morphing shape, focus, blur)
    launcher/           launcher logic: search, prefix modes, actions, keys
    launcher_view.rs    drawing the launcher
    dashboard/          the dashboard tabs (overview, media, performance) and Asa
    settings/           the Settings flyout's cards
    popouts/            calendar, hover previews, volume, power
    menu.rs network.rs  right-click menus; the network panel
    text_field.rs calc.rs kana.rs retro.rs   input field, calculator, romaji, Retro effects
    assets/             fonts (Geist, OFL) and sprites
tools/                  diagnostic PowerShell scripts for badges
docs/                   IMPROVEMENT_PLAN.md
.github/workflows/      CI: fmt, clippy and tests on Windows
```

---

## Troubleshooting and debugging

**Command-line flags**

| Flag | Does |
|---|---|
| `--restore-taskbar` | Gives the native taskbar and tray icons back to Explorer, then exits |
| `--dump-jumplist <exe>` | Prints what the right-click menu would show for an app (for example `msedge`) |
| `--wait-for-instance <pid>` | Used by caelum itself when it restarts: waits for the old instance to exit |

**The log.** caelum writes `caelum.log` in the data folder (the previous
run's is kept as `caelum.old.log`): warnings and errors (a broken config, a
missing hook DLL, a failed launch, a panic) and, if asked for, much more.
Debug builds also print it to the console.

**Environment variables**

| Variable | Effect |
|---|---|
| `CAELUM_LOG=<level>` | How much to log: `error`, `warn`, `info` (default), `debug` or `trace` |
| `CAELUM_DEBUG=1` | Same as `CAELUM_LOG=debug`: windows, focus, tray, badges, menus, window placement |
| `CAELUM_FRAMES=1` | Logs how often each bar re-renders |
| `CAELUM_NO_TRAY=1` | Don't host the system tray (icons stay with Explorer) |
| `CAELUM_NO_EXPLORER_HOOK=1` | Don't load `caelum_hook.dll` into Explorer |
| `CAELUM_DEBUG_OPEN=<popout>[:monitor[:x]]` | Opens a popout 3 s after start: `dashboard`, `media-tab`, `perf`, `launcher`, `media`, `volume`, `power`, `performance`, `network`, `settings`, `menu` |
| `CAELUM_DEBUG_QUERY=<text>[\|actions]` | Pre-fills the launcher (and opens the action panel) |

**Scripts in `tools/`**

- `overlay-test.ps1` creates a test window and sets an overlay badge on it
  exactly like apps do. Run caelum with `CAELUM_DEBUG=1` and look for
  `taskband:` lines.
- `badge-diag.ps1` checks which badge information Windows exposes (run it with
  the native taskbar visible).

**Common problems**

- *The taskbar is gone after a crash*: run `caelum.exe --restore-taskbar`.
- *Some badges are missing*: make sure `caelum_hook.dll` is next to
  `caelum.exe`, or restart the app.
- *The hotkey does nothing*: check `launcher_hotkey`. An invalid one is shown
  at the top of the Settings flyout. A combo another program registered is
  intercepted instead.
- *My config changes don't apply*: restart caelum (`> restart`). If the file
  has a mistake, Settings says so and `caelum.log` says where.
- *Something else is off*: look at `caelum.log`, or run with
  `CAELUM_LOG=debug` for the details.

---

## Development

```powershell
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test
cargo test -- --ignored   # tests that need the network or the search index
```

CI runs the first three on every push. Tests cover the pure logic (config
loading, `state.toml`, hotkey parsing, launcher scoring, dock reordering,
menus, the edge curve, bar geometry, calculator, romaji) and check that this
README and `config.example.toml` mention every config option.

The release build can't be rebuilt while it's running (Windows locks the
exe). Quit caelum first, or use `cargo run` (a debug build).

- Contributor and agent rules are in [AGENTS.md](AGENTS.md). In short: every
  new bar element must be registered in `TaskbarElement`, be hideable per
  screen, and get a card under *Enabled UI elements* in Settings.
- The cleanup plan and what's done of it are in
  [docs/IMPROVEMENT_PLAN.md](docs/IMPROVEMENT_PLAN.md).

### Credits

- Inspired by [caelestia-shell](https://github.com/caelestia-dots/shell).
- Tray and badge hosting follow the approach of
  [ManagedShell](https://github.com/cairoshell/ManagedShell) (Cairo, RetroBar).
- Bundled fonts: Geist Mono and Geist Pixel (SIL Open Font License, see
  `src/ui/assets/fonts/OFL-Geist.txt`).
- Optional icons: Papirus (GPL-3.0, not bundled).
