# Agent instructions

## Taskbar components

- Make every new taskbar component hideable per screen. Register it in `TaskbarElement` and use the existing per-screen visibility preferences. Settings and Power must always stay visible.
- Add a labeled icon card for the component under **Enabled UI elements** in the Settings flyout. Keep the system tray first and the cards in a three-column grid. Highlight enabled cards with the existing muted styling. Clicking a card must update the current screen immediately and persist the choice.
- Keep component visibility controls in Settings. Leave them out of the taskbar right-click menu.
