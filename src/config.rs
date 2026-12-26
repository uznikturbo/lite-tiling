use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const APP_DIR_NAME: &str = "lite-tiling";
const CONFIG_FILE_NAME: &str = "config.kdl";

const DEFAULT_CONFIG_CONTENT: &str = r#" 
layout {
	gaps 8
	outer-gaps 8

	default-column-width 0.5

	preset-column-widths 0.33 0.5 0.67 1.0

	center-focused-column "on-overflow"
}

output "DISPLAY1" {
	scale "auto"
}

window-rule {
	match app-id="CalculatorApp.exe"
	floating true
}

window-rule {
	match app-id="Taskmgr.exe"
	floating true
}

window-rule {
	match app-id="mstsc.exe"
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

binds {
	Alt+Return { spawn "wt.exe"; }
	Alt+Q { close-window; }

	Alt+H { focus-column-left; }
	Alt+L { focus-column-right; }

	Alt+Shift+H { move-column-left; }
	Alt+Shift+L { move-column-right; }

	Alt+R { switch-preset-column-width; }
	Alt+F { maximize-column; }
	Alt+Shift+Space { toggle-floating; }

	Alt+Shift+R { reload-config; }
	Alt+Ctrl+R { retile; }
	Alt+Shift+Q { quit; }
"#;

pub fn app_data_dir() -> Option<PathBuf> {
    let base = env::var_os("APPDATA").map(PathBuf::from)?;
    let dir = base.join(APP_DIR_NAME);
    if !dir.exists() {
        fs::create_dir_all(&dir).ok()?;
    }
    Some(dir)
}

pub fn default_config_path() -> Option<PathBuf> {
    Some(app_data_dir()?.join(CONFIG_FILE_NAME))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterMode {
    Never,
    Always,
    OnOverflow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutputScale {
    Auto,
    Fixed(f32),
}

#[derive(Clone, Debug)]
pub struct LayoutConfig {
    pub gaps: f32,
    pub outer_gaps: f32,
    pub default_column_width: f32,
    pub preset_column_widths: Vec<f32>,
    pub center_focused_column: CenterMode,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            gaps: 8.0,
            outer_gaps: 8.0,
            default_column_width: 0.5,
            preset_column_widths: vec![0.33, 0.5, 0.67, 1.0],
            center_focused_column: CenterMode::OnOverflow,
        }
    }
}

#[derive(Clone, Debug)]
pub struct OutputConfig {
    pub name: String,
    pub scale: OutputScale,
}

#[derive(Clone, Debug, Default)]
pub struct WindowRule {
    pub app_id: Option<String>,
    pub title: Option<String>,
    pub floating: Option<bool>,
    pub default_column_width: Option<f32>,
}

impl WindowRule {
    pub fn matches(&self, app_id: &str, title: &str) -> bool {
        if self.app_id.is_none() && self.title.is_none() {
            return false;
        }
        if let Some(ref target_app) = self.app_id {
            if !app_id.eq_ignore_ascii_case(target_app) {
                return false;
            }
        }
        if let Some(ref target_title) = self.title {
            if !title.to_lowercase().contains(&target_title.to_lowercase()) {
                return false;
            }
        }
        true
    }
}

#[derive(Clone, Debug)]
pub enum Action {
    Spawn(String),
    CloseWindow,
    FocusColumnLeft,
    FocusColumnRight,
    MoveColumnLeft,
    MoveColumnRight,
    SwitchPresetColumnWidth,
    MaximizeColumn,
    ToggleFloating,
    ReloadConfig,
    Retile,
    Quit,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Modifiers {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub win: bool,
}

#[derive(Clone, Debug)]
pub struct Bind {
    pub id: i32,
    pub modifiers: Modifiers,
    pub vk: u32,
    pub action: Action,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub layout: LayoutConfig,
    pub outputs: Vec<OutputConfig>,
    pub window_rules: Vec<WindowRule>,
    pub binds: Vec<Bind>,
    pub source_path: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            layout: LayoutConfig::default(),
            outputs: Vec::new(),
            window_rules: Vec::new(),
            binds: default_binds(),
            source_path: None,
        }
    }
}

impl Config {
    pub fn load_default() -> Self {
        if let Some(path) = default_config_path() {
            if !path.exists() {
                let _ = fs::write(&path, DEFAULT_CONFIG_CONTENT);
            }
            if let Ok(content) = fs::read_to_string(&path) {
                let mut cfg = Self::parse(&content);
                cfg.source_path = Some(path);
                return cfg;
            }
        }
        Self::default()
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("Unable to read {}: {e}", path.display()))?;
        let mut cfg = Self::parse(&content);
        cfg.source_path = Some(path.to_path_buf());
        Ok(cfg)
    }

    pub fn output_scale_for(&self, device_name: &str) -> Option<f32> {
        let short = device_name
            .trim_start_matches("\\\\.\\")
            .trim_start_matches("//./");
        for out in &self.outputs {
            if out.name.eq_ignore_ascii_case(device_name) || out.name.eq_ignore_ascii_case(short) {
                return match out.scale {
                    OutputScale::Auto => None,
                    OutputScale::Fixed(s) if s > 0.25 && s <= 5.0 => Some(s),
                    OutputScale::Fixed(_) => None,
                };
            }
        }
        None
    }

    pub fn is_floating_rule(&self, app_id: &str, title: &str) -> Option<bool> {
        let mut result = None;
        for rule in &self.window_rules {
            if rule.matches(app_id, title) {
                if let Some(f) = rule.floating {
                    result = Some(f);
                }
            }
        }
        result
    }

    pub fn column_width_rule(&self, app_id: &str, title: &str) -> Option<f32> {
        let mut result = None;
        for rule in &self.window_rules {
            if rule.matches(app_id, title) {
                if let Some(w) = rule.default_column_width {
                    result = Some(w.clamp(0.1, 1.0));
                }
            }
        }
        result
    }

    pub fn parse(input: &str) -> Self {
        let mut cfg = Config {
            layout: LayoutConfig::default(),
            outputs: Vec::new(),
            window_rules: Vec::new(),
            binds: Vec::new(),
            source_path: None,
        };

        let mut section = Section::Root;
        let mut next_bind_id = 1;

        for raw_line in input.lines() {
            let line = strip_comment(raw_line).trim();
            if line.is_empty() {
                continue;
            }

            if line == "}" {
                match section {
                    Section::Output(out) => cfg.outputs.push(out),
                    Section::WindowRule(rule) => cfg.window_rules.push(rule),
                    _ => {}
                }
                section = Section::Root;
                continue;
            }

            match section {
                Section::Root => {
                    if line.starts_with("layout") && line.ends_with('{') {
                        section = Section::Layout;
                    } else if line.starts_with("output") && line.ends_with('{') {
                        let rest = line
                            .trim_start_matches("output")
                            .trim_end_matches('{')
                            .trim();
                        let name = unquote(rest).to_string();
                        if !name.is_empty() {
                            section = Section::Output(OutputConfig {
                                name,
                                scale: OutputScale::Auto,
                            });
                        }
                    } else if line.starts_with("window-rule") && line.ends_with('{') {
                        section = Section::WindowRule(WindowRule::default());
                    } else if line.starts_with("binds") && line.ends_with('{') {
                        section = Section::Binds;
                    }
                }
                Section::Layout => {
                    parse_layout_line(line, &mut cfg.layout);
                }
                Section::Output(ref mut out) => {
                    parse_output_line(line, out);
                }
                Section::WindowRule(ref mut rule) => {
                    parse_window_rule_line(line, rule);
                }
                Section::Binds => {
                    if let Some(bind) = parse_bind_line(line, next_bind_id) {
                        cfg.binds.push(bind);
                        next_bind_id += 1;
                    }
                }
            }
        }

        if cfg.binds.is_empty() {
            cfg.binds = default_binds();
        }
        if cfg.layout.preset_column_widths.is_empty() {
            cfg.layout.preset_column_widths = vec![0.33, 0.5, 0.67, 1.0];
        }

        cfg
    }
}

enum Section {
    Root,
    Layout,
    Output(OutputConfig),
    WindowRule(WindowRule),
    Binds,
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_quotes = !in_quotes,
            b'/' if !in_quotes && i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                return &line[..i];
            }
            _ => {}
        }
        i += 1;
    }
    line
}

fn unquote(s: &str) -> &str {
    let s = s.trim().trim_end_matches(';').trim();
    s.strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
        .unwrap_or(s)
}

fn parse_layout_line(line: &str, layout: &mut LayoutConfig) {
    let clean = line.trim_end_matches(';').trim();
    let mut parts = clean.split_whitespace();
    let Some(key) = parts.next() else {
        return;
    };

    match key {
        "gaps" => {
            if let Some(v) = parts.next().and_then(|s| s.parse::<f32>().ok()) {
                layout.gaps = v.max(0.0);
            }
        }
        "outer-gaps" => {
            if let Some(v) = parts.next().and_then(|s| s.parse::<f32>().ok()) {
                layout.outer_gaps = v.max(0.0);
            }
        }
        "default-column-width" => {
            if let Some(v) = parts.next().and_then(|s| s.parse::<f32>().ok()) {
                layout.default_column_width = v.clamp(0.1, 1.0);
            }
        }
        "preset-column-widths" => {
            let widths: Vec<f32> = parts
                .filter_map(|s| s.parse::<f32>().ok())
                .map(|w| w.clamp(0.1, 1.0))
                .collect();
            if !widths.is_empty() {
                layout.preset_column_widths = widths;
            }
        }
        "center-focused-column" => {
            if let Some(raw) = parts.next() {
                layout.center_focused_column = match unquote(raw) {
                    "never" => CenterMode::Never,
                    "always" => CenterMode::Always,
                    "on-overflow" => CenterMode::OnOverflow,
                    _ => layout.center_focused_column,
                };
            }
        }
        _ => {}
    }
}

fn parse_output_line(line: &str, out: &mut OutputConfig) {
    let clean = line.trim_end_matches(';').trim();
    let mut parts = clean.split_whitespace();
    let Some(key) = parts.next() else {
        return;
    };

    if key == "scale" {
        if let Some(raw) = parts.next() {
            let val = unquote(raw);
            if val.eq_ignore_ascii_case("auto") {
                out.scale = OutputScale::Auto;
            } else if let Ok(s) = val.parse::<f32>() {
                out.scale = OutputScale::Fixed(s);
            }
        }
    }
}

fn parse_window_rule_line(line: &str, rule: &mut WindowRule) {
    let clean = line.trim_end_matches(';').trim();
    if let Some(rest) = clean.strip_prefix("match") {
        let rest = rest.trim();
        if let Some(val) = extract_attr(rest, "app-id") {
            rule.app_id = Some(val);
        }
        if let Some(val) = extract_attr(rest, "title") {
            rule.title = Some(val);
        }
        return;
    }

    let mut parts = clean.split_whitespace();
    let Some(key) = parts.next() else {
        return;
    };

    match key {
        "floating" => {
            if let Some(v) = parts.next() {
                rule.floating = match v {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => rule.floating,
                };
            }
        }
        "default-column-width" => {
            if let Some(v) = parts.next().and_then(|s| s.parse::<f32>().ok()) {
                rule.default_column_width = Some(v.clamp(0.1, 1.0));
            }
        }
        _ => {}
    }
}

fn extract_attr(s: &str, attr: &str) -> Option<String> {
    let prefix = format!("{attr}=");
    let start = s.find(&prefix)? + prefix.len();
    let rest = s[start..].trim_start();
    if let Some(after_quote) = rest.strip_prefix('"') {
        let end = after_quote.find('"')?;
        Some(after_quote[..end].to_string())
    } else {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        Some(rest[..end].to_string())
    }
}

fn parse_bind_line(line: &str, id: i32) -> Option<Bind> {
    let brace_open = line.find('{')?;
    let brace_close = line.rfind('}')?;
    if brace_close <= brace_open {
        return None;
    }

    let combo_str = line[..brace_open].trim();
    let action_str = line[brace_open + 1..brace_close]
        .trim()
        .trim_end_matches(';')
        .trim();
    
    let (modifiers, vk) = parse_key_combo(combo_str)?;
    let action = parse_action(action_str)?;

    Some(Bind {
        id,
        modifiers,
        vk,
        action,
    })
}

fn parse_key_combo(combo: &str) -> Option<(Modifiers, u32)> {
    let mut mods = Modifiers::default();
    let mut key_part = None;

    for token in combo.split('+') {
        let t = token.trim();
        match t.to_ascii_lowercase().as_str() {
            "alt" => mods.alt = true,
            "ctrl" | "control" => mods.ctrl = true,
            "shift" => mods.shift = true,
            "win" | "super" | "mod" => mods.win = true,
            _ => key_part = Some(t),
        }
    }

    let vk = key_name_to_vk(key_part?)?;
    Some((mods, vk))
}

fn key_name_to_vk(name: &str) -> Option<u32> {
    if name.len() == 1 {
        let ch = name.chars().next()?.to_ascii_uppercase();
        if ch.is_ascii_alphanumeric() {
            return Some(ch as u32);
        }
    }

    match name.to_ascii_lowercase().as_str() {
        "return" | "enter" => Some(0x0D),
        "space" => Some(0x20),
        "tab" => Some(0x09),
        "espace" | "esc" => Some(0x1B),
        "backspace" => Some(0x08),
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        "comma" | "," => Some(0xBC),
        "period" | "." => Some(0xBE),
        "minus" | "-" => Some(0xBD),
        "equal" | "plus" | "=" => Some(0xBB),
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        _ => None,
    }
}

fn parse_action(s: &str) -> Option<Action> {
    if let Some(rest) = s.strip_prefix("spawn") {
        let cmd = unquote(rest).to_string();
        if !cmd.is_empty() {
            return Some(Action::Spawn(cmd));
        }
        return None;
    }
    
    match s {
        "close-window" => Some(Action::CloseWindow),
        "focus-column-left" => Some(Action::FocusColumnLeft),
        "focus-column-right" => Some(Action::FocusColumnRight),
        "move-column-left" => Some(Action::MoveColumnLeft),
        "move-column-right" => Some(Action::MoveColumnRight),
        "switch-preset-column-width" => Some(Action::SwitchPresetColumnWidth),
        "maximize-column" => Some(Action::MaximizeColumn),
        "reload-config" => Some(Action::ReloadConfig),
        "retile" => Some(Action::Retile),
        "quit" => Some(Action::Quit),
        _ => None,
    }
}

fn default_binds() -> Vec<Bind> {
    let items = [
        ("Alt+Return", Action::Spawn("wt.exe".to_string())),
        ("Alt+Q", Action::CloseWindow),
        ("Alt+H", Action::FocusColumnLeft),
        ("Alt+L", Action::FocusColumnRight),
        ("Alt+Shift+H", Action::MoveColumnLeft),
        ("Alt+Shift+L", Action::MoveColumnRight),
        ("Alt+R", Action::SwitchPresetColumnWidth),
        ("Alt+F", Action::MaximizeColumn),
        ("Alt+Shift+Space", Action::ToggleFloating),
        ("Alt+Shift+R", Action::ReloadConfig),
        ("Alt+Ctrl+R", Action::Retile),
        ("Alt+Shift+Q", Action::Quit),
    ];

    items
        .into_iter()
        .enumerate()
        .filter_map(|(i, (combo, action))| {
            let (modifiers, vk) = parse_key_combo(combo)?;
            Some(Bind {
                id: (i + 1) as i32,
                modifiers,
                vk,
                action,
            })
        })
        .collect()
}

