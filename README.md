# lite-tiling

A lightweight, **niri**-style scrolling tiling window manager for **Windows 11**, written in **Rust** using the raw **Win32 API** (`windows-sys`) with zero frameworks and no external config parser dependecies.

Event-driven (`SetWinEventHook` + `GetMessageW`), targeting minimal RAM usage (~7MB) and ~0% CPU when idle.

---

## Features

- **Horizontal scrolling column strip (niri-style):** independent column list and scroll offset per monitor.
- **Per-Monitor DPI Awareness V2:** scales logical pixel gaps separately for each monitor using `GetDpiForMonitor` (100%, 125%, 150%, etc.).
- **Win 11 invisible border compensation:** computes and substract DWM shadow/border offsets via `DWMWA_EXTENDED_FRAME_BOUNDS` so windows align cleanly with no extra gaps.
- **Atomic window placement:** repositions all windows in a single pass using `BeginDeferWindowPos` / `DeferWindowPos` / `EndDeferWindowPos`.
- **Smooth scroll animations:** ease-out interpolation driven by a 16 ms (~60FPS) `SetTimer` that only runs while the strip in moving and kills itself immediately once settled.
- **Native active window border:** hightlights the focused window via `DWMWA_BORDER_COLOR`, respecting Window11 rounded corners.
- **Window filtering:** ignores hidden, minimized, `cloaked` windows (UWP apps and windows on other virtual desktops), `WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`, and owned dialogs without `WS_EX_APPWINDOW`.
- **Single config with hot-reload:** custom lightweight `std`-only parser for `config.kdl` stored in `%APPDATA\lite-tiling\config.kdl`.

---

## Requirements

- **OS:** Windows 11 (works on Windows 10 as well, except `DWMWA_BORDER_COLOR`, which is Windows 11+).
- **Toolchain:** Rush (2021 edition) and Cargo.
- **Dependencies:** only `windows-sys = "0.59"` with the following features:
  - `Win32_Foundation`
  - `Win32_Graphics_Dwm`
  - `Win32_Graphics_Gdi`
  - `Win32_System_Threading`
  - `Win32_UI_Accessibility`
  - `Win32_UI_HiDpi`
  - `Win32_UI_Input_KeyboardAndMouse`
  - `Win32_UI_WindowsAndMessaging`

---

## Build & Run

```bash
# Release build (optimized for size with LTO and stripped symbols)
cargo build --release

# Run directly from source
cargo run
```

The compiled executable is placed in `target/release/lite-tiling.exe`.

On first launch, `lite-tiling` automatically creates `%APPDATA%\lite-tiling\` and writes a default `config.kdl` if one does not already exist.

---

## Project Structure

```text
lite-tiling/
├── src/
│   ├── main.rs      # entry point, message loop, action dispatch
│   ├── config.rs    # config types, config.kdl parser, built-in defaults
│   ├── hooks.rs     # WinEvent hooks and global hotkey registration
│   ├── layout.rs    # per-monitor column strips, focus, scrolling, animation
│   └── win32.rs     # Win32 helpers: monitors, windows, DPI, DWM, placement
├── Cargo.toml       # package manifest and release profile
├── Cargo.lock       # locked dependency versions
├── config.kdl       # example configuration
├── .gitignore
└── README.md
```

---

## Configuration (`%APPDATA%\lite-tiling\config.kdl`)

### `layout`

| Key | Default | Description |
| --- | --- | --- |
| `gaps` | `8` | Inner gap between columns (logical pixels). |
| `outer-gaps` | `8` | Outer padding from the monitor work area edges (logical pixels). |
| `default-column-width` | `0.5` | Fraction of the work area width for new columns (`0.1` .. `1.0`). | 
| `preset-column-widths` | `0.33 0.5 0.67 1.0` | Width presets cycled by `switch-preset-column-width`. |
| `center-focused-column` | `"on-overflow"` | Scroll mode: `"never"`, `"always"`, or `"on-overflow"` (snaps the focused column to the viewport edge). |

### `output`

Override the system DPI scale for a specific monitor by device name (e.g. `DISPLAY1` or `\\.\DISPLAY1`):

```kdl
output "DISPLAY1" {
    scale "auto"
}
```

### `window-rule`

Matches windows by executable name (`app-id`, case-insensitive) and/or title substring (`title`):

```kdl
window-rule {
    match app-id="Taskmgr.exe"
    floating true
}

window-rule {
    match title="Settings"
    floating true
}

window-rule {
    match app-id="Code.exe"
    default-column-width 0.67
}
```

### `binds`

Syntax: `<Modifiers>+<Key> { <action>; }`
Supported modifiers: `Alt`, `Ctrl` (`Control`), `Shift`, `Win` (`Super`, `Mod`).

> Default bindings use `Alt` because mose `Win+*` shortcuts are reserved by Windows when using `RegisterHotKey`.

Available actions:
- `spawn "<command>"` - launch an executable (e.g. `spawn "wt.exe"`).
- `close-window` - send `WM_CLOSE` to the active window.
- `focus-column-left` / `focus-column-right` - move focus along the strip.
- `move-column-left` / `move-column-right` - swap the active column left or right.
- `switch-preset-column-width` - cycle the active column through `preset-column-widths`.
- `maximize-column` - toggle the active column between `1.0` width and its previous width.
- `toggle-floating` - toggle floating mode for the active window.
- `reload-config` - reload `config.kdl`, re-register hotkeys, and retile.
- `retile` - force a full layout sync and reposition.
- `quit` - cleanly unhook events, unregister hotkeys, reset border color, and exit.

---

## Default Keybindings

| Shortcut | Action |
| --- | --- |
| `Alt + Enter` | Spawn Windows Terminal (`wt.exe`) |
| `Alt + Q` | Close active window |
| `Alt + H` / `Alt + L` | Focus column left / right |
| `Alt + Shift + H` / `Alt + Shift + L` | Move column left / right |
| `Alt + R` | Cycle column width preset |
| `Alt + F` | Toggle maximize column |
| `Alt + Shift + Space` | Toggle floating for active window |
| `Alt + Shift + R` | Reload `config.kdl` |
| `Alt + Ctrl + R` | Force retile |
| `Alt + Shift + Q` | Quit |

---

## How it works

1. **Startup:** enables `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`, loads `%APPDATA%\lite-tiling\config.kdl`, registers hotkeys, and runs the initial layout pass.
2. **Event loop:** `SetWinEventHook` listens for `CREATE`, `SHOW`, `HIDE`, `DESTROY`, `FOREGROUND`, `MINIMIZESTART`/`END`, and `MOVESIZEEND`. A coalescing atomic flag collapses bursts of events into a single `WM_RETILE` message sent via `PostThreadMessageW`.
3. **Column sizing:** each column width accounts for inner gaps (`(view_w+inner) * width_ratio - inner`) so two `0.5` columns fit the viewport evenly without overflowing.
4. **Animation:** `scroll_x` stores the target offset while `current_scroll_x` eases toward it (`diff * 0.25`) on `WM_TIMER` tick every 16 ms. The timer is killed as soon as the delta is <= `0.5 px`.
5. **Cleanup:** `EventHooks`, `HotkeyManager`, and `LayoutManager` clean up via `Drop`, restoring the default DWM border color on exit.
