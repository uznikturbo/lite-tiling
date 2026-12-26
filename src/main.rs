#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod hooks;
mod layout;
mod win32;

use std::mem::zeroed;
use std::process::Command;
use std::ptr::null_mut;

use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PostQuitMessage, MSG, WM_HOTKEY, KillTimer, SetTimer, WM_TIMER
};

use config::{Action, Config};
use hooks::{clear_retile_flag, EventHooks, HotkeyManager, WM_RETILE};
use layout::LayoutManager;
use win32::{close_window, enable_dpi_awareness, get_foreground_window};

impl Drop for LayoutManager {
    fn drop(&mut self) {
        self.update_active_border(None);
    }
}

fn main() {
    enable_dpi_awareness();

    let mut config = Config::load_default();

    let mut hotkeys = HotkeyManager::new();
    hotkeys.register_all(&config.binds);

    let mut layout = LayoutManager::new();
    layout.sync_and_apply(&config);

    let thread_id = unsafe { GetCurrentThreadId() };
    let _hooks = EventHooks::install(thread_id);

    unsafe {
        let mut msg: MSG = zeroed();
        const ANIM_TIMER_ID: usize = 1;
        let mut timer_active = false;
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                WM_RETILE => {
                    clear_retile_flag();
                    layout.sync_and_apply(&config);
                }
                WM_HOTKEY => {
                    let hotkey_id = msg.wParam as i32;
                    let action = config
                        .binds
                        .iter()
                        .find(|b| b.id == hotkey_id)
                        .map(|b| b.action.clone());

                    if let Some(action) = action {
                        handle_action(action, &mut config, &mut hotkeys, &mut layout);
                    }

                    if layout.needs_animation() && !timer_active {
                        SetTimer(null_mut(), ANIM_TIMER_ID, 16, None);
                        timer_active = true;
                    }
                }
                WM_TIMER => {
                    if !layout.tick_animations(&config) && timer_active {
                        KillTimer(null_mut(), ANIM_TIMER_ID);
                        timer_active = false;
                    }
                }
                _ => {}
            }
        }
    }
}

fn handle_action(
    action: Action,
    config: &mut Config,
    hotkeys: &mut HotkeyManager,
    layout: &mut LayoutManager,
) {
    match action {
        Action::Spawn(cmd) => spawn_command(&cmd),
        Action::CloseWindow => {
            if let Some(hwnd) = get_foreground_window() {
                close_window(hwnd);
            }
        }
        Action::FocusColumnLeft => layout.focus_column_left(config),
        Action::FocusColumnRight => layout.focus_column_right(config),
        Action::MoveColumnLeft => layout.move_column_left(config),
        Action::MoveColumnRight => layout.move_column_right(config),
        Action::SwitchPresetColumnWidth => layout.switch_preset_column_width(config),
        Action::MaximizeColumn => layout.maximize_column(config),
        Action::ToggleFloating => layout.toggle_floating(config),
        Action::ReloadConfig => {
            let reloaded = match &config.source_path {
                Some(path) => Config::load_from_path(path).unwrap_or_else(|_| Config::load_default()),
                None => Config::load_default(),
            };
            *config = reloaded;
            hotkeys.register_all(&config.binds);
            layout.retile(config);
        }
        Action::Retile => layout.retile(config),
        Action::Quit => unsafe {
            PostQuitMessage(0);
        },
    }
}

fn spawn_command(cmd: &str) {
    let mut parts = cmd.split_whitespace();
    let Some(program) = parts.next() else {
        return;
    };
    let _ = Command::new(program).args(parts).spawn();
}
