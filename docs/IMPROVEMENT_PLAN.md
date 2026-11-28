# caelum code improvement plan

**Goal:** keep every feature exactly as it is, and turn caelum into a clean,
idiomatic Rust project that someone new can read top to bottom.

**Priority:** simple, clean, easy to understand code. When two options work,
pick the one with fewer moving parts. Don't add abstraction you don't need.

This plan comes from a full read-only audit (November 2026). It's split into
phases. Every step must:

- **leave behaviour unchanged**, unless the step is a bug fix and says so;
- **build warning-free** (`cargo check`, then `cargo clippy` once phase 0 is done);
- **be small enough for one commit**, so a step can be reverted on its own;
- **be checked by running caelum**: bar on every monitor, launcher hotkey, a
  popout, the tray in Settings, quit (the native taskbar comes back).

## Status (28 November 2026)

Implemented in one pass. `cargo fmt`, `cargo clippy -D warnings`, `cargo test`
(33 tests, plus 4 that need the network or the search index) and `cargo check --release` all pass. The release build was then run
on the real 3-monitor setup: bars on every screen, the hotkey opening and closing
the launcher, the data files merged into `state.toml`, and a clean log.

| Phase | Done | Not done / changed |
|---|---|---|
| 0 | All steps (0.1–0.7). Also removed the unused `chibi-dance.png`. | — |
| 1 | 1.1–1.13 | 1.5: menu images are still not released (menus are rare, and their images are dropped together with the menu). |
| 2 | 2.1–2.5 | 2.1: the log rotates once per start (`caelum.old.log`) instead of at 1 MB, which is plenty at the default level; a long `CAELUM_LOG=debug` session can still grow it. |
| 3 | 3.1, 3.2, 3.3, 3.5, 3.6, 3.7 | 3.3: media updates are skipped only while nothing plays or playback is paused (while playing, the progress moves anyway). 3.4: `Shell` is split **by file** (`apply`, `popout`, `choices`, `elements`) but keeps its fields, because moving them into sub-structs would lengthen ~170 call sites without making them clearer. 3.5: the launcher, dashboard, kaomoji and menu state are their own structs; the overlay surface fields stay on `Overlay`. 3.6: `overlay.rs`, `launcher_view.rs` and `bar/dock.rs` are still 650–720 lines. 3.7: the dashboard and settings `card()`s look different on purpose and stay separate. 3.8 (typed handles) and 3.9 (several entities) are not done. |
| 4 | 4.1 for the Win32 callbacks and transmutes, 4.6 | 4.1 for the other ~140 `unsafe` blocks, 4.2, 4.3 (RAII guards), 4.5 (hook DLL changes need testing inside Explorer). 4.4: appbar notifications are documented as not needed (the bar never moves, and display changes restart caelum) instead of handled. |
| 5 | 5.1–5.4 | — |

---

## Phase 0: safety net (do this first)

Refactoring without tests and without a warning-free build is guesswork. Set
up the net before moving any code.

| # | Step | Why |
|---|---|---|
| 0.1 | Fix the 14 `cargo check` warnings by **deleting** dead code: `anim::lerp`, `events::{GetTaskmanFn, become_taskman}` and the now no-op `restore_taskman`, the unused fields `media::Media::source`, `pinned::Pinned::aumid`, `thumb::Thumb::src`, the constants `theme::{FONT_TEXT, BATTERY_CHARGING, EXIT}`, `ui::{text_width, surface_shadow}`, the superseded `popouts.rs` `stat_row` / `dashboard` / `media_card` / `media` (~260 lines, replaced by `dashboard.rs`) and `HourExt`. Use `let _ =` at `shell.rs:536`. | Dead code misleads readers. A clean build makes new warnings visible. |
| 0.2 | Remove the other dead items: `#[allow(dead_code)]` `Shell::global`, `shell::primary_monitor`, the `blur` parameter of the window-options closure in `main.rs`, the `_has_ime` parameter of `settings_size`, the `Worker` struct and `std::mem::forget(worker)`, the unused `anyhow` dependency, and the stale entries of `Popout::size` (keep one size table, in the overlay). | Same reason. |
| 0.3 | Add `rustfmt.toml` (`max_width = 120`, matching today's style) and `clippy.toml`. Run `cargo fmt` once, in its own commit. | One mechanical commit, then every later diff is about substance. |
| 0.4 | Add `.gitattributes` (`* text=auto eol=lf`). Strip the UTF-8 BOMs (`main.rs`, `config.rs`, `Cargo.toml`). Fix the mojibake `â€”` (`state.rs:161`, `shell.rs:442`, `shell.rs:525`) and the BEL control byte in `config.rs:41`. Remove the duplicated doc lines (`shell.rs:365-366`, `events.rs:57/60`). | Git stops warning on every diff, and the comments read correctly. |
| 0.5 | Unit tests for the pure logic that exists today: `config::expand_path`, `Config` round-trip, `hotkey::parse`, `apps::score`, `menu::tidy`, `Shell::reorder` (pull the merge into a free function first), `state::load_hidden_elements` (old `battery` key is skipped), `shell::edge_curve` (endpoints), `calc`, `kana` (already there). | These are the parts most likely to break during refactors. |
| 0.6 | Layout assertions for the structs shared with Windows: `const _: () = assert!(size_of::<Nid32>() == 956);`, and the same for `TrayData`, `IconIdent` and `AppbarMessage`. | A field edit can't silently break the tray protocol. |
| 0.7 | CI: a GitHub Actions job on `windows-latest` that runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test`. | Keeps phases 1 to 4 honest. |

---

## Phase 1: correctness fixes (behaviour stays the same, failures stop hurting)

These are the audit's real bugs. Each one is small and local.

| # | Step | Files |
|---|---|---|
| 1.1 | **Never overwrite a broken config.** Rewrite `config.toml` only when it parsed and the output differs. On a parse error, copy the file to `config.toml.bad`, log it and run with defaults, without writing. Use `toml_edit` to add missing keys so comments survive. | `config.rs` |
| 1.2 | **A dying thread takes the app down cleanly.** In the panic hook, after `restore_everything()`, call `std::process::exit(1)`, so a dead worker can't leave frozen bars over a restored taskbar. Name every thread (most already are, the menu threads aren't). | `main.rs`, `sys/menu.rs` |
| 1.3 | **No poisoned-lock cascades.** Replace `lock().unwrap()` in statics touched from Win32 callbacks with a tiny helper `fn lock<T>(m: &Mutex<T>) -> MutexGuard<T>` that recovers from poisoning. | `sys/tray.rs`, `menu.rs`, `iconpack.rs`, `audio.rs`, `tempo.rs`, `shell.rs` |
| 1.4 | **PrintWindow off the worker.** `Cmd::Focus` sends the hwnd to the existing snapshot thread instead of calling `snapshot::capture` inline. | `sys/mod.rs` |
| 1.5 | **Free GPU images.** Wherever `Shell` replaces or drops an image (snapshots, tray icons, overlay badges, menu images), call `cx.drop_image` on the old one, the same way thumbnails and media covers already do. Put it in one helper, `fn drop_images(cx, images)`. | `state.rs` |
| 1.6 | **One launch-count store.** Move `apps::Usage` from each `Overlay` into `Shell`, so monitors stop overwriting each other's `usage.txt`. | `state.rs`, `ui/overlay.rs`, `ui/launcher.rs` |
| 1.7 | **API key off the command line.** Feed curl its headers through stdin (`curl -K -`) so the DeepL key isn't visible in the process list. | `sys/extras.rs` |
| 1.8 | **Safe terminal fallback.** Start `cmd.exe` and `wt.exe` with `current_dir(dir)` instead of putting the folder in the arguments (`&` and `;` in folder names). | `sys/extras.rs` |
| 1.9 | **ShellExecute on an STA thread.** Add a small `launcher` service thread (STA + `COINIT_DISABLE_OLE1DDE`) that runs every `ShellExecuteW` (`apps::launch`, `pinned::launch`, `run_as_admin`, `reveal`, `open_with`). Log failures (result ≤ 32). | `sys/` |
| 1.10 | **Hotkey without the worker.** Send `Update::Hotkey` straight from the events/hotkey thread, so the launcher opens even when the worker is busy. | `sys/events.rs`, `sys/hotkey.rs`, `sys/mod.rs` |
| 1.11 | Close the popout tied to a taskbar component when that component is hidden (only Dock does this today). | `state.rs` |
| 1.12 | `hotkey::parse`: an explicit name → VK table (letters, digits, F1–F24, space, enter, tab, esc, arrows), with no arithmetic underflow. | `sys/hotkey.rs` |
| 1.13 | Relaunch: the new instance waits on the old process handle (passed as `--wait-for-instance <pid>`) instead of 5 seconds of retries. | `main.rs` |

---

## Phase 2: visible errors and one place for state on disk

| # | Step |
|---|---|
| 2.1 | **Logging.** Add the `log` facade with a ~40-line file logger in `src/log.rs`: `config::dir()/caelum.log`, truncated at 1 MB, and also stderr in debug builds. Replace every `eprintln!`. Turn the `CAELUM_DEBUG` checks into `log::debug!` (level from `CAELUM_LOG=debug`), so no code calls `std::env::var_os` in a hot path any more. |
| 2.2 | **Show config problems.** When the config failed to parse or the hotkey is invalid, show a one-line warning in the Settings header, using the text already logged. |
| 2.3 | **One state file.** Replace `theme.txt`, `translucent.txt`, `taskbar-elements.toml`, `order.txt`, `usage.txt` and `autostart-initialized` with one `state.toml` backed by a serde struct (`prefs::Prefs`). On first run, read the old files once, then delete them. Write it atomically (temp file + rename) and off the UI thread (a debounced save). `taskbar_restore` stays separate on purpose: it's crash-recovery data. |
| 2.4 | **Stable screen keys.** Key per-screen prefs by the monitor's device path (`DISPLAYCONFIG_TARGET_DEVICE_NAME.monitorDevicePath`), falling back to the current rect key, so a resolution change no longer loses a screen's settings. |
| 2.5 | Check and log the Win32 results that are ignored today and whose failure loses a feature: `RegisterClassW`, `CreateWindowExW` for the hook, tray and taskband windows, and `SetWinEventHook`. Free the region in `set_bar_region` and the `HGLOBAL`s in `copy_file` when the call that takes ownership fails. |

---

## Phase 3: structure (the big readability win)

Target layout. Every file has one job, and its doc comment says what that job
is in two lines.

```
src/
  main.rs              args → cli::run or app::run (≈40 lines)
  cli.rs               --restore-taskbar, --dump-jumplist
  app.rs               opening the bar + overlay windows per monitor, relaunch, quit
  config.rs            config.toml (user-edited)
  prefs.rs             state.toml (written by caelum)
  log.rs
  anim.rs  theme.rs
  state/
    mod.rs             Shell: owns the sub-states, applies Updates (dispatch only)
    popout.rs          which popout is open, where, hover/preview timing
    desktop.rs         windows, active, desktops, flashing, fullscreen, overlays
    system.rs          stats, volume, mixer, network, wifi, disk, weather, keyboard
    media.rs           media + cover lifetime
    launcher.rs        files, thumbs (+ eviction), reactions, clipboard, jisho, usage
  sys/                 everything that talks to Windows (unchanged names)
    worker/
      mod.rs           the loop: receive, dispatch, tick (≈80 lines)
      commands.rs      Cmd → sys call (one match, each arm one line)
      pollers.rs       Stats/Net/Mixer/Keyboard/… pollers, each `fn poll(&mut self) -> Option<Update>`
      schedule.rs      `Every { next: Instant, period: Duration }` with `fn due(&mut self, now) -> bool`
      ime.rs           the Japanese IME pending/fire logic
    …                  (tray.rs, taskband.rs, shell.rs, …, split where noted below)
  ui/
    bar/               mod.rs, dock.rs, status.rs (volume/net/settings/power), workspaces.rs, media_chip.rs
    overlay/           mod.rs (surface, morph, focus), preview.rs
    launcher/          mod.rs (modes, input), search.rs, commands.rs, japanese.rs, view.rs, gallery.rs
    dashboard/         mod.rs (tabs), overview.rs, overview_retro.rs, media.rs, performance.rs, asa.rs, paint.rs
    settings/          mod.rs (layout), tray.rs, elements.rs, theme.rs, keyboard.rs, mood.rs
    popouts/           volume.rs, power.rs, calendar.rs, menu.rs, network.rs
    widgets/           text_field.rs, switch, card, section_title, icon (shared building blocks)
    calc.rs kana.rs retro.rs
```

| # | Step | Notes |
|---|---|---|
| 3.1 | **Split `main.rs`** into `cli.rs` and `app.rs`. Move the per-monitor window math into `fn bar_geometry(mon, cfg) -> BarGeometry` (pure and tested). | Nothing else changes. |
| 3.2 | **Worker loop.** Replace the ~30 `next_*`/`last_*` locals in `sys::run` with a `Every` timer type plus small poller structs that remember their last value and return `Option<Update>` only on change. Move the `Cmd` match into `commands.rs` and the IME state machine into `ime.rs`. Target: `run` ≈ 80 lines. | Behaviour-neutral. Pollers are unit-testable with fakes. |
| 3.3 | **Dedupe media updates** in the new media poller (compare everything except the position, which the UI already extrapolates with `position_now`). | Fewer full re-renders per second. |
| 3.4 | **Split `Shell`** into the sub-states above, each in its own file and with private fields where possible. `Shell::apply` becomes a dispatch: `Update::Media(m) => self.media.set(m, cx)`. Keep `Shell` as the single gpui entity for now. Splitting it into several entities is optional (3.9). | The biggest readability gain: every field has an owner. |
| 3.5 | **Split `Overlay`** per popout: `LauncherState`, `DashboardState`, `SettingsState`, `VolumeState` and so on, each a plain struct held in a field of `Overlay`, rendered by functions in their own module. `Overlay` keeps only the surface (springs, size, focus, show/hide). | Today ~60 fields live on one struct whose `impl` spans 8 files. |
| 3.6 | **Split oversized UI files** along the layout above (`dashboard.rs` 1373 lines, `launcher.rs` 1208, `settings.rs` 1150, `popouts.rs` 1033). Rule of thumb: files ≤ ~500 lines, functions ≤ ~80 lines, render functions built from named sub-builders. | Pure moves first, then any tidy-ups as separate commits. |
| 3.7 | **Shared widgets.** Pull duplicated UI helpers into `ui/widgets`: `card()` (settings and dashboard each have one), `section_title`, `switch`/`settings_switch`, `hud_label`, and the 3× copied uptime string (use `sys::profile::uptime()`; the UI currently calls `GetTickCount64` itself). | The UI no longer contains any `unsafe` or Win32 calls. |
| 3.8 | **Typed IDs.** Replace bare `isize` for HWND/HMONITOR/HKL across module boundaries with `struct Hwnd(isize)` and friends (Copy, Eq, Hash, Debug as hex). | Prevents mixing up window and monitor handles. Small, mechanical. |
| 3.9 | *(Optional, only if render cost shows up)* Split `Shell` into 2–3 gpui entities (desktop, system, ui-prefs) so a once-a-second stats tick doesn't re-render the dock. | Measure first (`CAELUM_FRAMES=1`). |

---

## Phase 4: unsafe and Win32 hygiene

| # | Step |
|---|---|
| 4.1 | Every `unsafe` block gets a `// SAFETY:` line that says what makes it sound, starting with the callbacks (`tray_proc`, `receiver_proc`, `hook_wndproc`, `ll_keyboard`, `win_event`, the hook DLL) and the `transmute`s of `GetProcAddress` results. Enable `clippy::undocumented_unsafe_blocks` once this is done. |
| 4.2 | Keep unsafe as small as possible: one `unsafe` per FFI call, wrapped in a safe function, not whole function bodies in `unsafe { }`. |
| 4.3 | RAII guards for Win32 resources that are freed by hand today: `ScreenDc` (GetDC/ReleaseDC), `MemDc`, `GdiObject`, `WlanHandle` (already has `Drop`), `SharedLock` (SHLockShared/SHUnlockShared). |
| 4.4 | Handle the appbar callback message (`ABN_POSCHANGED`) on the events-thread window and reposition the bar. Remove the dead `register_appbar` return value or use it. |
| 4.5 | Hook DLL: check that the receiver window belongs to caelum's process (compare its PID with a value caelum stores as a window property), and use `SMTO_NORMAL` so Explorer is never blocked by caelum. |
| 4.6 | `monitors()` ↔ `cx.displays()`: match displays by bounds instead of assuming the same order. |

---

## Phase 5: docs and defaults

| # | Step |
|---|---|
| 5.1 | Neutral defaults in `Config::default()` (no personal name, city or app list). Ship the current personal setup as `config.example.toml`. |
| 5.2 | Keep `README.md` in sync. A test that serializes `Config::default()` and checks that every key appears in the README's config section stops drift. |
| 5.3 | Extend `AGENTS.md`: warning-free build, tests for pure logic, `// SAFETY:` on new unsafe, no Win32 in `ui/`, files ≤ ~500 lines. |
| 5.4 | Short module-level docs (2–5 lines) on every file, saying what it owns and which thread it runs on. Most files already do this well. Keep that style. |

---

## Conventions to apply while doing all of the above

- **Threads:** `ui/` never calls Win32 and never blocks. Anything slow goes
  through `Cmd` to `sys`. Each `sys` thread's doc comment names what it owns.
- **Errors:** `sys` functions that can fail return `Option`/`Result` and log
  at the boundary. `let _ =` is only for results where failure really doesn't
  matter, with a short comment saying why.
- **No panics on OS or user data:** no `unwrap`/`expect`/indexing on values
  that come from Windows, files or the network. `expect` is fine for
  embedded assets and thread spawning.
- **Naming:** full words over abbreviations in new code (`throughput`, not `tp`;
  `monitor`, not `m`, outside one-line closures).
- **Comments** explain *why* (the Win32 quirk, the undocumented message), not
  *what*. The existing comments are already good at this. Keep them.
- **One concept per commit**, and refactors separate from fixes.

## Suggested order

0.1 to 0.7, then 1.1 to 1.13, then 2.1 and 2.3, then 3.1 to 3.7, then 4.x
alongside 3.x as files get touched, then 5.x. Phase 3 is the largest. Do it
one module at a time and run caelum after each.
