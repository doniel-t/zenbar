# Agent instructions

## Taskbar components

- Make every new taskbar component hideable per screen. Register it in `TaskbarElement` (`src/state/elements.rs`, including its `key` and, if it opens a popout, `owns`) and use the existing per-screen visibility preferences. Settings and Power must always stay visible.
- Add a labeled icon card for the component under **Enabled UI elements** in the Settings flyout (`src/ui/settings/elements.rs`). Keep the system tray first and the cards in a three-column grid. Highlight enabled cards with the existing muted styling. Clicking a card must update the current screen immediately and persist the choice.
- Keep component visibility controls in Settings. Leave them out of the taskbar right-click menu.

## Code

- Keep the build clean: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test` must pass (CI runs them).
- Simple, readable code first. Files stay around 500 lines or less and functions around 80; split by topic (see how `ui/launcher/`, `ui/dashboard/`, `state/` and `sys/worker/` are organized).
- `src/ui/` never calls Win32 and never blocks. Anything that talks to Windows lives in `src/sys/` and is reached through `Cmd` / `Update`. Anything that can block for long (PrintWindow, launches, image decoding, web requests) runs on its own thread, not on the worker.
- New `unsafe` gets a `// SAFETY:` comment saying why it's sound. Prefer one small `unsafe` per FFI call inside a safe function.
- Log with `log::warn!` / `log::error!` (and `log::debug!` for diagnostics) instead of `eprintln!`; the release build has no console. Use `let _ =` only where a failure really doesn't matter.
- No `unwrap` / `expect` / indexing on data from Windows, files or the network.
- Release replaced images with `cx.drop_image` (see `state::apply::release`): GPUI keeps every image it has drawn otherwise.
- Settings the user edits belong in `config.toml` (`src/config.rs`; document new options in README.md and `config.example.toml`, a test checks this). Things caelum remembers on its own belong in `state.toml` (`src/prefs.rs`).
- Add unit tests for pure logic. Tests must never write to the real data folder.
