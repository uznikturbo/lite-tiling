use std::collections::{HashMap, HashSet};

use crate::config::{CenterMode, Config};
use crate::win32::{
    apply_placements, focus_window, get_foreground_window, get_manageable_windows, get_monitors,
    get_window_exe_name, get_window_rect, get_window_title, MonitorInfo, WindowPlacement,
    set_window_border_color,
};

const ACTIVE_BORDER_COLOR: u32 = 0x7FC8FF;

#[derive(Clone, Debug)]
struct Column {
    hwnd: isize,
    width_ratio: f32,
    saved_width_ratio: Option<f32>,
}

#[derive(Clone, Debug, Default)]
struct MonitorStrip {
    columns: Vec<Column>,
    focused_idx: usize,
    scroll_x: i32,
    current_scroll_x: f32,
}

impl MonitorStrip {
    fn index_of(&self, hwnd: isize) -> Option<usize> {
        self.columns.iter().position(|c| c.hwnd == hwnd)
    }

    fn clamp_focus(&mut self) {
        if self.columns.is_empty() {
            self.focused_idx = 0;
        } else if self.focused_idx >= self.columns.len() {
            self.focused_idx = self.columns.len() - 1;
        }
    }
}

pub struct LayoutManager {
    strips: HashMap<isize, MonitorStrip>,
    manual_floating: HashMap<isize, bool>,
    last_focused: Option<isize>,
}

impl LayoutManager {
    pub fn new() -> Self {
        Self {
            strips: HashMap::new(),
            manual_floating: HashMap::new(),
            last_focused: None,
        }
    }
    
    pub fn needs_animation(&self) -> bool {
        self.strips
            .values()
            .any(|s| (s.scroll_x as f32 - s.current_scroll_x).abs() > 0.5)
    }

    pub fn tick_animations(&mut self, config: &Config) -> bool {
        let mut animating = false;
        let speed = 0.18;

        for strip in self.strips.values_mut() {
            let diff = strip.scroll_x as f32 - strip.current_scroll_x;
            if diff.abs() > 0.5 {
                strip.current_scroll_x += diff * speed;
                animating = true;
            } else {
                strip.current_scroll_x = strip.scroll_x as f32;
            }
        }
        
        let monitors = get_monitors();
        self.apply_all(&monitors, config);
        animating
    }

    pub fn sync_and_apply(&mut self, config: &Config) {
        let monitors = get_monitors();
        if monitors.is_empty() {
            return;
        }

        let live_windows = get_manageable_windows();
        let live_set: HashSet<isize> = live_windows.iter().copied().collect();

        self.manual_floating.retain(|hwnd, _| live_set.contains(hwnd));

        let mut tiled_set: HashSet<isize> = HashSet::new();
        let mut window_monitor: HashMap<isize, isize> = HashMap::new();

        for &hwnd in &live_windows {
            if self.is_window_floating(hwnd, config) {
                continue;
            }
            tiled_set.insert(hwnd);
            window_monitor.insert(hwnd, find_monitor_for_window(hwnd, &monitors));
        }

        for strip in self.strips.values_mut() {
            strip.columns.retain(|c| tiled_set.contains(&c.hwnd));
            strip.clamp_focus();
        }

        let valid_monitors: HashSet<isize> = monitors.iter().map(|m| m.handle).collect();
        self.strips.retain(|h, _| valid_monitors.contains(h));

        let mut known_windows: HashSet<isize> = HashSet::new();
        for strip in self.strips.values() {
            for col in &strip.columns {
                known_windows.insert(col.hwnd);
            }
        }

        for &hwnd in &live_windows {
            if !tiled_set.contains(&hwnd) || known_windows.contains(&hwnd) {
                continue;
            }

            let mon_handle = window_monitor[&hwnd];
            let app_id = get_window_exe_name(hwnd);
            let title = get_window_title(hwnd);
            let width_ratio = config
                .column_width_rule(&app_id, &title)
                .unwrap_or(config.layout.default_column_width);
            
            let strip = self.strips.entry(mon_handle).or_default();
            let insert_idx = if strip.columns.is_empty() {
                0
            } else {
                (strip.focused_idx + 1).min(strip.columns.len())
            };

            strip.columns.insert(
                insert_idx,
                Column {
                    hwnd,
                    width_ratio,
                    saved_width_ratio: None,
                },
            );
            strip.focused_idx = insert_idx;
        }

        if let Some(fg) = get_foreground_window() {
            for strip in self.strips.values_mut() {
                if let Some(idx) = strip.index_of(fg) {
                    strip.focused_idx = idx;
                }
            }
        }

        self.apply_all(&monitors, config);
        self.update_active_border(get_foreground_window());
    }

    pub fn focus_column_left(&mut self, config: &Config) {
        self.shift_focus(-1, config);
    }

    pub fn focus_column_right(&mut self, config: &Config) {
        self.shift_focus(1, config);
    }

    pub fn move_column_left(&mut self, config: &Config) {
        self.move_column(-1, config);
    }

    pub fn move_column_right(&mut self, config: &Config) {
        self.move_column(1, config);
    }

    pub fn switch_preset_column_width(&mut self, config: &Config) {
        let Some((mon_handle, idx)) = self.active_column_location() else {
            return;
        };
        let presets = &config.layout.preset_column_widths;
        if presets.is_empty() {
            return;
        }

        if let Some(strip) = self.strips.get_mut(&mon_handle) {
            let col = &mut strip.columns[idx];
            let next_width = presets
                .iter()
                .copied()
                .find(|&w| w > col.width_ratio + 0.02)
                .unwrap_or(presets[0]);
            col.width_ratio = next_width;
            col.saved_width_ratio = None;
        }

        self.apply_monitor_by_handle(mon_handle, config);
    }

    pub fn maximize_column(&mut self, config: &Config) {
        let Some((mon_handle, idx)) = self.active_column_location() else {
            return;
        };

        if let Some(strip) = self.strips.get_mut(&mon_handle) {
            let col = &mut strip.columns[idx];
            if let Some(prev) = col.saved_width_ratio.take() {
                col.width_ratio = prev;
            } else {
                col.saved_width_ratio = Some(col.width_ratio);
                col.width_ratio = 1.0;
            }
        }

        self.apply_monitor_by_handle(mon_handle, config);
    }

    pub fn update_active_border(&mut self, hwnd: Option<isize>) {
        if self.last_focused == hwnd {
            return;
        }
        if let Some(prev) = self.last_focused.take() {
            set_window_border_color(prev, None);
        }
        if let Some(curr) = hwnd {
            set_window_border_color(curr, Some(ACTIVE_BORDER_COLOR));
            self.last_focused = Some(curr);
        }
    }

    pub fn toggle_floating(&mut self, config: &Config) {
        let Some(hwnd) = get_foreground_window() else {
            return;
        };
        let currently_floating = self.is_window_floating(hwnd, config);
        self.manual_floating.insert(hwnd, !currently_floating);
        self.sync_and_apply(config);
    }

    pub fn retile(&mut self, config: &Config) {
        self.sync_and_apply(config);
    }

    fn shift_focus(&mut self, delta: isize, config: &Config) {
        let Some((mon_handle, idx)) = self.active_column_location() else {
            return;
        };

        let target_hwnd = {
            let Some(strip) = self.strips.get_mut(&mon_handle) else {
                return;
            };
            if strip.columns.is_empty() {
                return;
            }
            let len = strip.columns.len() as isize;
            let new_idx = (idx as isize + delta).clamp(0, len - 1) as usize;
            strip.focused_idx = new_idx;
            strip.columns[new_idx].hwnd
        };

        self.apply_monitor_by_handle(mon_handle, config);
        focus_window(target_hwnd);
        self.update_active_border(Some(target_hwnd));
    }

    fn move_column(&mut self, delta: isize, config: &Config) {
        let Some((mon_handle, idx)) = self.active_column_location() else {
            return;
        };

        let changed = {
            let Some(strip) = self.strips.get_mut(&mon_handle) else {
                return;
            };
            let len = strip.columns.len() as isize;
            let new_idx = (idx as isize + delta).clamp(0, len - 1) as usize;
            if new_idx == idx {
                false
            } else {
                strip.columns.swap(idx, new_idx);
                strip.focused_idx = new_idx;
                true
            }
        };
        
        if changed {
            self.apply_monitor_by_handle(mon_handle, config);
        }
    }

    fn active_column_location(&mut self) -> Option<(isize, usize)> {
        if let Some(fg) = get_foreground_window() {
            for (&mon_handle, strip) in &mut self.strips {
                if let Some(idx) = strip.index_of(fg) {
                    strip.focused_idx = idx;
                    return Some((mon_handle, idx));
                }
            }
        }

        for (&mon_handle, strip) in &self.strips {
            if !strip.columns.is_empty() {
                return Some((mon_handle, strip.focused_idx.min(strip.columns.len() - 1)));
            }
        }

        None
    }

    fn is_window_floating(&self, hwnd: isize, config: &Config) -> bool {
        if let Some(&forced) = self.manual_floating.get(&hwnd) {
            return forced;
        }
        let app_id = get_window_exe_name(hwnd);
        let title = get_window_title(hwnd);
        config.is_floating_rule(&app_id, &title).unwrap_or(false)
    }

    fn apply_monitor_by_handle(&mut self, mon_handle: isize, config: &Config) {
        let monitors = get_monitors();
        if let Some(mon) = monitors.iter().find(|m| m.handle == mon_handle) {
            let mut placements = Vec::new();
            self.collect_monitor_placements(mon, config, &mut placements);
            apply_placements(&placements);
        }
    }

    fn apply_all(&mut self, monitors: &[MonitorInfo], config: &Config) {
        let mut placements = Vec::new();
        for mon in monitors {
            self.collect_monitor_placements(mon, config, &mut placements);
        }
        apply_placements(&placements);
    }

    fn collect_monitor_placements(
        &mut self,
        mon: &MonitorInfo,
        config: &Config,
        out: &mut Vec<WindowPlacement>,
    ) {
        let Some(strip) = self.strips.get_mut(&mon.handle) else {
            return;
        };
        if strip.columns.is_empty() {
            return;
        }
        strip.clamp_focus();

        let scale = config
            .output_scale_for(&mon.device_name)
            .unwrap_or(mon.scale);

        let inner = (config.layout.gaps * scale).round() as i32;
        let outer = (config.layout.outer_gaps * scale).round() as i32;

        let view_x = mon.work_area.left + outer;
        let view_y = mon.work_area.top + outer;
        let view_w = (mon.work_area.width() - outer * 2).max(200);
        let view_h = (mon.work_area.height() - outer * 2).max(200);

        let mut cursor_x = 0i32;
        let mut spans: Vec<(i32, i32)> = Vec::with_capacity(strip.columns.len());
        for col in &strip.columns {
            let col_w = if col.width_ratio < 0.99 {
                ((view_w as f32 + inner as f32) * col.width_ratio - inner as f32).round() as i32
            } else {
                view_w
            };
            let clamped_w = col_w.max(150).min(view_w);
            spans.push((cursor_x, clamped_w));
            cursor_x += clamped_w + inner;
        }

        let total_strip_w = (cursor_x - inner).max(0);
        let (focus_x, focus_w) = spans[strip.focused_idx];

        let mut new_scroll = strip.scroll_x;
        match config.layout.center_focused_column {
            CenterMode::Always => {
                new_scroll = focus_x + focus_w / 2 - view_w / 2;
            }
            CenterMode::OnOverflow => {
                if total_strip_w <= view_w {
                    new_scroll = 0;
                } else if focus_x < new_scroll {
                    new_scroll = focus_x;
                } else if focus_x + focus_w > new_scroll + view_w {
                    new_scroll = focus_x + focus_w - view_w;
                }
            }
            CenterMode::Never => {
                if focus_x < new_scroll {
                    new_scroll = focus_x;
                } else if focus_x + focus_w > new_scroll + view_w {
                    new_scroll = focus_x + focus_w - view_w;
                }
            }
        }

        let max_scroll = (total_strip_w - view_w).max(0);
        strip.scroll_x = new_scroll.clamp(0, max_scroll);

        let render_scroll = strip.current_scroll_x.round() as i32;

        for (col, (col_x, col_w)) in strip.columns.iter().zip(spans.into_iter()) {
            let screen_x = view_x + col_x - render_scroll;
            out.push(WindowPlacement {
                hwnd: col.hwnd,
                x: screen_x,
                y: view_y,
                width: col_w,
                height: view_h
            });
        }
    }
}

fn find_monitor_for_window(hwnd: isize, monitors: &[MonitorInfo]) -> isize {
    if let Some(rect) = get_window_rect(hwnd) {
        let (cx, cy) = rect.center();
        if let Some(mon) = monitors.iter().find(|m| m.work_area.contains(cx, cy)) {
            return mon.handle;
        }
    }
    monitors[0].handle
}
