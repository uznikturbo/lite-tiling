use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    UnregisterHotKey, RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PostThreadMessageW, EVENT_OBJECT_CREATE, 
    EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE, EVENT_OBJECT_SHOW,
    EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART,
    OBJID_WINDOW, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
};
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};

use crate::config::{Bind, Modifiers};
use crate::win32::is_manageable_window;

pub const WM_RETILE: u32 = WM_APP + 1;

static TARGET_THREAD_ID: AtomicU32 = AtomicU32::new(0);
static RETILE_QUEUED: AtomicBool = AtomicBool::new(false);

pub fn clear_retile_flag() {
    RETILE_QUEUED.store(false, Ordering::SeqCst);
}

pub struct EventHooks {
    handles: Vec<HWINEVENTHOOK>,
}

impl EventHooks {
    pub fn install(thread_id: u32) -> Self {
        TARGET_THREAD_ID.store(thread_id, Ordering::SeqCst);
        RETILE_QUEUED.store(false, Ordering::SeqCst);

        let ranges = [
            (EVENT_OBJECT_CREATE, EVENT_OBJECT_SHOW),
            (EVENT_OBJECT_HIDE, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_DESTROY),
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_SYSTEM_MOVESIZEEND, EVENT_SYSTEM_MOVESIZEEND),
        ];

        let mut handles = Vec::with_capacity(ranges.len());
        unsafe {
            for (min_ev, max_ev) in ranges {
                let hook = SetWinEventHook(
                    min_ev,
                    max_ev,
                    null_mut(),
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if !hook.is_null() {
                    handles.push(hook);
                }
            }
        }

        Self { handles }
    }
}

impl Drop for EventHooks {
    fn drop(&mut self) {
        unsafe {
            for &hook in &self.handles {
                if !hook.is_null() {
                    UnhookWinEvent(hook);
                }
            }
        }
        self.handles.clear();
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if id_object != OBJID_WINDOW || id_child != 0 || hwnd.is_null() {
        return;
    }

    let always_notify = matches!(
        event,
        EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE | EVENT_SYSTEM_MINIMIZESTART
    );

    if !always_notify && !is_manageable_window(hwnd as isize) {
        return;
    }

    if RETILE_QUEUED
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        let tid = TARGET_THREAD_ID.load(Ordering::SeqCst);
        if tid != 0 {
            PostThreadMessageW(tid, WM_RETILE, 0, 0);
        }
    }
}

pub struct HotkeyManager {
    registered_ids: Vec<i32>,
}

impl HotkeyManager {
    pub fn new() -> Self {
        Self {
            registered_ids: Vec::new(),
        }
    }

    pub fn register_all(&mut self, binds: &[Bind]) {
        self.unregister_all();

        unsafe {
            for bind in binds {
                let mods = to_win32_modifiers(bind.modifiers) | MOD_NOREPEAT;
                if RegisterHotKey(null_mut(), bind.id, mods, bind.vk) != 0 {
                    self.registered_ids.push(bind.id);
                }
            }
        }
    }

    pub fn unregister_all(&mut self) {
        unsafe {
            for id in self.registered_ids.drain(..) {
                UnregisterHotKey(null_mut(), id);
            }
        }
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

fn to_win32_modifiers(m: Modifiers) -> u32 {
    let mut flags = 0u32;
    if m.alt {
        flags |= MOD_ALT;
    }
    if m.ctrl {
        flags |= MOD_CONTROL;
    }
    if m.shift {
        flags |= MOD_SHIFT;
    }
    if m.win {
        flags |= MOD_WIN;
    }
    flags
}
