#![windows_subsystem = "windows"]

mod cal;
mod glass;
mod json;
mod lan;
mod update;
mod lunar_table;

use cal::{CalendarData, Date};
use json::Json;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::sync::mpsc::{self, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use std::mem::zeroed;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::time::{SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_NCRENDERING_POLICY, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, GetDC, GetStockObject,
    IntersectClipRect, InvalidateRect, ReleaseDC, RestoreDC, RoundRect, SaveDC, SelectObject, SetBkColor, SetBkMode, SetTextColor, SetWindowRgn, TextOutW,
    UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBRUSH, HDC, HFONT,
    NULL_PEN, PAINTSTRUCT, TRANSPARENT,
};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
use windows_sys::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts, WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, ReleaseCapture, SetCapture, SetFocus, VK_RETURN};

#[link(name = "user32")]
extern "system" {
    fn EnableWindow(hwnd: HWND, enable: i32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attr: *const core::ffi::c_void, owner: i32, name: *const u16) -> *mut core::ffi::c_void;
}
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows_sys::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, SHBrowseForFolderW, SHGetPathFromIDListW, Shell_NotifyIconW,
    ShellExecuteW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP,
    NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "DesktopBarNative";
const TRAY_MSG: u32 = WM_APP + 1;
const HOLIDAY_MSG: u32 = WM_APP + 2;
const LAN_OFFER_MSG: u32 = WM_APP + 3;
const LAN_OFFER_CLOSE: u32 = WM_APP + 4;
const TIMER_IDLE: usize = 1;
const TIMER_REST: usize = 2;
const TIMER_CMD: usize = 3;
const TIMER_GLOW: usize = 4;
const TIMER_TICK: usize = 5;
const TIMER_LAN: usize = 6;
const TIMER_SHARE: usize = 7;
const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const SHARE_TEXT_LIMIT: usize = 4000;

#[derive(Clone, Copy)]
struct Theme {
    name: &'static str,
    glass: u32,
    panel: u32,
    header: u32,
    line: u32,
    cyan: u32,
    text: u32,
    text_dim: u32,
    red: u32,
    blue: u32,
    tab_on: u32,
    today: u32,
    select: u32,
    offmonth: u32,
    offtext: u32,
    done: u32,
    stop: u32,
    fail: u32,
    radius: i32,
    radius_collapsed: i32,
}

const THEMES: [Theme; 3] = [
    Theme { name: "浅玻", glass: 0xD7E8F6, panel: 0xE7F2FA, header: 0xC5DDF0, line: 0x3E7FA0, cyan: 0x064E70, text: 0x071820, text_dim: 0x163444, red: 0x9E2424, blue: 0x0E4578, tab_on: 0xD2E8F6, today: 0xD4EAF6, select: 0xB7D7EC, offmonth: 0xE4F0F8, offtext: 0x1C3C4C, done: 0x0E6A48, stop: 0x2A4C58, fail: 0x9E2424, radius: 24, radius_collapsed: 18 },
    Theme { name: "深玻", glass: 0x1A2C3E, panel: 0x24384C, header: 0x142433, line: 0x6AA8C4, cyan: 0xA6EEFF, text: 0xF4FAFD, text_dim: 0xD5E6EE, red: 0xFFB0B0, blue: 0xB7D7FF, tab_on: 0x2C4660, today: 0x274056, select: 0x31506A, offmonth: 0x182838, offtext: 0xC5D6E0, done: 0x8AF0C4, stop: 0xD0DEE6, fail: 0xFFB0B0, radius: 22, radius_collapsed: 16 },
    Theme { name: "青玉", glass: 0x1C4440, panel: 0x275752, header: 0x163834, line: 0x6EC8BA, cyan: 0xB6FFE8, text: 0xF7FFFC, text_dim: 0xEEF9F5, red: 0xFFB0B0, blue: 0xC5EBE6, tab_on: 0x2F6660, today: 0x2A5C56, select: 0x347068, offmonth: 0x1A403C, offtext: 0xD7EBE6, done: 0x9DFFD4, stop: 0xD0E6E0, fail: 0xFFB0B0, radius: 24, radius_collapsed: 18 },
];

fn rgb(hex: u32) -> u32 {
    let r = (hex >> 16) & 0xFF;
    let g = (hex >> 8) & 0xFF;
    let b = hex & 0xFF;
    r | (g << 8) | (b << 16)
}

fn default_theme() -> Theme {
    THEMES.iter().copied().find(|t| t.name == "青玉").unwrap_or(THEMES[0])
}

fn theme_of(name: &str) -> Theme {
    let name = match name {
        "浅色" | "霜白" => "浅玻",
        "深色" | "墨线" => "深玻",
        other => other,
    };
    THEMES.iter().copied().find(|t| t.name == name).unwrap_or_else(default_theme)
}

#[derive(Clone)]
struct Todo {
    id: String,
    text: String,
    status: String,
    created: String,
    due: String,
    closed: String,
    progress: i32,
    history: Vec<TodoEvent>,
    shared: bool,
    share_from: String,
    share_name: String,
    share_with: Vec<(String, String)>,
    share_revoked: Vec<(String, String)>,
    share_closed: bool,
    updated: String,
    gone: bool,
}

#[derive(Clone)]
struct TodoEvent {
    at: String,
    kind: String,
    progress: i32,
    note: String,
}

fn note_event(at: String, kind: &str, note: String) -> TodoEvent {
    TodoEvent { at, kind: kind.into(), progress: -1, note }
}

#[derive(Clone)]
struct ShareNote {
    id: String,
    name: String,
    text: String,
    updated: String,
}

#[derive(Clone)]
struct Watch {
    id: String,
    name: String,
    path: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Todo,
    Project,
    Calendar,
    Lan,
    Share,
    Settings,
}

impl Tab {
    fn name(self) -> &'static str {
        match self {
            Tab::Todo => "待办",
            Tab::Project => "项目",
            Tab::Calendar => "日历",
            Tab::Lan => "互传",
            Tab::Share => "公告",
            Tab::Settings => "设置",
        }
    }
    fn parse(name: &str) -> Option<Tab> {
        match name {
            "待办" => Some(Tab::Todo),
            "项目" => Some(Tab::Project),
            "日历" => Some(Tab::Calendar),
            "互传" => Some(Tab::Lan),
            "公告" => Some(Tab::Share),
            "设置" => Some(Tab::Settings),
            _ => None,
        }
    }
}

#[derive(Clone)]
enum Hit {
    Collapse,
    Tab(Tab),
    AddTodo,
    TodoRow(String),
    TodoStatus(String, String),
    TodoDelete(String),
    TodoProgress(String, i32),
    RefreshWatch,
    BrowseWatch,
    AddWatch,
    OpenWatch(String),
    NoteWatch(String, String),
    EditWatch(String),
    RemoveWatch(String),
    PrevMonth,
    NextMonth,
    Day(Date),
    AddRemind,
    Style(String),
    RestMinus,
    RestPlus,
    AlphaTrack,
    Autostart(bool),
    FocusTodo,
    FocusWatch,
    FocusRemind,
    FocusRest,
    TodoShare(String),
    TodoUnshare(String),
    FocusLan,
    SaveLanName,
    FocusShare,
    SaveShare,
    CopyShare(String),
    PasteShare,
    LanPeer(String),
    SendLan,
    OpenInbox,
    ExportReport,
}

struct App {
    hwnd: HWND,
    edit_todo: HWND,
    edit_watch: HWND,
    edit_remind: HWND,
    edit_rest: HWND,
    edit_lan: HWND,
    edit_share: HWND,
    edit_share_peers: Vec<HWND>,
    font: HFONT,
    font_small: HFONT,
    font_bold: HFONT,
    root: PathBuf,
    todos: Vec<Todo>,
    watched: Vec<Watch>,
    notes: HashMap<String, (String, String)>,
    cal: CalendarData,
    theme: Theme,
    alpha: f64,
    rest_minutes: i32,
    autostart: bool,
    collapsed: bool,
    tab: Tab,
    full_w: i32,
    full_h: i32,
    selected: Date,
    range_from: Date,
    range_to: Date,
    range_pick: bool,
    cal_year: i32,
    cal_month: u32,
    expanded: HashSet<String>,
    hits: Vec<(RECT, Hit)>,
    scroll: i32,
    content_h: i32,
    drag: bool,
    drag_moved: bool,
    drag_dx: i32,
    drag_dy: i32,
    press: POINT,
    glowing: bool,
    glow_step: i32,
    rest_due: u64,
    alpha_drag: bool,
    slider: RECT,
    ui_ready: bool,
    tray_added: bool,
    watch_seen: HashMap<String, u64>,
    share_due: u64,
    share_seen: u64,
    share_text: String,
    share_updated: String,
    share_notes: Vec<ShareNote>,
    share_linked: HashSet<String>,
    lan: Option<lan::Lan>,
    lan_name: String,
    lan_peers: Vec<lan::Peer>,
    lan_selected: String,
    lan_status: String,
    lan_generation: u64,
    update_fetching: bool,
    update_next: u64,
    update_fails: u32,
    update_hold: u64,
    update_staged: Option<(PathBuf, String, u64, [u8; 32])>,
}

static mut APP: *mut App = null_mut();
static mut INSTANCE_MUTEX: *mut core::ffi::c_void = null_mut();
static mut EDIT_PROC: isize = 0;
static mut EDIT_FOCUSED: bool = false;
static mut EDIT_BRUSH: HBRUSH = null_mut();
static mut EDIT_BRUSH_COLOR: u32 = 0;

fn app() -> &'static mut App {
    unsafe { &mut *APP }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn stamp_from_unix(unix: i64) -> String {
    let secs = unix + 8 * 3600;
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let date = civil(days);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        date.0,
        date.1,
        date.2,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

fn now_stamp() -> String {
    stamp_from_unix(now_secs() as i64)
}

fn civil(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    y += if m <= 2 { 1 } else { 0 };
    (y as i32, m as u32, d as u32)
}

fn today() -> Date {
    let (y, m, d) = {
        let secs = now_secs() as i64 + 8 * 3600;
        civil(secs.div_euclid(86400))
    };
    Date { y, m, d }
}

fn parse_stamp(text: &str) -> Option<i64> {
    let date = Date::from_iso(text)?;
    let time = if text.len() >= 19 { &text[11..19] } else { "00:00:00" };
    let parts: Vec<_> = time.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: i64 = parts[0].parse().ok()?;
    let mi: i64 = parts[1].parse().ok()?;
    let s: i64 = parts[2].parse().ok()?;
    let days = {
        let dt = Date { y: date.y, m: date.m, d: date.d };
        // reuse add via iso math through calendar helper days
        let z = {
            let mut y = dt.y as i64;
            let m = dt.m as i64;
            let d = dt.d as i64;
            y -= if m <= 2 { 1 } else { 0 };
            let era = if y >= 0 { y } else { y - 399 } / 400;
            let yoe = y - era * 400;
            let mp = if m > 2 { m - 3 } else { m + 9 };
            let doy = (153 * mp + 2) / 5 + d - 1;
            let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
            era * 146097 + doe - 719468
        };
        z
    };
    Some(days * 86400 + h * 3600 + mi * 60 + s - 8 * 3600)
}

fn new_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(1);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{:x}{:04x}", n, seq & 0xFFFF)
}

fn data_dir(root: &Path) -> PathBuf {
    root.join("data")
}

fn read_json(path: &Path, default: Json) -> Json {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| json::parse(t.trim_start_matches('\u{feff}')))
        .unwrap_or(default)
}

fn write_json(path: &Path, value: &Json) -> bool {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if fs::write(&tmp, json::stringify(value)).is_err() {
        return false;
    }
    fs::rename(&tmp, path).is_ok()
}

fn folder_stamp(path: &str) -> u64 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn remember_watches(app: &mut App) {
    for item in &app.watched {
        app.watch_seen.insert(item.id.clone(), folder_stamp(&item.path));
    }
}

fn normalize_todo(item: &Json) -> Todo {
    let mut status = item.str_or("status", "");
    if !matches!(status.as_str(), "open" | "paused" | "done" | "stopped" | "failed") {
        status = if item.get("done").and_then(Json::as_bool).unwrap_or(false) {
            "done".into()
        } else {
            "open".into()
        };
    }
    let created = {
        let raw = item.str_or("created", "");
        if raw.is_empty() { now_stamp() } else { raw }
    };
    let due = {
        let raw = item.str_or("due", "");
        if raw.is_empty() { created.chars().take(10).collect() } else { raw }
    };
    let mut progress = item.get("progress").and_then(Json::as_i64).unwrap_or(if status == "done" { 100 } else { 0 }) as i32;
    progress = progress.clamp(0, 100);
    let mut history = Vec::new();
    if let Some(items) = item.get("history").and_then(Json::as_arr) {
        for h in items {
            let kind = h.str_or("status", "open");
            let event_progress = h.get("progress").and_then(Json::as_i64).unwrap_or(-1) as i32;
            history.push(TodoEvent {
                at: h.str_or("at", &created),
                kind,
                progress: event_progress,
                note: h.str_or("note", ""),
            });
        }
    }
    if history.is_empty() {
        history.push(TodoEvent { at: created.clone(), kind: "open".into(), progress: -1, note: String::new() });
        if status != "open" {
            let closed = item.str_or("closed", &created);
            history.push(TodoEvent { at: closed, kind: status.clone(), progress: -1, note: String::new() });
        }
    }
    let id = {
        let raw = item.str_or("id", "");
        if raw.is_empty() { new_id() } else { raw }
    };
    Todo {
        id,
        text: item.str_or("text", "").trim().to_string(),
        status: status.clone(),
        created,
        due,
        closed: if status == "open" { String::new() } else { item.str_or("closed", "") },
        progress,
        history,
        shared: item.get("shared").and_then(Json::as_bool).unwrap_or(false),
        share_from: item.str_or("share_from", ""),
        share_name: item.str_or("share_name", ""),
        share_with: item.get("share_with").and_then(Json::as_arr).unwrap_or(&[]).iter().filter_map(|peer| {
            let id = peer.str_or("id", "");
            let name = peer.str_or("name", "");
            if id.is_empty() && name.is_empty() { None } else { Some((id, name)) }
        }).collect(),
        share_revoked: item.get("share_revoked").and_then(Json::as_arr).unwrap_or(&[]).iter().filter_map(|peer| {
            let id = peer.str_or("id", "");
            let name = peer.str_or("name", "");
            if id.is_empty() && name.is_empty() { None } else { Some((id, name)) }
        }).collect(),
        share_closed: item.get("share_closed").and_then(Json::as_bool).unwrap_or(false),
        updated: {
            let raw = item.str_or("updated", "");
            if raw.is_empty() { item.str_or("created", "") } else { raw }
        },
        gone: item.get("gone").and_then(Json::as_bool).unwrap_or(false),
    }
}

fn todo_json(todo: &Todo) -> Json {
    let history = todo
        .history
        .iter()
        .map(|event| {
            let mut fields = vec![("at", Json::Str(event.at.clone())), ("status", Json::Str(event.kind.clone()))];
            if event.kind == "progress" {
                fields.push(("progress", Json::Num(event.progress as f64)));
            }
            if !event.note.is_empty() {
                fields.push(("note", Json::Str(event.note.clone())));
            }
            json::obj(fields)
        })
        .collect();
    json::obj(vec![
        ("closed", Json::Str(todo.closed.clone())),
        ("created", Json::Str(todo.created.clone())),
        ("done", Json::Bool(todo.status == "done")),
        ("due", Json::Str(todo.due.clone())),
        ("history", Json::Arr(history)),
        ("id", Json::Str(todo.id.clone())),
        ("progress", Json::Num(todo.progress as f64)),
        ("share_closed", Json::Bool(todo.share_closed)),
        ("share_from", Json::Str(todo.share_from.clone())),
        ("share_name", Json::Str(todo.share_name.clone())),
        ("share_with", Json::Arr(todo.share_with.iter().map(|(id, name)| json::obj(vec![("id", Json::Str(id.clone())), ("name", Json::Str(name.clone()))])).collect())),
        ("share_revoked", Json::Arr(todo.share_revoked.iter().map(|(id, name)| json::obj(vec![("id", Json::Str(id.clone())), ("name", Json::Str(name.clone()))])).collect())),
        ("shared", Json::Bool(todo.shared)),
        ("status", Json::Str(todo.status.clone())),
        ("text", Json::Str(todo.text.clone())),
        ("updated", Json::Str(todo.updated.clone())),
        ("gone", Json::Bool(todo.gone)),
    ])
}

fn load_all(app: &mut App) {
    let data = data_dir(&app.root);
    let raw = read_json(&data.join("todos.json"), Json::Arr(vec![]));
    app.todos = raw.as_arr().unwrap_or(&[]).iter().filter(|v| matches!(v, Json::Obj(_))).map(normalize_todo).collect();
    load_share_notes(app);
    let watches = read_json(&data.join("watched_projects.json"), Json::Arr(vec![]));
    app.watched.clear();
    if let Some(items) = watches.as_arr() {
        for item in items {
            let path = item.str_or("path", "").trim().trim_matches('"').to_string();
            if path.is_empty() {
                continue;
            }
            let name = {
                let n = item.str_or("name", "");
                if n.trim().is_empty() {
                    Path::new(&path).file_name().and_then(|s| s.to_str()).unwrap_or(&path).to_string()
                } else {
                    n
                }
            };
            let id = {
                let raw = item.str_or("id", "");
                if raw.is_empty() { new_id() } else { raw }
            };
            app.watched.push(Watch { id, name, path });
        }
    }
    app.notes.clear();
    if let Json::Obj(map) = read_json(&data.join("project_notes.json"), json::obj(vec![])) {
        for (k, v) in map {
            app.notes.insert(k, (v.str_or("text", ""), v.str_or("status", "")));
        }
    }
    let state = read_json(&data.join("window.json"), json::obj(vec![]));
    app.theme = theme_of(&{
        let t = state.str_or("theme", "");
        if t.is_empty() { state.str_or("style", "青玉") } else { t }
    });
    app.alpha = state.get("alpha").and_then(Json::as_f64).unwrap_or(0.90).clamp(0.55, 1.0);
    app.rest_minutes = state.get("rest_minutes").and_then(Json::as_i64).unwrap_or(10).clamp(1, 60) as i32;
    app.autostart = state.get("autostart").and_then(Json::as_bool).unwrap_or(true);
    app.collapsed = state.get("collapsed").and_then(Json::as_bool).unwrap_or(false);
    app.full_w = state.get("w").and_then(Json::as_i64).unwrap_or(460) as i32;
    app.full_h = state.get("h").and_then(Json::as_i64).unwrap_or(840) as i32;
    app.cal = CalendarData::load(&data.join("holidays"));
}

fn save_todos(app: &mut App) {
    apply_share_book(app);
    publish_share_book(app);
    let arr = app.todos.iter().map(todo_json).collect();
    if !write_json(&data_dir(&app.root).join("todos.json"), &Json::Arr(arr)) {
        message(app, "保存失败", "待办没有写进文件。");
    }
}

fn save_watched(app: &App) {
    let arr = app
        .watched
        .iter()
        .map(|w| {
            json::obj(vec![
                ("id", Json::Str(w.id.clone())),
                ("name", Json::Str(w.name.clone())),
                ("path", Json::Str(w.path.clone())),
            ])
        })
        .collect();
    if !write_json(&data_dir(&app.root).join("watched_projects.json"), &Json::Arr(arr)) {
        message(app, "保存失败", "关注的项目没有写进文件。");
    }
}

fn save_notes(app: &App) {
    let mut pairs = Vec::new();
    for (k, (text, status)) in &app.notes {
        pairs.push((
            k.clone(),
            json::obj(vec![("status", Json::Str(status.clone())), ("text", Json::Str(text.clone()))]),
        ));
    }
    let mut map = std::collections::BTreeMap::new();
    for (k, v) in pairs {
        map.insert(k, v);
    }
    if !write_json(&data_dir(&app.root).join("project_notes.json"), &Json::Obj(map)) {
        message(app, "保存失败", "项目备注没有写进文件。");
    }
}

fn window_pos(hwnd: HWND) -> (i32, i32, i32, i32) {
    unsafe {
        let mut rc: RECT = zeroed();
        GetWindowRect(hwnd, &mut rc);
        (rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top)
    }
}

fn save_state(app: &App) {
    if !app.ui_ready {
        return;
    }
    let (x, y, _, _) = window_pos(app.hwnd);
    if x <= 0 && y <= 0 {
        return;
    }
    let value = json::obj(vec![
        ("alpha", Json::Num(app.alpha)),
        ("autostart", Json::Bool(app.autostart)),
        ("collapsed", Json::Bool(app.collapsed)),
        ("h", Json::Num(app.full_h as f64)),
        ("rest_minutes", Json::Num(app.rest_minutes as f64)),
        ("style", Json::Str(app.theme.name.to_string())),
        ("theme", Json::Str(app.theme.name.to_string())),
        ("w", Json::Num(app.full_w as f64)),
        ("x", Json::Num(x as f64)),
        ("y", Json::Num(y as f64)),
    ]);
    if !write_json(&data_dir(&app.root).join("window.json"), &value) {
        message(app, "保存失败", "窗口设置没有写进文件。");
    }
}

fn status_label(status: &str) -> &'static str {
    match status {
        "done" => "完成",
        "stopped" => "终止",
        "failed" => "失败",
        "paused" => "暂停",
        _ => "进行中",
    }
}

fn todo_active(todo: &Todo) -> bool {
    !todo.gone && matches!(todo.status.as_str(), "open" | "paused")
}

fn todo_listed(todo: &Todo) -> bool {
    !todo.gone && todo_active(todo)
}

fn open_seconds(todo: &Todo) -> i64 {
    let start = parse_stamp(&todo.created).unwrap_or_else(|| now_secs() as i64);
    let end = if todo.status == "open" || todo.closed.is_empty() {
        now_secs() as i64
    } else {
        parse_stamp(&todo.closed).unwrap_or_else(|| now_secs() as i64)
    };
    (end - start).max(0)
}

fn week_reminder(todo: &Todo) -> bool {
    todo_active(todo) && open_seconds(todo) > 7 * 24 * 3600
}

fn open_age(todo: &Todo) -> String {
    let seconds = open_seconds(todo);
    let days = seconds / 86400;
    let hours = (seconds % 86400) / 3600;
    let minutes = (seconds % 3600) / 60;
    if days > 0 {
        format!("{}天", days)
    } else if hours > 0 {
        format!("{}时", hours)
    } else if minutes > 0 {
        format!("{}分", minutes)
    } else {
        "刚".into()
    }
}

fn summary(app: &App) -> (String, bool) {
    let open = app.todos.iter().filter(|t| todo_active(t)).count();
    let overdue = app.todos.iter().filter(|t| week_reminder(t)).count();
    let day = today();
    let weekday = app.cal.marks(&day).weekday;
    let date = format!("{}月{}日 周{}", day.m, day.d, weekday);
    if overdue > 0 {
        (format!("待办 {} · 超一周 {} · {}", open, overdue, date), true)
    } else {
        (format!("待办 {} · {}", open, date), false)
    }
}

fn dpi_scale(hwnd: HWND) -> f32 {
    unsafe {
        let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
        let proc = GetProcAddress(user32, b"GetDpiForWindow\0".as_ptr());
        let dpi = if let Some(proc) = proc {
            let get_dpi: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(proc);
            get_dpi(hwnd) as i32
        } else {
            let hdc = GetDC(hwnd);
            let value = windows_sys::Win32::Graphics::Gdi::GetDeviceCaps(hdc, 88);
            ReleaseDC(hwnd, hdc);
            value
        };
        if dpi <= 0 { 1.0 } else { dpi as f32 / 96.0 }
    }
}

fn enable_dpi_awareness() {
    unsafe {
        let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
        let proc = GetProcAddress(user32, b"SetProcessDpiAwarenessContext\0".as_ptr());
        if let Some(proc) = proc {
            let set_dpi: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(proc);
            set_dpi(-4);
        } else {
            windows_sys::Win32::UI::WindowsAndMessaging::SetProcessDPIAware();
        }
    }
}

fn make_font(px: i32, bold: bool) -> HFONT {
    unsafe {
        CreateFontW(
            -px,
            0,
            0,
            0,
            if bold { 700 } else { 400 },
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        )
    }
}

fn fill(hdc: HDC, rc: RECT, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(rgb(color));
        FillRect(hdc, &rc, brush);
        DeleteObject(brush);
    }
}

fn fill_round(hdc: HDC, rc: RECT, color: u32, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(rgb(color));
        let pen = GetStockObject(NULL_PEN);
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, pen);
        let r = radius.max(2) * 2;
        RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, r, r);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        DeleteObject(brush);
    }
}

fn text(hdc: HDC, x: i32, y: i32, s: &str, color: u32, font: HFONT) {
    unsafe {
        SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, rgb(color));
        let w = wide(s);
        TextOutW(hdc, x, y, w.as_ptr(), (w.len() - 1) as i32);
    }
}

fn ellipsize(hdc: HDC, s: &str, font: HFONT, max_w: i32) -> String {
    if text_width(hdc, s, font) <= max_w {
        return s.to_string();
    }
    let mut out = String::new();
    for ch in s.chars() {
        let next = format!("{}{}…", out, ch);
        if text_width(hdc, &next, font) > max_w {
            break;
        }
        out.push(ch);
    }
    if out.is_empty() { "…".into() } else { format!("{}…", out) }
}

fn text_width(hdc: HDC, s: &str, font: HFONT) -> i32 {
    unsafe {
        SelectObject(hdc, font);
        let w = wide(s);
        let mut size = windows_sys::Win32::Foundation::SIZE { cx: 0, cy: 0 };
        windows_sys::Win32::Graphics::Gdi::GetTextExtentPoint32W(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut size);
        size.cx
    }
}

fn button(app: &mut App, hdc: HDC, rc: RECT, label: &str, bg: u32, fg: u32, hit: Hit) {
    let radius = ((rc.bottom - rc.top) / 2).max(6);
    fill_round(hdc, rc, bg, radius);
    let tw = text_width(hdc, label, app.font);
    let x = rc.left + ((rc.right - rc.left) - tw) / 2;
    let y = rc.top + ((rc.bottom - rc.top) - (16.0 * dpi_scale(app.hwnd)) as i32) / 2;
    text(hdc, x.max(rc.left + 2), y.max(rc.top), label, fg, app.font);
    app.hits.push((rc, hit));
}

fn present_glass(app: &mut App, recapture: bool) {
    unsafe {
        let (_, _, w, h) = window_pos(app.hwnd);
        if w <= 0 || h <= 0 {
            return;
        }
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB as u32,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut core::ffi::c_void = null_mut();
        let dib = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
            return;
        }
        let old = SelectObject(mem, dib);
        paint(app, mem);
        let ui = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
        let scale = dpi_scale(app.hwnd);
        let mut inks = [0u32; 24];
        let palette = card_palette(app.theme.name);
        let mut ink_src = vec![
            app.theme.text,
            app.theme.text_dim,
            app.theme.cyan,
            app.theme.red,
            app.theme.blue,
            app.theme.done,
            app.theme.stop,
            app.theme.fail,
            app.theme.offtext,
            0xF4FFF8,
        ];
        for colors in palette {
            ink_src.push(colors[1]);
            ink_src.push(colors[2]);
        }
        ink_src.truncate(24);
        inks[..ink_src.len()].copy_from_slice(&ink_src);
        let mut fills = [0u32; 64];
        let mut fill_src = vec![
            app.theme.panel,
            app.theme.tab_on,
            app.theme.today,
            app.theme.select,
            app.theme.offmonth,
            app.theme.line,
            app.theme.header,
        ];
        for colors in palette {
            fill_src.push(colors[0]);
        }
        for (index, todo) in app.todos.iter().enumerate() {
            fill_src.push(todo_row_colors(app.theme.name, index, todo)[0]);
        }
        for item in THEMES {
            fill_src.push(item.panel);
            fill_src.push(item.tab_on);
        }
        fill_src.truncate(64);
        fills[..fill_src.len()].copy_from_slice(&fill_src);
        let radius = if app.collapsed { app.theme.radius_collapsed } else { app.theme.radius };
        let frame = glass::GlassFrame {
            collapsed: app.collapsed,
            radius: ((radius as f32) * scale).round().max(2.0) as i32,
            glass: app.theme.glass,
            header: app.theme.header,
            alpha: app.alpha,
            glowing: app.glowing,
            glow: glow_color(app.glow_step),
            inks,
            ink_len: ink_src.len(),
            fills,
            fill_len: fill_src.len(),
        };
        glass::present(app.hwnd, &frame, &ui, recapture);
        SelectObject(mem, old);
        DeleteObject(dib);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
    }
}

fn apply_shape(app: &App) {
    unsafe {
        SetWindowRgn(app.hwnd, null_mut(), 1);
        let policy: i32 = 1;
        DwmSetWindowAttribute(app.hwnd, DWMWA_NCRENDERING_POLICY as u32, &policy as *const _ as _, 4);
        let corner: i32 = 1;
        DwmSetWindowAttribute(app.hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &corner as *const _ as _, 4);
        let backdrop: i32 = 1;
        DwmSetWindowAttribute(app.hwnd, DWMWA_SYSTEMBACKDROP_TYPE as u32, &backdrop as *const _ as _, 4);
        let none: u32 = 0xFFFFFFFE;
        DwmSetWindowAttribute(app.hwnd, DWMWA_BORDER_COLOR as u32, &none as *const _ as _, 4);
        InvalidateRect(app.hwnd, null(), 1);
    }
}

fn collapsed_size(app: &App) -> (i32, i32) {
    unsafe {
        let hdc = GetDC(app.hwnd);
        let (label, _) = summary(app);
        let scale = dpi_scale(app.hwnd);
        let width = text_width(hdc, &label, app.font) + (40.0 * scale) as i32;
        ReleaseDC(app.hwnd, hdc);
        let min_w = (108.0 * scale) as i32;
        let max_w = (280.0 * scale) as i32;
        (width.clamp(min_w, max_w), (36.0 * scale) as i32)
    }
}

fn place_edits(app: &App) {
    unsafe {
        let show = !app.collapsed;
        let cmd = if show { SW_SHOW } else { SW_HIDE };
        let focus = GetFocus();
        ShowWindow(app.edit_todo, if show && app.tab == Tab::Todo && focus == app.edit_todo { SW_SHOW } else { SW_HIDE });
        ShowWindow(app.edit_watch, if show && app.tab == Tab::Project && focus == app.edit_watch { SW_SHOW } else { SW_HIDE });
        ShowWindow(app.edit_remind, if show && app.tab == Tab::Calendar && focus == app.edit_remind { SW_SHOW } else { SW_HIDE });
        ShowWindow(app.edit_rest, if show && app.tab == Tab::Settings && focus == app.edit_rest { SW_SHOW } else { SW_HIDE });
        ShowWindow(app.edit_lan, if show && app.tab == Tab::Lan && focus == app.edit_lan { SW_SHOW } else { SW_HIDE });
        ShowWindow(app.edit_share, if show && app.tab == Tab::Share && focus == app.edit_share { SW_SHOW } else { SW_HIDE });
        let peer_rows = if show && app.tab == Tab::Share { share_rows(app) } else { Vec::new() };
        if !(show && app.tab == Tab::Share) {
            for edit in &app.edit_share_peers {
                ShowWindow(*edit, SW_HIDE);
            }
        }
        let _ = &peer_rows;
        let _ = cmd;
        let (wx, wy, w, _) = window_pos(app.hwnd);
        let scale = dpi_scale(app.hwnd);
        let pad = (8.0 * scale) as i32;
        let top = (78.0 * scale) as i32;
        let eh = (28.0 * scale) as i32;
        if app.tab == Tab::Todo {
            MoveWindow(app.edit_todo, wx + pad, wy + top, w - pad * 2 - (72.0 * scale) as i32, eh, 1);
        } else if app.tab == Tab::Project {
            let y = (108.0 * scale) as i32;
            MoveWindow(app.edit_watch, wx + pad, wy + y, w - pad * 2 - (148.0 * scale) as i32, eh, 1);
        } else if app.tab == Tab::Calendar {
            let mut rc: RECT = zeroed();
            GetClientRect(app.hwnd, &mut rc);
            let rows_h = (268.0 * scale) as i32;
            let y = (150.0 * scale) as i32 + rows_h;
            MoveWindow(app.edit_remind, wx + (108.0 * scale) as i32, wy + y, w - (190.0 * scale) as i32, eh, 1);
        } else if app.tab == Tab::Settings {
            let body_top = (84.0 * scale) as i32;
            let y = body_top + (28.0 * scale) as i32 + (172.0 * scale) as i32;
            let edit_x = (56.0 * scale) as i32;
            let edit_w = (48.0 * scale) as i32;
            MoveWindow(app.edit_rest, wx + edit_x, wy + y, edit_w, eh, 1);
            sync_rest_edit(app);
        } else if app.tab == Tab::Lan {
            let y = (108.0 * scale) as i32;
            MoveWindow(app.edit_lan, wx + pad, wy + y, w - pad * 2 - (72.0 * scale) as i32, eh, 1);
        } else if show && app.tab == Tab::Share {
            let field = share_edit_rect(app.hwnd, scale);
            MoveWindow(app.edit_share, wx + field.left, wy + field.top, field.right - field.left, field.bottom - field.top, 1);
            let mut rc: RECT = zeroed();
            GetClientRect(app.hwnd, &mut rc);
            let list_top = share_list_top(scale);
            let list_bottom = rc.bottom - (8.0 * scale) as i32;
            let row_h = (78.0 * scale) as i32;
            let edit_h = (36.0 * scale) as i32;
            let mut slot = 0usize;
            for (index, row) in peer_rows.iter().enumerate() {
                let card_top = list_top + index as i32 * row_h - app.scroll;
                let edit_top = card_top + (28.0 * scale) as i32;
                let fully_visible = edit_top >= list_top && edit_top + edit_h <= list_bottom;
                if !fully_visible {
                    continue;
                }
                if let Some(edit) = app.edit_share_peers.get(slot) {
                    let current = edit_text(*edit);
                    if GetFocus() != *edit && current != row.text.replace('\n', "\r\n") && current != row.text {
                        set_edit(*edit, &row.text.replace('\n', "\r\n"));
                    }
                    MoveWindow(
                        *edit,
                        wx + 16,
                        wy + edit_top,
                        (rc.right - 32).max(40),
                        edit_h,
                        1,
                    );
                    ShowWindow(*edit, SW_SHOW);
                    slot += 1;
                }
            }
            for edit in app.edit_share_peers.iter().skip(slot) {
                ShowWindow(*edit, SW_HIDE);
            }
        }
        for edit in [app.edit_todo, app.edit_watch, app.edit_remind, app.edit_rest, app.edit_lan, app.edit_share] {
            if IsWindowVisible(edit) != 0 {
                SetWindowPos(edit, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        for edit in &app.edit_share_peers {
            if IsWindowVisible(*edit) != 0 {
                SetWindowPos(*edit, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }
}

fn panel_max_h(app: &App) -> i32 {
    let scale = dpi_scale(app.hwnd);
    let screen = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(480);
    ((662.0 * scale) as i32).min((screen - 40).max(360)).max((360.0 * scale) as i32)
}

fn list_view(app: &App) -> Option<(i32, i32, i32)> {
    let scale = dpi_scale(app.hwnd);
    let mut rc = RECT { left: 0, top: 0, right: app.full_w, bottom: app.full_h.max(1) };
    if !app.hwnd.is_null() {
        unsafe { GetClientRect(app.hwnd, &mut rc); }
    }
    let bottom = (rc.bottom - (8.0 * scale) as i32).max(1);
    match app.tab {
        Tab::Todo => {
            let top = share_body_top(scale) + (36.0 * scale) as i32;
            let mut content = 0;
            for todo in app.todos.iter().filter(|todo| todo_listed(todo)) {
                content += if app.expanded.contains(&todo.id) { (108.0 * scale) as i32 } else { (40.0 * scale) as i32 };
            }
            if content == 0 {
                content = (40.0 * scale) as i32;
            }
            Some((top, bottom, content))
        }
        Tab::Project => {
            let top = (148.0 * scale) as i32;
            let card_h = (104.0 * scale) as i32;
            let gap = (8.0 * scale) as i32;
            let content = if app.watched.is_empty() { (40.0 * scale) as i32 } else { app.watched.len() as i32 * (card_h + gap) };
            Some((top, bottom, content))
        }
        Tab::Lan => {
            let top = (230.0 * scale) as i32;
            let content = if app.lan_peers.is_empty() { (40.0 * scale) as i32 } else { app.lan_peers.len() as i32 * (40.0 * scale) as i32 };
            Some((top, bottom, content))
        }
        Tab::Share => {
            let top = share_list_top(scale);
            let rows = share_rows(app).len() as i32;
            let content = rows * (78.0 * scale) as i32;
            Some((top, bottom, content))
        }
        _ => None,
    }
}

fn list_scroll_limit(app: &App) -> i32 {
    let Some((top, bottom, content)) = list_view(app) else { return 0 };
    (content - (bottom - top).max(0)).max(0)
}

fn clamp_list_scroll(app: &mut App) {
    app.scroll = app.scroll.clamp(0, list_scroll_limit(app));
}

fn clip_to_view(rc: RECT, top: i32, bottom: i32) -> Option<RECT> {
    let clipped = RECT {
        left: rc.left,
        top: rc.top.max(top),
        right: rc.right,
        bottom: rc.bottom.min(bottom),
    };
    if clipped.bottom > clipped.top && clipped.right > clipped.left {
        Some(clipped)
    } else {
        None
    }
}

fn expanded_height(app: &App) -> i32 {
    let scale = dpi_scale(app.hwnd);
    let screen = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(480);
    let max_h = (screen - 80).max(360);
    let panel = panel_max_h(app);
    let h = match app.tab {
        Tab::Todo => {
            let mut rows = 0;
            for todo in app.todos.iter().filter(|t| todo_listed(t)) {
                rows += if app.expanded.contains(&todo.id) { 112 } else { 40 };
            }
            if rows == 0 {
                rows = 40;
            }
            ((188.0 + rows as f32) * scale) as i32
        }
        Tab::Project => {
            let cards = app.watched.len().max(1) as i32;
            ((176.0 + cards as f32 * 112.0) * scale) as i32
        }
        Tab::Calendar => {
            let extra = day_events(app, &app.selected.iso()).len().saturating_sub(2) as f32 * 18.0;
            ((676.0 + extra).min(800.0) * scale) as i32
        }
        Tab::Lan => {
            let rows = app.lan_peers.len().max(1) as f32;
            ((250.0 + rows * 40.0) * scale) as i32
        }
        Tab::Share => {
            let rows = share_rows(app).len() as f32;
            let extra = if rows > 0.0 { 28.0 + rows * 78.0 } else { 0.0 };
            ((250.0 + extra) * scale) as i32
        }
        Tab::Settings => (530.0 * scale) as i32,
    };
    let cap = match app.tab {
        Tab::Todo | Tab::Project | Tab::Lan | Tab::Share => panel,
        _ => max_h,
    };
    h.clamp((280.0 * scale) as i32, cap)
}

fn fit_window(app: &mut App) {
    if app.collapsed || app.hwnd.is_null() {
        return;
    }
    app.full_h = expanded_height(app);
    apply_collapse(app);
}

fn apply_collapse(app: &mut App) {
    unsafe {
        let (x, y, _, _) = window_pos(app.hwnd);
        let (w, h) = if app.collapsed {
            collapsed_size(app)
        } else {
            app.full_h = expanded_height(app);
            (app.full_w, app.full_h)
        };
        SetWindowPos(app.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        place_edits(app);
        apply_shape(app);
        InvalidateRect(app.hwnd, null(), 1);
    }
}

fn typing_now(app: &App) -> bool {
    unsafe {
        if PROMPT_OPEN {
            return true;
        }
        if EDIT_FOCUSED {
            return true;
        }
        let focus = GetFocus();
        focus == app.edit_todo || focus == app.edit_watch || focus == app.edit_remind || focus == app.edit_rest || focus == app.edit_lan || focus == app.edit_share
    }
}

fn holiday_file_ready(path: &Path) -> bool {
    let Ok(text) = fs::read_to_string(path) else { return false };
    let Some(root) = json::parse(text.trim_start_matches('\u{feff}')) else { return false };
    root.get("days").and_then(Json::as_arr).map(|days| !days.is_empty()).unwrap_or(false)
}

fn http_get(host: &str, path: &str) -> Option<String> {
    unsafe {
        let session = WinHttpOpen(
            wide("desktop-bar").as_ptr(),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            null(),
            null(),
            0,
        );
        if session.is_null() {
            return None;
        }
        WinHttpSetTimeouts(session, 3000, 3000, 4000, 4000);
        let connect = WinHttpConnect(session, wide(host).as_ptr(), 443, 0);
        if connect.is_null() {
            WinHttpCloseHandle(session);
            return None;
        }
        let request = WinHttpOpenRequest(
            connect,
            wide("GET").as_ptr(),
            wide(path).as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        );
        if request.is_null() {
            WinHttpCloseHandle(connect);
            WinHttpCloseHandle(session);
            return None;
        }
        let mut body = None;
        if WinHttpSendRequest(request, null(), 0, null(), 0, 0, 0) != 0 && WinHttpReceiveResponse(request, null_mut()) != 0 {
            let mut status = 0u32;
            let mut status_len = std::mem::size_of::<u32>() as u32;
            WinHttpQueryHeaders(
                request,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                &mut status as *mut u32 as *mut _,
                &mut status_len,
                null_mut(),
            );
            if status == 200 {
                let mut bytes = Vec::new();
                loop {
                    let mut avail = 0u32;
                    if WinHttpQueryDataAvailable(request, &mut avail) == 0 || avail == 0 {
                        break;
                    }
                    let mut buf = vec![0u8; avail as usize];
                    let mut read = 0u32;
                    if WinHttpReadData(request, buf.as_mut_ptr() as *mut _, avail, &mut read) == 0 || read == 0 {
                        break;
                    }
                    bytes.extend_from_slice(&buf[..read as usize]);
                    if bytes.len() > 1_000_000 {
                        break;
                    }
                }
                body = String::from_utf8(bytes).ok();
            }
        }
        WinHttpCloseHandle(request);
        WinHttpCloseHandle(connect);
        WinHttpCloseHandle(session);
        body
    }
}

fn fetch_holidays(root: &Path) -> bool {
    let dir = data_dir(root).join("holidays");
    let _ = fs::create_dir_all(&dir);
    let year = today().y;
    let mut changed = false;
    let mut notes = Vec::new();
    for item in [year, year + 1] {
        let path = dir.join(format!("{}.json", item));
        if holiday_file_ready(&path) {
            notes.push(format!("{}:skip", item));
            continue;
        }
        let remote_path = format!("/NateScarlet/holiday-cn/master/{}.json", item);
        let fetched = http_get("raw.githubusercontent.com", &remote_path).or_else(|| {
            http_get(
                "cdn.jsdelivr.net",
                &format!("/gh/NateScarlet/holiday-cn@master/{}.json", item),
            )
        });
        let Some(text) = fetched else {
            notes.push(format!("{}:fail", item));
            continue;
        };
        if json::parse(&text).and_then(|v| v.get("days").and_then(Json::as_arr).map(|d| d.len())).unwrap_or(0) == 0 {
            notes.push(format!("{}:bad", item));
            continue;
        }
        if fs::write(&path, text).is_ok() {
            changed = true;
            notes.push(format!("{}:updated", item));
        }
    }
    let _ = fs::write(data_dir(root).join("holiday_update.txt"), notes.join("\n"));
    changed
}

fn start_holiday_fetch(app: &App) {
    let root = app.root.clone();
    let hwnd = app.hwnd as isize;
    std::thread::spawn(move || {
        let changed = fetch_holidays(&root);
        unsafe {
            PostMessageW(hwnd as HWND, HOLIDAY_MSG, if changed { 1 } else { 0 }, 0);
        }
    });
}

fn arm_idle(app: &App) {
    unsafe {
        KillTimer(app.hwnd, TIMER_IDLE);
        if !app.collapsed && app.ui_ready {
            SetTimer(app.hwnd, TIMER_IDLE, 60000, None);
        }
    }
}

fn touch(app: &App) {
    if app.ui_ready && !app.collapsed {
        arm_idle(app);
    }
}

fn set_theme(app: &mut App, name: &str) {
    app.theme = theme_of(name);
    unsafe {
        InvalidateRect(app.hwnd, null(), 1);
    }
    apply_shape(app);
    save_state(app);
    touch(app);
}

fn edit_text(hwnd: HWND) -> String {
    unsafe {
        if hwnd.is_null() {
            return String::new();
        }
        let mut buf = vec![0u16; 8192];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buf[..n.min(buf.len() - 1)])
    }
}

fn set_edit(hwnd: HWND, text: &str) {
    unsafe {
        SetWindowTextW(hwnd, wide(text).as_ptr());
    }
}

fn add_todo(app: &mut App, text: &str, due: Option<String>) {
    let value = text.trim();
    if value.is_empty() {
        return;
    }
    let now = now_stamp();
    let due = due.unwrap_or_else(|| today().iso());
    app.todos.push(Todo {
        id: new_id(),
        text: value.to_string(),
        status: "open".into(),
        created: now.clone(),
        due,
        closed: String::new(),
        progress: 0,
        history: vec![TodoEvent { at: now.clone(), kind: "open".into(), progress: -1, note: String::new() }],
        shared: false,
        share_from: String::new(),
        share_name: String::new(),
        share_with: Vec::new(),
        share_revoked: Vec::new(),
        share_closed: false,
        updated: now,
        gone: false,
    });
    save_todos(app);
    fit_window(app);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn fold_pause(todo: &mut Todo, now_unix: i64) {
    if todo.status != "paused" {
        return;
    }
    let Some(created) = parse_stamp(&todo.created) else { return };
    let Some(paused_at) = parse_stamp(&todo.closed) else { return };
    let gap = (now_unix - paused_at).max(0);
    todo.created = stamp_from_unix(created + gap);
}

fn set_todo_status(app: &mut App, id: &str, status: &str) {
    if !matches!(status, "open" | "paused" | "done" | "stopped" | "failed") {
        return;
    }
    let now_unix = now_secs() as i64;
    let now = stamp_from_unix(now_unix);
    for todo in &mut app.todos {
        if todo.id != id || todo.status == status {
            continue;
        }
        if status == "paused" && todo.status != "open" {
            continue;
        }
        if todo.status == "paused" {
            fold_pause(todo, now_unix);
        }
        todo.status = status.to_string();
        todo.closed = if status == "open" { String::new() } else { now.clone() };
        todo.updated = now.clone();
        todo.history.push(TodoEvent { at: now.clone(), kind: status.to_string(), progress: -1, note: String::new() });
        if status == "done" && todo.progress != 100 {
            todo.progress = 100;
                todo.history.push(TodoEvent { at: now.clone(), kind: "progress".into(), progress: 100, note: String::new() });
        }
        app.expanded.insert(id.to_string());
    }
    save_todos(app);
    push_share_change(app, id);
    fit_window(app);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn set_todo_progress(app: &mut App, id: &str, progress: i32) {
    let progress = progress.clamp(0, 100);
    let now = now_stamp();
    for todo in &mut app.todos {
        if todo.id == id && todo.progress != progress {
            todo.progress = progress;
            todo.updated = now.clone();
            todo.history.push(TodoEvent { at: now.clone(), kind: "progress".into(), progress, note: String::new() });
            app.expanded.insert(id.to_string());
        }
    }
    save_todos(app);
    push_share_change(app, id);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn event_label(event: &TodoEvent, first_open: bool) -> String {
    match event.kind.as_str() {
        "done" => "完成".into(),
        "stopped" => "终止".into(),
        "failed" => "失败".into(),
        "paused" => "暂停".into(),
        "share" if event.note.is_empty() => "共享".into(),
        "share" => format!("共享给 {}", event.note),
        "unshare" if event.note.is_empty() => "关闭共享".into(),
        "unshare" => format!("关闭共享 {}", event.note),
        "recv" if event.note.is_empty() => "收到共享".into(),
        "recv" => format!("收到共享 来自 {}", event.note),
        "progress" => format!("进度 {}%", event.progress.max(0)),
        "open" if first_open => "新建".into(),
        "open" => "恢复".into(),
        other => other.to_string(),
    }
}

fn date_key(day: &Date) -> i32 {
    day.y * 10000 + day.m as i32 * 100 + day.d as i32
}

fn ordered_range(a: &Date, b: &Date) -> (Date, Date) {
    if date_key(a) <= date_key(b) {
        (a.clone(), b.clone())
    } else {
        (b.clone(), a.clone())
    }
}

fn in_range(day: &Date, a: &Date, b: &Date) -> bool {
    let (from, to) = ordered_range(a, b);
    let key = date_key(day);
    key >= date_key(&from) && key <= date_key(&to)
}

fn pick_save_path(hwnd: HWND, default_name: &str) -> Option<PathBuf> {
    unsafe {
        let mut file: Vec<u16> = default_name.encode_utf16().chain(std::iter::once(0)).collect();
        file.resize(520, 0);
        let filter: Vec<u16> = "文本文件\0*.txt\0所有文件\0*.*\0\0".encode_utf16().collect();
        let title = wide("导出日报");
        let def_ext = wide("txt");
        let mut ofn: OPENFILENAMEW = zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = hwnd;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as u32;
        ofn.lpstrDefExt = def_ext.as_ptr();
        ofn.Flags = OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
        ofn.lpstrTitle = title.as_ptr();
        if GetSaveFileNameW(&mut ofn) == 0 {
            return None;
        }
        let len = file.iter().position(|ch| *ch == 0).unwrap_or(file.len());
        let path = String::from_utf16_lossy(&file[..len]);
        if path.is_empty() { None } else { Some(PathBuf::from(path)) }
    }
}

fn report_text(app: &App) -> String {
    let (from, to) = ordered_range(&app.range_from, &app.range_to);
    let mut out = String::new();
    out.push_str("日报\n");
    out.push_str(&format!("范围：{} 至 {}\n", from.iso(), to.iso()));
    out.push_str(&format!("导出时间：{}\n", now_stamp()));
    let mut day = from.clone();
    loop {
        let iso = day.iso();
        out.push_str(&format!("\n======== {} ========\n", iso));
        out.push_str("待办\n");
        let todos: Vec<_> = app.todos.iter().filter(|todo| todo.due == iso && !todo.gone).collect();
        if todos.is_empty() {
            out.push_str("- 当天没有记到这一天的待办\n");
        }
        for todo in todos {
            out.push_str(&format!(
                "- [{}] {}  进度 {}%  {}\n",
                status_label(&todo.status),
                todo.text,
                todo.progress,
                open_age(todo)
            ));
        }
        out.push_str("记录\n");
        let events = day_events(app, &iso);
        if events.is_empty() {
            out.push_str("- 当天没有记录\n");
        }
        for event in events {
            out.push_str(&format!("- {}\n", event));
        }
        if date_key(&day) >= date_key(&to) {
            break;
        }
        day = cal::add_days(&day, 1);
    }
    out
}

fn export_report(app: &mut App) {
    let (from, to) = ordered_range(&app.range_from, &app.range_to);
    let name = format!("日报-{}至{}.txt", from.iso(), to.iso());
    let Some(path) = pick_save_path(app.hwnd, &name) else { return };
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend(report_text(app).into_bytes());
    if fs::write(&path, bytes).is_err() {
        message(app, "导出失败", "日报没有写进文件。");
        return;
    }
    unsafe {
        ShellExecuteW(app.hwnd, wide("open").as_ptr(), wide(&path.to_string_lossy()).as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

fn day_events(app: &App, day: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for todo in &app.todos {
        let mut seen_open = false;
        for event in &todo.history {
            let first_open = event.kind == "open" && !seen_open;
            if event.kind == "open" {
                seen_open = true;
            }
            if event.at.starts_with(day) {
                let time = event.at.get(11..16).unwrap_or("");
                lines.push(format!("{} {} {}", time, event_label(event, first_open), todo.text));
            }
        }
    }
    lines
}

fn message(app: &App, title: &str, body: &str) {
    glass_notice(app, title, body);
}

fn confirm(app: &App, title: &str, body: &str) -> bool {
    unsafe { MessageBoxW(app.hwnd, wide(body).as_ptr(), wide(title).as_ptr(), MB_YESNO | MB_ICONQUESTION) == IDYES }
}

fn prompt(app: &App, title: &str, initial: &str) -> Option<String> {
    // Use a simple owned dialog via InputBox-like window is heavy; fall back to a modal edit window.
    prompt_window(app.hwnd, title, initial)
}

fn prompt_window(parent: HWND, title: &str, initial: &str) -> Option<String> {
    unsafe {
        let class = wide("DesktopBarPrompt");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(prompt_proc);
        wc.hInstance = instance;
        wc.hIcon = app_icon();
        wc.lpszClassName = class.as_ptr();
        wc.hbrBackground = 6 as HBRUSH;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        PROMPT_RESULT = None;
        PROMPT_DONE = false;
        PROMPT_OPEN = true;
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME | WS_EX_TOPMOST,
            class.as_ptr(),
            wide(title).as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            200,
            200,
            420,
            150,
            parent,
            null_mut(),
            instance,
            null(),
        );
        let edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            wide("EDIT").as_ptr(),
            wide(initial).as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            12,
            16,
            380,
            28,
            hwnd,
            100 as _,
            instance,
            null(),
        );
        CreateWindowExW(0, wide("BUTTON").as_ptr(), wide("确定").as_ptr(), WS_CHILD | WS_VISIBLE, 220, 60, 80, 28, hwnd, 1 as _, instance, null());
        CreateWindowExW(0, wide("BUTTON").as_ptr(), wide("取消").as_ptr(), WS_CHILD | WS_VISIBLE, 310, 60, 80, 28, hwnd, 2 as _, instance, null());
        SetFocus(edit);
        EnableWindow(parent, 0);
        let mut msg: MSG = zeroed();
        while !PROMPT_DONE && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        EnableWindow(parent, 1);
        SetForegroundWindow(parent);
        PROMPT_OPEN = false;
        PROMPT_RESULT.clone()
    }
}

static mut PROMPT_DONE: bool = false;
static mut PROMPT_OPEN: bool = false;
static mut PROMPT_RESULT: Option<String> = None;

unsafe extern "system" fn prompt_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            if id == 1 {
                let edit = GetDlgItem(hwnd, 100);
                PROMPT_RESULT = Some(edit_text(edit));
                PROMPT_DONE = true;
                DestroyWindow(hwnd);
                return 0;
            }
            if id == 2 || id == IDCANCEL as i32 {
                PROMPT_RESULT = None;
                PROMPT_DONE = true;
                DestroyWindow(hwnd);
                return 0;
            }
            0
        }
        WM_CLOSE => {
            PROMPT_RESULT = None;
            PROMPT_DONE = true;
            DestroyWindow(hwnd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

struct SharePick {
    peers: Vec<lan::Peer>,
    checked: Vec<bool>,
    result: Option<Vec<String>>,
    done: bool,
    drag: bool,
    drag_dx: i32,
    drag_dy: i32,
    scroll: i32,
}

static mut SHARE_PICK: *mut SharePick = std::ptr::null_mut();
static mut NOTICE_DONE: bool = false;

fn popup_theme() -> Theme {
    unsafe {
        if APP.is_null() {
            theme_of("青玉")
        } else {
            app().theme
        }
    }
}

fn popup_alpha() -> f64 {
    unsafe {
        if APP.is_null() {
            0.80
        } else {
            app().alpha
        }
    }
}

fn popup_font(small: bool) -> HFONT {
    unsafe {
        if APP.is_null() {
            GetStockObject(17) as HFONT
        } else if small {
            app().font_small
        } else {
            app().font
        }
    }
}

fn popup_glass_frame() -> glass::GlassFrame {
    let theme = popup_theme();
    let mut inks = [0u32; 24];
    let ink_src = [theme.text, theme.text_dim, theme.cyan, theme.red, theme.done, 0xF4FFF8];
    inks[..ink_src.len()].copy_from_slice(&ink_src);
    let mut fills = [0u32; 64];
    let fill_src = [theme.panel, theme.tab_on, theme.header, theme.select, theme.line, theme.today];
    fills[..fill_src.len()].copy_from_slice(&fill_src);
    glass::GlassFrame {
        collapsed: false,
        radius: 16,
        glass: theme.glass,
        header: theme.header,
        alpha: popup_alpha(),
        glowing: false,
        glow: theme.header,
        inks,
        ink_len: ink_src.len(),
        fills,
        fill_len: fill_src.len(),
    }
}

fn present_popup_ui(hwnd: HWND, recapture: bool, draw: impl FnOnce(HDC, i32, i32)) {
    unsafe {
        let mut rc: RECT = zeroed();
        GetClientRect(hwnd, &mut rc);
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        if w <= 0 || h <= 0 {
            return;
        }
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB as u32,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut core::ffi::c_void = null_mut();
        let dib = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(mem);
            ReleaseDC(null_mut(), screen);
            return;
        }
        let old = SelectObject(mem, dib);
        draw(mem, w, h);
        let ui = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
        let frame = popup_glass_frame();
        glass::present_popup(hwnd, &frame, &ui, recapture);
        SelectObject(mem, old);
        DeleteObject(dib);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
    }
}

fn paint_popup_shell(hdc: HDC, w: i32, h: i32, title: &str) {
    let theme = popup_theme();
    fill(hdc, RECT { left: 0, top: 0, right: w, bottom: h }, theme.glass);
    fill(hdc, RECT { left: 0, top: 0, right: w, bottom: 40 }, theme.header);
    text(hdc, 16, 11, title, theme.text, popup_font(false));
}

fn paint_check_box(hdc: HDC, rc: RECT, checked: bool) {
    let theme = popup_theme();
    fill_round(hdc, rc, theme.cyan, 4);
    let inner = RECT { left: rc.left + 2, top: rc.top + 2, right: rc.right - 2, bottom: rc.bottom - 2 };
    fill_round(hdc, inner, if checked { theme.select } else { theme.panel }, 3);
    if checked {
        text(hdc, rc.left + 2, rc.top - 1, "✓", theme.cyan, popup_font(false));
    }
}

fn paint_popup_button(hdc: HDC, rc: RECT, label: &str) {
    let theme = popup_theme();
    fill_round(hdc, rc, theme.tab_on, 10);
    let font = popup_font(false);
    let tw = text_width(hdc, label, font);
    let x = rc.left + ((rc.right - rc.left) - tw) / 2;
    text(hdc, x.max(rc.left + 4), rc.top + 6, label, theme.cyan, font);
}

fn share_pick_visible(count: usize) -> i32 {
    (count.max(1) as i32).min(8)
}

fn share_pick_layout(count: usize) -> (i32, i32, i32, RECT, RECT) {
    let rows = share_pick_visible(count);
    let width = 420;
    let height = 108 + rows * 32;
    let button_y = 60 + rows * 32;
    let ok = RECT { left: 220, top: button_y, right: 304, bottom: button_y + 30 };
    let cancel = RECT { left: 316, top: button_y, right: 400, bottom: button_y + 30 };
    (width, height, button_y, ok, cancel)
}

fn paint_share_pick(hdc: HDC, state: &SharePick) {
    let theme = popup_theme();
    let visible = share_pick_visible(state.peers.len());
    let start = state.scroll.max(0) as usize;
    for row in 0..visible as usize {
        let index = start + row;
        if index >= state.peers.len() {
            break;
        }
        let peer = &state.peers[index];
        let top = 52 + row as i32 * 32;
        let box_rc = RECT { left: 18, top: top + 4, right: 36, bottom: top + 22 };
        paint_check_box(hdc, box_rc, state.checked[index]);
        let label = format!("{}  ·  {}", peer.name, peer.ip);
        text(hdc, 46, top + 4, &label, theme.text, popup_font(false));
    }
    let (_, _, _, ok, cancel) = share_pick_layout(state.peers.len());
    paint_popup_button(hdc, ok, "确定");
    paint_popup_button(hdc, cancel, "取消");
}

fn share_pick_scroll_limit(count: usize) -> i32 {
    (count as i32 - share_pick_visible(count)).max(0)
}

fn pick_share_peers(app: &App, peers: &[lan::Peer], selected: &[String]) -> Option<Vec<String>> {
    unsafe {
        let class = wide("DesktopBarSharePick");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(share_pick_proc);
        wc.hInstance = instance;
        wc.hIcon = app_icon();
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        let mut state = Box::new(SharePick {
            peers: peers.to_vec(),
            checked: peers.iter().map(|peer| selected.iter().any(|id| id == &peer.id)).collect(),
            result: None,
            done: false,
            drag: false,
            drag_dx: 0,
            drag_dy: 0,
            scroll: 0,
        });
        SHARE_PICK = state.as_mut();
        let (width, height, _, _, _) = share_pick_layout(peers.len());
        let (px, py, _, _) = window_pos(app.hwnd);
        let _hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("选择共享给谁").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            (px - width - 16).max(20),
            py.max(20),
            width,
            height,
            app.hwnd,
            null_mut(),
            instance,
            null(),
        );
        if _hwnd.is_null() {
            SHARE_PICK = std::ptr::null_mut();
            return None;
        }
        InvalidateRect(_hwnd, null(), 1);
        UpdateWindow(_hwnd);
        EnableWindow(app.hwnd, 0);
        let mut msg: MSG = zeroed();
        while !state.done && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        EnableWindow(app.hwnd, 1);
        SetForegroundWindow(app.hwnd);
        let result = state.result.clone();
        SHARE_PICK = std::ptr::null_mut();
        result
    }
}

fn finish_share_pick(hwnd: HWND, chosen: Option<Vec<String>>) {
    unsafe {
        if SHARE_PICK.is_null() {
            return;
        }
        let state = &mut *SHARE_PICK;
        state.result = chosen;
        state.done = true;
        DestroyWindow(hwnd);
    }
}

unsafe extern "system" fn share_pick_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if SHARE_PICK.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let state = &mut *SHARE_PICK;
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            present_popup_ui(hwnd, false, |hdc, w, h| {
                paint_popup_shell(hdc, w, h, "选择共享给谁");
                paint_share_pick(hdc, state);
            });
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as i32;
            let limit = share_pick_scroll_limit(state.peers.len());
            state.scroll = (state.scroll - delta / 120).clamp(0, limit);
            InvalidateRect(hwnd, null(), 1);
            0
        }
        WM_LBUTTONDOWN => {
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if y <= 40 {
                state.drag = true;
                let (wx, wy, _, _) = window_pos(hwnd);
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                state.drag_dx = pt.x - wx;
                state.drag_dy = pt.y - wy;
                SetCapture(hwnd);
            }
            0
        }
        WM_MOUSEMOVE => {
            if state.drag {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                SetWindowPos(hwnd, HWND_TOPMOST, pt.x - state.drag_dx, pt.y - state.drag_dy, 0, 0, SWP_NOSIZE);
                present_popup_ui(hwnd, true, |hdc, w, h| {
                    paint_popup_shell(hdc, w, h, "选择共享给谁");
                    paint_share_pick(hdc, state);
                });
            }
            0
        }
        WM_LBUTTONUP => {
            if state.drag {
                state.drag = false;
                ReleaseCapture();
                return 0;
            }
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let visible = share_pick_visible(state.peers.len());
            for row in 0..visible {
                let index = state.scroll.max(0) as usize + row as usize;
                if index >= state.peers.len() {
                    break;
                }
                let top = 52 + row * 32;
                if y >= top && y < top + 32 && x >= 12 && x < 404 {
                    state.checked[index] = !state.checked[index];
                    InvalidateRect(hwnd, null(), 1);
                    return 0;
                }
            }
            let (_, _, _, ok, cancel) = share_pick_layout(state.peers.len());
            if hit_rect(ok, x, y) {
                let chosen = state
                    .peers
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| state.checked[*index])
                    .map(|(_, peer)| peer.id.clone())
                    .collect();
                finish_share_pick(hwnd, Some(chosen));
            } else if hit_rect(cancel, x, y) {
                finish_share_pick(hwnd, None);
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == 0x1B {
                finish_share_pick(hwnd, None);
            }
            0
        }
        WM_CLOSE => {
            finish_share_pick(hwnd, None);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn glass_notice(app: &App, title: &str, body: &str) {
    unsafe {
        let class = wide("DesktopBarNotice");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(notice_proc);
        wc.hInstance = instance;
        wc.hIcon = app_icon();
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        RegisterClassW(&wc);
        NOTICE_DONE = false;
        let (px, py, _, _) = window_pos(app.hwnd);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide(title).as_ptr(),
            WS_POPUP | WS_VISIBLE,
            (px - 380).max(20),
            (py + 40).max(20),
            360,
            168,
            app.hwnd,
            null_mut(),
            instance,
            null(),
        );
        SetWindowTextW(hwnd, wide(&format!("{title}\n{body}")).as_ptr());
        InvalidateRect(hwnd, null(), 1);
        UpdateWindow(hwnd);
        EnableWindow(app.hwnd, 0);
        let mut msg: MSG = zeroed();
        while !NOTICE_DONE && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        EnableWindow(app.hwnd, 1);
        SetForegroundWindow(app.hwnd);
    }
}

unsafe extern "system" fn notice_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            let raw = window_caption(hwnd);
            let (title, body) = raw.split_once('\n').unwrap_or((raw.as_str(), ""));
            present_popup_ui(hwnd, false, |hdc, w, h| {
                paint_popup_shell(hdc, w, h, title);
                let theme = popup_theme();
                let shown = ellipsize(hdc, body, popup_font(false), w - 32);
                text(hdc, 16, 56, &shown, theme.text, popup_font(false));
                paint_popup_button(hdc, RECT { left: 250, top: 118, right: 340, bottom: 148 }, "确定");
            });
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if hit_rect(RECT { left: 250, top: 118, right: 340, bottom: 148 }, x, y) {
                NOTICE_DONE = true;
                DestroyWindow(hwnd);
            }
            0
        }
        WM_CLOSE => {
            NOTICE_DONE = true;
            DestroyWindow(hwnd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn window_caption(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 512];
        let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        String::from_utf16_lossy(&buf[..len.max(0) as usize])
    }
}

fn browse_folder(app: &App) -> Option<String> {
    unsafe {
        let mut info: BROWSEINFOW = zeroed();
        info.hwndOwner = app.hwnd;
        info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let title = wide("选择要关注的文件夹");
        info.lpszTitle = title.as_ptr();
        let pidl = SHBrowseForFolderW(&info);
        if pidl.is_null() {
            return None;
        }
        let mut path = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr());
        CoTaskMemFree(pidl as _);
        if ok == 0 {
            return None;
        }
        let len = path.iter().position(|c| *c == 0).unwrap_or(0);
        Some(String::from_utf16_lossy(&path[..len]))
    }
}

fn add_watch(app: &mut App, raw: &str) {
    let path = raw.trim().trim_matches('"').to_string();
    if path.is_empty() {
        return;
    }
    let folder = PathBuf::from(&path);
    if !folder.is_dir() {
        message(app, "无法添加", &format!("路径不存在或不是文件夹：\n{}", path));
        return;
    }
    let norm = path.to_lowercase();
    if app.watched.iter().any(|w| w.path.to_lowercase() == norm) {
        return;
    }
    let name = folder.file_name().and_then(|s| s.to_str()).unwrap_or(&path).to_string();
    let id = new_id();
    let path = folder.to_string_lossy().to_string();
    app.watch_seen.insert(id.clone(), folder_stamp(&path));
    app.watched.push(Watch { id, name, path });
    save_watched(app);
    fit_window(app);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn card_palette(theme: &str) -> [[u32; 3]; 6] {
    match theme {
        "浅玻" => [
            [0xD5EAF6, 0x071820, 0x163444],
            [0xD8E6F8, 0x071820, 0x163444],
            [0xD4F0E6, 0x071820, 0x163444],
            [0xE0E6F8, 0x071820, 0x163444],
            [0xDCF0DC, 0x071820, 0x163444],
            [0xE4EEF6, 0x071820, 0x163444],
        ],
        "深玻" => [
            [0x2A4E68, 0xF4FAFD, 0xD5E6EE],
            [0x31466E, 0xF4FAFD, 0xD5E6EE],
            [0x27564E, 0xF4FAFD, 0xD5E6EE],
            [0x3A4C72, 0xF4FAFD, 0xD5E6EE],
            [0x2C5244, 0xF4FAFD, 0xD5E6EE],
            [0x3E5270, 0xF4FAFD, 0xD5E6EE],
        ],
        _ => [
            [0x1A4844, 0xF7FFFC, 0xD7EBE6],
            [0x2C6A60, 0xF7FFFC, 0xD7EBE6],
            [0x3E7C70, 0xF7FFFC, 0xD7EBE6],
            [0x3A786C, 0xF7FFFC, 0xD7EBE6],
            [0x275850, 0xF7FFFC, 0xD7EBE6],
            [0x458274, 0xF7FFFC, 0xD7EBE6],
        ],
    }
}

fn todo_colors(theme: &str, index: usize) -> [u32; 3] {
    let palette = card_palette(theme);
    palette[index % palette.len()]
}

fn mix_hex(from: u32, to: u32, amount: f32) -> u32 {
    let amount = amount.clamp(0.0, 1.0);
    let mix = |shift: u32| {
        let a = ((from >> shift) & 0xFF) as f32;
        let b = ((to >> shift) & 0xFF) as f32;
        (a + (b - a) * amount).round() as u32
    };
    (mix(16) << 16) | (mix(8) << 8) | mix(0)
}

fn overdue_days(todo: &Todo) -> i32 {
    if !todo_active(todo) {
        return 0;
    }
    let Some(due) = Date::from_iso(&todo.due) else { return 0 };
    cal::days_between(&due, &today()).max(0) as i32
}

fn overdue_colors(theme: &str, base: [u32; 3], days: i32) -> [u32; 3] {
    if days <= 0 {
        return base;
    }
    let light = theme == "浅玻";
    if days <= 7 {
        let amount = (days as f32 / 7.0) * 0.28;
        let warm = if light { 0xE8C4B4 } else { 0x8A5A52 };
        [mix_hex(base[0], warm, amount), base[1], base[2]]
    } else {
        let amount = (0.78 + (days - 8) as f32 * 0.06).min(1.0);
        let red = if light { 0xE24B4B } else { 0xC62828 };
        [mix_hex(base[0], red, amount), base[1], base[2]]
    }
}

fn todo_row_colors(theme: &str, index: usize, todo: &Todo) -> [u32; 3] {
    overdue_colors(theme, todo_colors(theme, index), overdue_days(todo))
}

fn late_text_color(theme: &Theme, late: i32, week: bool, fallback: u32) -> u32 {
    if late > 7 {
        theme.red
    } else if late > 0 {
        if theme.name == "浅玻" { 0xA15A48 } else { 0xE2B2A4 }
    } else if week {
        theme.red
    } else {
        fallback
    }
}

fn glow_color(step: i32) -> u32 {
    const COLORS: [u32; 5] = [0x0E6B3C, 0x1B9A58, 0x2FCB78, 0x1E8F52, 0x147A48];
    COLORS[(step as usize) % COLORS.len()]
}

fn paint(app: &mut App, hdc: HDC) {
    clamp_list_scroll(app);
    app.hits.clear();
    let mut rc: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(app.hwnd, &mut rc); }
    let scale = dpi_scale(app.hwnd);
    let theme = app.theme;
    fill(hdc, rc, theme.glass);
    let header_h = if app.collapsed { rc.bottom } else { (42.0 * scale) as i32 };
    let header_bg = if app.glowing { glow_color(app.glow_step) } else { theme.header };
    if !app.collapsed || app.glowing {
        fill(hdc, RECT { left: 0, top: 0, right: rc.right, bottom: header_h }, header_bg);
    }
    let (label, overdue) = summary(app);
    let shown = if app.glowing { "休息一下".to_string() } else { label };
    let fg = if app.glowing { 0xF4FFF8 } else if overdue { theme.red } else { theme.text };
    let text_y = ((header_h - (18.0 * scale) as i32) / 2).max(2);
    text(hdc, (12.0 * scale) as i32, text_y, &shown, fg, app.font);
    if app.collapsed {
        return;
    }
    let btn_h = (26.0 * scale) as i32;
    let btn_top = ((header_h - btn_h) / 2).max(2);
    let collapse_w = (52.0 * scale) as i32;
    let collapse = RECT { left: rc.right - collapse_w - (8.0 * scale) as i32, top: btn_top, right: rc.right - (8.0 * scale) as i32, bottom: btn_top + btn_h };
    button(app, hdc, collapse, "收起", header_bg, if app.glowing { 0xF4FFF8 } else { theme.cyan }, Hit::Collapse);
    app.hits.push((RECT { left: 0, top: 0, right: rc.right, bottom: header_h }, Hit::Collapse));

    let tabs = [Tab::Todo, Tab::Project, Tab::Calendar, Tab::Lan, Tab::Share, Tab::Settings];
    let mut x = (6.0 * scale) as i32;
    let tab_top = header_h + (6.0 * scale) as i32;
    for tab in tabs {
        let tw = text_width(hdc, tab.name(), app.font) + (16.0 * scale) as i32;
        let cell = RECT { left: x, top: tab_top, right: x + tw, bottom: tab_top + (28.0 * scale) as i32 };
        let on = app.tab == tab;
        button(app, hdc, cell, tab.name(), if on { theme.tab_on } else { theme.glass }, if on { theme.cyan } else { theme.text }, Hit::Tab(tab));
        x += tw + 4;
    }
    let body_top = tab_top + (36.0 * scale) as i32;
    match app.tab {
        Tab::Todo => paint_todo(app, hdc, rc, body_top, scale),
        Tab::Project => paint_project(app, hdc, rc, body_top, scale),
        Tab::Calendar => paint_calendar(app, hdc, rc, body_top, scale),
        Tab::Lan => paint_lan(app, hdc, rc, body_top, scale),
        Tab::Share => paint_share(app, hdc, rc, body_top, scale),
        Tab::Settings => paint_settings(app, hdc, rc, body_top, scale),
    }
}

fn inbox_dir(app: &App) -> PathBuf {
    app.root.join("收件箱")
}

fn lan_identity_path(app: &App) -> PathBuf {
    data_dir(&app.root).join("lan.json")
}

#[derive(Clone)]
struct ShareItem {
    owner: String,
    id: String,
    text: String,
    status: String,
    created: String,
    due: String,
    closed: String,
    progress: i32,
    updated: String,
    name: String,
    gone: bool,
    share_closed: bool,
    share_with: Vec<String>,
    share_revoked: Vec<String>,
}

struct ShareBook {
    local_id: String,
    local_name: String,
    local_port: u16,
    items: Vec<ShareItem>,
    notes: Vec<ShareNote>,
    peers: Vec<lan::Peer>,
    gen: u64,
}

static SHARE_BOOK: Mutex<ShareBook> = Mutex::new(ShareBook {
    local_id: String::new(),
    local_name: String::new(),
    local_port: 0,
    items: Vec::new(),
    notes: Vec::new(),
    peers: Vec::new(),
    gen: 0,
});

static SHARE_PUSH: AtomicBool = AtomicBool::new(false);

fn share_key(owner: &str, id: &str) -> String {
    format!("{owner}:{id}")
}

fn todo_share_parts(todo: &Todo, local_id: &str) -> Option<(String, String)> {
    if todo.gone || todo.shared || todo.share_closed || !todo.share_from.is_empty() {
        if todo.share_from.is_empty() {
            Some((local_id.to_string(), todo.id.clone()))
        } else {
            let orig = todo.id.split_once(':').map(|(_, rest)| rest.to_string()).unwrap_or_else(|| todo.id.clone());
            Some((todo.share_from.clone(), orig))
        }
    } else {
        None
    }
}

fn publish_share_book(app: &App) {
    let local_id = read_json(&lan_identity_path(app), json::obj(vec![])).str_or("id", "");
    let Ok(mut book) = SHARE_BOOK.lock() else { return };
    if !local_id.is_empty() {
        book.local_id = local_id.clone();
    }
    let local_id = book.local_id.clone();
    book.local_name = app.lan_name.clone();
    book.local_port = app.lan.as_ref().map(|lan| lan.tcp_port()).unwrap_or(book.local_port);
    book.items = app
        .todos
        .iter()
        .filter_map(|todo| {
            let (owner, id) = todo_share_parts(todo, &local_id)?;
            Some(ShareItem {
                owner,
                id,
                text: todo.text.clone(),
                status: todo.status.clone(),
                created: todo.created.clone(),
                due: todo.due.clone(),
                closed: todo.closed.clone(),
                progress: todo.progress,
                updated: if todo.updated.is_empty() { todo.created.clone() } else { todo.updated.clone() },
                name: if todo.share_name.is_empty() { app.lan_name.clone() } else { todo.share_name.clone() },
                gone: todo.gone || (todo.share_closed && todo.share_from.is_empty()),
                share_closed: todo.share_closed && todo.share_from.is_empty(),
                share_with: if todo.share_from.is_empty() { todo.share_with.iter().map(|(id, _)| id.clone()).collect() } else { Vec::new() },
                share_revoked: if todo.share_from.is_empty() { todo.share_revoked.iter().map(|(id, _)| id.clone()).collect() } else { Vec::new() },
            })
        })
        .collect();
    let local_note = ShareNote {
        id: local_id.clone(),
        name: app.lan_name.clone(),
        text: app.share_text.clone(),
        updated: if app.share_updated.is_empty() { "1970-01-01T00:00:00".into() } else { app.share_updated.clone() },
    };
    if let Some(existing) = book.notes.iter_mut().find(|note| note.id == local_id) {
        *existing = local_note;
    } else if !local_id.is_empty() {
        book.notes.push(local_note);
    }
    for note in &app.share_notes {
        if note.id.is_empty() || note.id == local_id {
            continue;
        }
        if let Some(existing) = book.notes.iter_mut().find(|old| old.id == note.id) {
            if note.updated > existing.updated {
                *existing = note.clone();
            }
        } else {
            book.notes.push(note.clone());
        }
    }
    book.peers = app
        .lan_peers
        .iter()
        .filter(|peer| peer.online && peer.port != 0 && !peer.ip.is_empty())
        .cloned()
        .collect();
}

fn item_for_peer(item: &ShareItem, local_id: &str, peer_id: &str) -> Option<ShareItem> {
    if peer_id.is_empty() {
        return Some(item.clone());
    }
    if item.owner == local_id {
        let selected = item.share_with.iter().any(|id| id == peer_id);
        let revoked = item.share_revoked.iter().any(|id| id == peer_id);
        if selected && !item.share_closed && !item.gone {
            return Some(item.clone());
        }
        if revoked || (item.share_closed && selected) {
            let mut gone = item.clone();
            gone.gone = true;
            return Some(gone);
        }
        return None;
    }
    if item.owner == peer_id {
        Some(item.clone())
    } else {
        None
    }
}

fn share_body_for(peer_id: &str) -> String {
    let Ok(book) = SHARE_BOOK.lock() else { return "{\"items\":[],\"notes\":[]}".into() };
    let local_id = book.local_id.clone();
    let items = book
        .items
        .iter()
        .filter_map(|item| item_for_peer(item, &local_id, peer_id))
        .map(|item| {
            json::obj(vec![
                ("closed", Json::Str(item.closed.clone())),
                ("created", Json::Str(item.created.clone())),
                ("due", Json::Str(item.due.clone())),
                ("gone", Json::Bool(item.gone)),
                ("id", Json::Str(item.id.clone())),
                ("owner", Json::Str(item.owner.clone())),
                ("progress", Json::Num(item.progress as f64)),
                ("status", Json::Str(item.status.clone())),
                ("text", Json::Str(item.text.clone())),
                ("updated", Json::Str(item.updated.clone())),
                ("name", Json::Str(item.name.clone())),
            ])
        })
        .collect();
    let notes = book
        .notes
        .iter()
        .map(|note| {
            json::obj(vec![
                ("id", Json::Str(note.id.clone())),
                ("name", Json::Str(note.name.clone())),
                ("text", Json::Str(note.text.clone())),
                ("updated", Json::Str(note.updated.clone())),
            ])
        })
        .collect();
    let peers = book
        .peers
        .iter()
        .map(|peer| {
            json::obj(vec![
                ("id", Json::Str(peer.id.clone())),
                ("ip", Json::Str(peer.ip.clone())),
                ("name", Json::Str(peer.name.clone())),
                ("port", Json::Num(peer.port as f64)),
            ])
        })
        .collect();
    json::stringify(&json::obj(vec![
        ("from", Json::Str(book.local_id.clone())),
        ("host", Json::Str(book.local_name.clone())),
        ("port", Json::Num(book.local_port as f64)),
        ("items", Json::Arr(items)),
        ("notes", Json::Arr(notes)),
        ("peers", Json::Arr(peers)),
    ]))
}

fn merge_share_body(body: &str) -> bool {
    let Some(json) = json::parse(body) else { return false };
    let Some(items) = json.get("items").and_then(Json::as_arr) else { return false };
    let Ok(mut book) = SHARE_BOOK.lock() else { return false };
    let local_id = book.local_id.clone();
    let mut changed = false;
    for item in items {
        let owner = item.str_or("owner", "");
        let id = item.str_or("id", "");
        if owner.is_empty() || id.is_empty() || owner == local_id && id.is_empty() {
            continue;
        }
        let updated = item.str_or("updated", "");
        let incoming = ShareItem {
            owner: owner.clone(),
            id: id.clone(),
            text: item.str_or("text", ""),
            status: item.str_or("status", "open"),
            created: item.str_or("created", ""),
            due: item.str_or("due", ""),
            closed: item.str_or("closed", ""),
            progress: item.get("progress").and_then(Json::as_i64).unwrap_or(0).clamp(0, 100) as i32,
            updated: updated.clone(),
            name: item.str_or("name", ""),
            gone: item.get("gone").and_then(Json::as_bool).unwrap_or(false),
            share_closed: false,
            share_with: Vec::new(),
            share_revoked: Vec::new(),
        };
        if let Some(existing) = book.items.iter_mut().find(|old| old.owner == owner && old.id == id) {
            if incoming.updated > existing.updated {
                *existing = incoming;
                changed = true;
            }
        } else if owner != local_id || incoming.gone {
            book.items.push(incoming);
            changed = true;
        } else {
            book.items.push(incoming);
            changed = true;
        }
    }
    if let Some(notes) = json.get("notes").and_then(Json::as_arr) {
        for note in notes {
            let id = note.str_or("id", "");
            if id.is_empty() || id == local_id {
                continue;
            }
            let incoming = ShareNote {
                id: id.clone(),
                name: note.str_or("name", ""),
                text: clip_share_text(&note.str_or("text", "")),
                updated: note.str_or("updated", ""),
            };
            if let Some(existing) = book.notes.iter_mut().find(|old| old.id == id) {
                if incoming.updated > existing.updated || (incoming.updated == existing.updated && incoming.name != existing.name && !incoming.name.is_empty()) {
                    if incoming.updated == existing.updated {
                        existing.name = incoming.name;
                    } else {
                        *existing = incoming;
                    }
                    changed = true;
                }
            } else {
                book.notes.push(incoming);
                changed = true;
            }
        }
    }
    if changed {
        book.gen = book.gen.wrapping_add(1);
        SHARE_PUSH.store(true, Ordering::SeqCst);
    }
    changed
}

fn accept_share(body: String) -> String {
    let from = json::parse(&body).map(|json| json.str_or("from", "")).unwrap_or_default();
    merge_share_body(&body);
    share_body_for(&from)
}

fn apply_share_book(app: &mut App) -> bool {
    let (items, notes, gen, local_id) = {
        let Ok(book) = SHARE_BOOK.lock() else { return false };
        if book.gen == app.share_seen {
            return false;
        }
        (book.items.clone(), book.notes.clone(), book.gen, book.local_id.clone())
    };
    app.share_seen = gen;
    let mut changed = false;
    let mut notes_changed = false;
    for note in notes {
        if note.id.is_empty() || note.id == local_id {
            continue;
        }
        if let Some(existing) = app.share_notes.iter_mut().find(|old| old.id == note.id) {
            if note.updated > existing.updated || note.name != existing.name || note.text != existing.text {
                *existing = note;
                notes_changed = true;
            }
        } else {
            app.share_notes.push(note);
            notes_changed = true;
        }
    }
    if notes_changed {
        save_share_notes(app);
    }
    for item in items {
        let local = item.owner == local_id;
        let todo_id = if local { item.id.clone() } else { share_key(&item.owner, &item.id) };
        if let Some(todo) = app.todos.iter_mut().find(|todo| todo.id == todo_id) {
            if local && !todo.shared && !todo.share_closed && !todo.gone {
                continue;
            }
            if item.updated > todo.updated {
                todo.text = item.text;
                todo.status = item.status;
                todo.created = item.created;
                todo.due = item.due;
                todo.closed = item.closed;
                todo.progress = item.progress;
                if !local {
                    if item.gone && !todo.gone {
                        todo.history.push(note_event(item.updated.clone(), "unshare", item.name.clone()));
                    } else if !item.gone && todo.gone {
                        todo.history.push(note_event(item.updated.clone(), "recv", item.name.clone()));
                    }
                }
                todo.updated = item.updated;
                if !local {
                    todo.gone = item.gone;
                    todo.share_from = item.owner;
                    todo.share_name = item.name;
                }
                changed = true;
            }
        } else if !local {
            app.todos.push(Todo {
                id: todo_id,
                text: item.text,
                status: item.status,
                created: item.created,
                due: item.due,
                closed: item.closed,
                progress: item.progress,
                history: vec![note_event(item.updated.clone(), "recv", item.name.clone())],
                shared: false,
                share_from: item.owner,
                share_name: item.name,
                share_with: Vec::new(),
                share_revoked: Vec::new(),
                share_closed: false,
                updated: item.updated,
                gone: item.gone,
            });
            changed = true;
        }
    }
    if changed {
        let arr = app.todos.iter().map(todo_json).collect();
        let _ = write_json(&data_dir(&app.root).join("todos.json"), &Json::Arr(arr));
        publish_share_book(app);
    }
    changed || notes_changed
}

struct ShareSyncOut {
    replies: Vec<String>,
    failed: Vec<String>,
    stamps: Vec<(String, u64)>,
}

static SHARE_SYNCING: AtomicBool = AtomicBool::new(false);
static SHARE_SENT: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
static SHARE_BACKOFF: Mutex<Option<HashMap<String, (u32, u64)>>> = Mutex::new(None);
static SHARE_OUT: Mutex<Option<ShareSyncOut>> = Mutex::new(None);

fn body_stamp(body: &str) -> u64 {
    let mut hash = 2166136261u64;
    for byte in body.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(16777619);
    }
    hash
}

fn share_ready(id: &str) -> bool {
    let Ok(map) = SHARE_BACKOFF.lock() else { return true };
    map.as_ref().and_then(|map| map.get(id)).map(|(_, next)| now_secs() >= *next).unwrap_or(true)
}

fn note_share_fail(id: &str) {
    let Ok(mut slot) = SHARE_BACKOFF.lock() else { return };
    let map = slot.get_or_insert_with(HashMap::new);
    let fails = map.get(id).map(|(fails, _)| fails.saturating_add(1)).unwrap_or(1).min(6);
    let wait = (8u64 << fails.min(4)).min(120);
    let jitter = (id.bytes().fold(0u64, |sum, byte| sum.wrapping_add(byte as u64)) % 7) + 1;
    map.insert(id.to_string(), (fails, now_secs() + wait + jitter));
}

fn finish_share_sync(app: &mut App) {
    let done = SHARE_OUT.lock().ok().and_then(|mut slot| slot.take());
    let Some(done) = done else { return };
    SHARE_SYNCING.store(false, Ordering::SeqCst);
    for reply in &done.replies {
        merge_share_body(reply);
    }
    let mut fresh = Vec::new();
    for (id, stamp) in &done.stamps {
        if body_stamp(&share_body_for(id)) == *stamp {
            fresh.push(id.clone());
        } else {
            SHARE_PUSH.store(true, Ordering::SeqCst);
        }
    }
    for id in &fresh {
        app.share_linked.insert(id.clone());
        if let Ok(mut slot) = SHARE_BACKOFF.lock() {
            if let Some(map) = slot.as_mut() {
                map.remove(id);
            }
        }
    }
    if let Ok(mut slot) = SHARE_SENT.lock() {
        let sent = slot.get_or_insert_with(HashMap::new);
        for (id, stamp) in &done.stamps {
            if fresh.iter().any(|peer| peer == id) {
                sent.insert(id.clone(), *stamp);
            }
        }
    }
    for id in &done.failed {
        note_share_fail(id);
    }
    let mut noted = false;
    for todo in &mut app.todos {
        if todo.share_from.is_empty() && !todo.share_revoked.is_empty() {
            let before = todo.share_revoked.len();
            todo.share_revoked.retain(|(id, _)| !fresh.iter().any(|peer| peer == id));
            if todo.share_revoked.len() != before {
                noted = true;
            }
        }
    }
    if noted {
        save_todos(app);
    }
    let changed = apply_share_book(app) || noted;
    if changed {
        fit_window(app);
        unsafe { InvalidateRect(app.hwnd, null(), 1); }
    }
}

fn sync_shared_todos(app: &mut App, announce: bool) {
    sync_share_peers(app, announce, 0);
}

fn sync_share_peers(app: &mut App, announce: bool, mode: u8) {
    finish_share_sync(app);
    apply_share_book(app);
    publish_share_book(app);
    refresh_lan(app);
    if SHARE_SYNCING.load(Ordering::SeqCst) {
        SHARE_PUSH.store(true, Ordering::SeqCst);
        return;
    }
    let mut peers: Vec<_> = app
        .lan_peers
        .iter()
        .filter(|peer| peer.online && share_ready(&peer.id))
        .cloned()
        .collect();
    if mode == 2 {
        peers.retain(|peer| share_body_changed(&peer.id));
        let more = peers.len() > 3;
        peers.truncate(3);
        if more {
            SHARE_PUSH.store(true, Ordering::SeqCst);
        }
    } else if mode == 1 {
        peers.retain(|peer| !app.share_linked.contains(&peer.id));
    } else {
        peers.retain(|peer| !app.share_linked.contains(&peer.id) || share_body_changed(&peer.id));
    }
    if peers.is_empty() {
        if announce {
            message(app, "共享", "现在没有已上线的主机。");
        }
        return;
    }
    let Some(lan) = app.lan.clone() else { return };
    let jobs: Vec<(String, String, u64)> = peers
        .iter()
        .map(|peer| {
            let body = share_body_for(&peer.id);
            let stamp = body_stamp(&body);
            (peer.id.clone(), body, stamp)
        })
        .collect();
    SHARE_SYNCING.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        let mut replies = Vec::new();
        let mut failed = Vec::new();
        let mut stamps = Vec::new();
        for (id, body, stamp) in jobs {
            match lan.sync_share(&id, &body) {
                Ok(reply) => {
                    replies.push(reply);
                    stamps.push((id, stamp));
                }
                Err(_) => failed.push(id),
            }
            std::thread::sleep(std::time::Duration::from_millis(40));
        }
        if let Ok(mut slot) = SHARE_OUT.lock() {
            *slot = Some(ShareSyncOut { replies, failed, stamps });
        } else {
            SHARE_SYNCING.store(false, Ordering::SeqCst);
        }
    });
    let _ = announce;
}

fn share_body_changed(peer_id: &str) -> bool {
    let stamp = body_stamp(&share_body_for(peer_id));
    SHARE_SENT.lock().ok().and_then(|sent| sent.as_ref().and_then(|sent| sent.get(peer_id).copied())) != Some(stamp)
}

fn share_names(todo: &Todo) -> String {
    todo.share_with
        .iter()
        .map(|(id, name)| if name.is_empty() { id.clone() } else { name.clone() })
        .collect::<Vec<_>>()
        .join("、")
}

fn share_todo(app: &mut App, id: &str) {
    let owned = app.todos.iter().any(|todo| todo.id == id && todo.share_from.is_empty() && !todo.gone);
    if !owned {
        return;
    }
    refresh_lan(app);
    let local_id = local_peer_id(app);
    let peers: Vec<lan::Peer> = app
        .lan_peers
        .iter()
        .filter(|peer| peer.online && peer.id != local_id)
        .cloned()
        .collect();
    if peers.is_empty() {
        message(app, "共享", "现在没有已上线的主机。");
        return;
    }
    let selected = app
        .todos
        .iter()
        .find(|todo| todo.id == id && todo.shared)
        .map(|todo| todo.share_with.iter().map(|(peer, _)| peer.clone()).collect::<Vec<_>>())
        .unwrap_or_default();
    let Some(chosen) = pick_share_peers(app, &peers, &selected) else { return };
    apply_share_choice(app, id, &peers, &chosen);
}

fn apply_share_choice(app: &mut App, id: &str, peers: &[lan::Peer], chosen: &[String]) {
    let online: Vec<String> = peers.iter().map(|peer| peer.id.clone()).collect();
    let now = now_stamp();
    let mut found = false;
    let mut close_now = false;
    for todo in &mut app.todos {
        if todo.id != id || !todo.share_from.is_empty() || todo.gone {
            continue;
        }
        let kept_offline: Vec<(String, String)> = if todo.shared {
            todo.share_with
                .iter()
                .filter(|(peer, _)| !online.iter().any(|online_id| online_id == peer))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let mut next = kept_offline;
        for peer in peers {
            if chosen.iter().any(|id| id == &peer.id) && !next.iter().any(|(old, _)| old == &peer.id) {
                next.push((peer.id.clone(), peer.name.clone()));
            }
        }
        if next.is_empty() {
            if !todo.shared {
                return;
            }
            close_now = true;
            found = true;
            break;
        }
        let added: Vec<String> = next
            .iter()
            .filter(|(peer, _)| !todo.share_with.iter().any(|(old, _)| old == peer))
            .map(|(peer, name)| if name.is_empty() { peer.clone() } else { name.clone() })
            .collect();
        let removed: Vec<(String, String)> = todo
            .share_with
            .iter()
            .filter(|(peer, _)| !next.iter().any(|(keep, _)| keep == peer))
            .cloned()
            .collect();
        for peer in &removed {
            if !todo.share_revoked.iter().any(|(old, _)| old == &peer.0) {
                todo.share_revoked.push(peer.clone());
            }
        }
        todo.share_with = next;
        todo.shared = true;
        todo.share_closed = false;
        todo.updated = now.clone();
        if !added.is_empty() {
            todo.history.push(note_event(now.clone(), "share", added.join("、")));
        }
        if !removed.is_empty() {
            let names = removed
                .iter()
                .map(|(peer, name)| if name.is_empty() { peer.clone() } else { name.clone() })
                .collect::<Vec<_>>()
                .join("、");
            todo.history.push(note_event(now.clone(), "unshare", names));
        }
        found = true;
    }
    if close_now {
        close_share(app, id);
        return;
    }
    if !found {
        return;
    }
    save_todos(app);
    publish_share_book(app);
    sync_shared_todos(app, false);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn close_share(app: &mut App, id: &str) {
    let now = now_stamp();
    let mut names = String::new();
    let mut found = false;
    for todo in &mut app.todos {
        if todo.id == id && todo.shared && todo.share_from.is_empty() {
            names = share_names(todo);
            for peer in todo.share_with.clone() {
                if !todo.share_revoked.iter().any(|(old, _)| old == &peer.0) {
                    todo.share_revoked.push(peer);
                }
            }
            todo.share_with.clear();
            todo.shared = false;
            todo.share_closed = true;
            todo.updated = now.clone();
            todo.history.push(note_event(now.clone(), "unshare", names.clone()));
            found = true;
        }
    }
    if !found {
        return;
    }
    save_todos(app);
    refresh_lan(app);
    if app.lan_peers.iter().any(|peer| peer.online) {
        sync_shared_todos(app, false);
    }
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn start_lan(app: &mut App) {
    let raw = read_json(&lan_identity_path(app), json::obj(vec![]));
    let mut id = raw.str_or("id", "");
    if id.is_empty() {
        id = lan::new_peer_id();
    }
    let saved = raw.str_or("name", "");
    let name = if saved.trim().is_empty() { lan::host_name() } else { lan::clean_name(&saved) };
    app.lan_name = name.clone();
    set_edit(app.edit_lan, &name);
    let _ = write_json(
        &lan_identity_path(app),
        &json::obj(vec![("id", Json::Str(id.clone())), ("name", Json::Str(name.clone()))]),
    );
    publish_share_book(app);
    app.lan = Some(lan::Lan::start(id, name, inbox_dir(app), Arc::new(ask_incoming), Arc::new(accept_share)));
    publish_share_book(app);
    refresh_lan(app);
}

fn refresh_lan(app: &mut App) {
    let Some(lan) = app.lan.as_ref() else { return };
    let (status, peers, generation) = lan.snapshot();
    app.lan_status = status;
    app.lan_peers = peers;
    app.lan_generation = generation;
    if let Ok(mut book) = SHARE_BOOK.lock() {
        book.peers = app
            .lan_peers
            .iter()
            .filter(|peer| peer.online && peer.port != 0 && !peer.ip.is_empty())
            .cloned()
            .collect();
    }
    if !app.lan_selected.is_empty() && !app.lan_peers.iter().any(|peer| peer.id == app.lan_selected) {
        app.lan_selected.clear();
    }
}

fn save_lan_name(app: &mut App) {
    let name = lan::clean_name(&edit_text(app.edit_lan));
    app.lan_name = name.clone();
    set_edit(app.edit_lan, &name);
    if let Some(lan) = app.lan.as_ref() {
        lan.set_name(&name);
    }
    let raw = read_json(&lan_identity_path(app), json::obj(vec![]));
    let id = {
        let current = raw.str_or("id", "");
        if current.is_empty() { lan::new_peer_id() } else { current }
    };
    let _ = write_json(
        &lan_identity_path(app),
        &json::obj(vec![("id", Json::Str(id)), ("name", Json::Str(name))]),
    );
    refresh_lan(app);
    if !app.share_updated.is_empty() || !app.share_text.is_empty() {
        app.share_updated = now_stamp();
        save_share_notes(app);
        publish_share_book(app);
        sync_shared_todos(app, false);
    }
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn pick_file(hwnd: HWND) -> Option<PathBuf> {
    unsafe {
        let mut file = vec![0u16; 1024];
        let filter: Vec<u16> = "所有文件\0*.*\0\0".encode_utf16().collect();
        let title = wide("选择要发送的文件");
        let mut ofn: OPENFILENAMEW = zeroed();
        ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        ofn.hwndOwner = hwnd;
        ofn.lpstrFilter = filter.as_ptr();
        ofn.lpstrFile = file.as_mut_ptr();
        ofn.nMaxFile = file.len() as u32;
        ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
        ofn.lpstrTitle = title.as_ptr();
        if GetOpenFileNameW(&mut ofn) == 0 {
            return None;
        }
        let len = file.iter().position(|ch| *ch == 0).unwrap_or(file.len());
        let path = String::from_utf16_lossy(&file[..len]);
        if path.is_empty() { None } else { Some(PathBuf::from(path)) }
    }
}

fn send_lan_file(app: &mut App, path: Option<PathBuf>) {
    refresh_lan(app);
    if app.lan_selected.is_empty() || !app.lan_peers.iter().any(|peer| peer.id == app.lan_selected && peer.online) {
        if let Some(lan) = app.lan.as_ref() {
            lan.set_status("先点选一台在线的电脑。".into());
        }
        refresh_lan(app);
        unsafe { InvalidateRect(app.hwnd, null(), 1); }
        return;
    }
    let Some(path) = path.or_else(|| pick_file(app.hwnd)) else { return };
    if let Some(lan) = app.lan.as_ref() {
        lan.send_file(&app.lan_selected, path);
    }
    refresh_lan(app);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn open_inbox(app: &App) {
    let dir = inbox_dir(app);
    let _ = fs::create_dir_all(&dir);
    unsafe {
        ShellExecuteW(app.hwnd, wide("open").as_ptr(), wide(&dir.to_string_lossy()).as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

fn clip_share_text(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    normalized.chars().take(SHARE_TEXT_LIMIT).collect()
}

fn share_notes_path(app: &App) -> PathBuf {
    data_dir(&app.root).join("share_notes.json")
}

fn local_peer_id(app: &App) -> String {
    read_json(&lan_identity_path(app), json::obj(vec![])).str_or("id", "")
}

fn load_share_notes(app: &mut App) {
    let raw = read_json(&share_notes_path(app), json::obj(vec![]));
    app.share_text = clip_share_text(&raw.str_or("text", ""));
    app.share_updated = raw.str_or("updated", "");
    app.share_notes = raw
        .get("notes")
        .and_then(Json::as_arr)
        .unwrap_or(&[])
        .iter()
        .filter_map(|note| {
            let id = note.str_or("id", "");
            if id.is_empty() {
                None
            } else {
                Some(ShareNote {
                    id,
                    name: note.str_or("name", ""),
                    text: clip_share_text(&note.str_or("text", "")),
                    updated: note.str_or("updated", ""),
                })
            }
        })
        .collect();
}

fn save_share_notes(app: &App) {
    let notes = app
        .share_notes
        .iter()
        .map(|note| {
            json::obj(vec![
                ("id", Json::Str(note.id.clone())),
                ("name", Json::Str(note.name.clone())),
                ("text", Json::Str(note.text.clone())),
                ("updated", Json::Str(note.updated.clone())),
            ])
        })
        .collect();
    let _ = write_json(
        &share_notes_path(app),
        &json::obj(vec![
            ("text", Json::Str(app.share_text.clone())),
            ("updated", Json::Str(app.share_updated.clone())),
            ("notes", Json::Arr(notes)),
        ]),
    );
}

fn share_body_top(scale: f32) -> i32 {
    let header_h = (42.0 * scale) as i32;
    let tab_top = header_h + (6.0 * scale) as i32;
    tab_top + (36.0 * scale) as i32
}

fn share_list_top(scale: f32) -> i32 {
    let field_bottom = share_body_top(scale) + (48.0 * scale) as i32 + (78.0 * scale) as i32;
    field_bottom + (34.0 * scale) as i32 + (12.0 * scale) as i32 + (24.0 * scale) as i32
}

fn share_edit_rect(hwnd: HWND, scale: f32) -> RECT {
    let mut rc = RECT { left: 0, top: 0, right: 460, bottom: 640 };
    unsafe { GetClientRect(hwnd, &mut rc); }
    let top = share_body_top(scale) + (48.0 * scale) as i32;
    RECT {
        left: 8,
        top,
        right: (rc.right - 8).max(40),
        bottom: top + (78.0 * scale) as i32,
    }
}

struct ShareRow {
    id: String,
    name: String,
    text: String,
    online: bool,
}

fn share_rows(app: &App) -> Vec<ShareRow> {
    let local_id = local_peer_id(app);
    let mut rows = Vec::new();
    for peer in &app.lan_peers {
        if !peer.online {
            continue;
        }
        let note = app.share_notes.iter().find(|note| note.id == peer.id);
        let text = note.map(|note| note.text.clone()).unwrap_or_default();
        if text.trim().is_empty() {
            continue;
        }
        rows.push(ShareRow {
            id: peer.id.clone(),
            name: peer.name.clone(),
            text,
            online: true,
        });
    }
    for note in &app.share_notes {
        if note.id == local_id || note.text.trim().is_empty() || rows.iter().any(|row| row.id == note.id) {
            continue;
        }
        rows.push(ShareRow {
            id: note.id.clone(),
            name: if note.name.is_empty() { "其他主机".into() } else { note.name.clone() },
            text: note.text.clone(),
            online: false,
        });
    }
    rows
}

fn wrap_lines(hdc: HDC, text: &str, font: HFONT, max_w: i32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.replace('\r', "").split('\n') {
        if para.is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut cur = String::new();
        for ch in para.chars() {
            let next = format!("{cur}{ch}");
            if !cur.is_empty() && text_width(hdc, &next, font) > max_w {
                lines.push(cur);
                cur = ch.to_string();
            } else {
                cur = next;
            }
        }
        lines.push(cur);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn clipboard_set(hwnd: HWND, text: &str) -> bool {
    unsafe {
        if windows_sys::Win32::System::DataExchange::OpenClipboard(hwnd) == 0 {
            return false;
        }
        let _ = windows_sys::Win32::System::DataExchange::EmptyClipboard();
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        let handle = windows_sys::Win32::System::Memory::GlobalAlloc(windows_sys::Win32::System::Memory::GMEM_MOVEABLE, bytes);
        if handle.is_null() {
            windows_sys::Win32::System::DataExchange::CloseClipboard();
            return false;
        }
        let ptr = windows_sys::Win32::System::Memory::GlobalLock(handle) as *mut u16;
        if ptr.is_null() {
            windows_sys::Win32::System::DataExchange::CloseClipboard();
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        windows_sys::Win32::System::Memory::GlobalUnlock(handle);
        let ok = windows_sys::Win32::System::DataExchange::SetClipboardData(13, handle as _);
        windows_sys::Win32::System::DataExchange::CloseClipboard();
        !ok.is_null()
    }
}

fn clipboard_get() -> Option<String> {
    unsafe {
        if windows_sys::Win32::System::DataExchange::OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let handle = windows_sys::Win32::System::DataExchange::GetClipboardData(13);
        if handle.is_null() {
            windows_sys::Win32::System::DataExchange::CloseClipboard();
            return None;
        }
        let ptr = windows_sys::Win32::System::Memory::GlobalLock(handle) as *const u16;
        if ptr.is_null() {
            windows_sys::Win32::System::DataExchange::CloseClipboard();
            return None;
        }
        let mut len = 0usize;
        while *ptr.add(len) != 0 && len < 20000 {
            len += 1;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
        windows_sys::Win32::System::Memory::GlobalUnlock(handle);
        windows_sys::Win32::System::DataExchange::CloseClipboard();
        Some(text)
    }
}

fn commit_share_edit(app: &mut App) {
    let text = clip_share_text(&edit_text(app.edit_share));
    if text == app.share_text {
        return;
    }
    app.share_text = text;
    app.share_updated = now_stamp();
    set_edit(app.edit_share, &app.share_text.replace('\n', "\r\n"));
    save_share_notes(app);
    publish_share_book(app);
    sync_shared_todos(app, false);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn copy_share(app: &App, id: &str) {
    let text = if id.is_empty() {
        if unsafe { IsWindowVisible(app.edit_share) } != 0 {
            clip_share_text(&edit_text(app.edit_share))
        } else {
            app.share_text.clone()
        }
    } else {
        share_rows(app).into_iter().find(|row| row.id == id).map(|row| row.text).unwrap_or_default()
    };
    let _ = clipboard_set(app.hwnd, &text);
}

fn paste_share(app: &mut App) {
    let Some(text) = clipboard_get() else { return };
    let pasted = clip_share_text(&text);
    set_edit(app.edit_share, &pasted.replace('\n', "\r\n"));
    if pasted == app.share_text {
        return;
    }
    app.share_text = pasted;
    app.share_updated = now_stamp();
    save_share_notes(app);
    publish_share_book(app);
    sync_shared_todos(app, false);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn push_share_change(app: &mut App, id: &str) {
    let shared = app.todos.iter().any(|todo| {
        todo.id == id && (todo.shared || !todo.share_from.is_empty() || todo.share_closed || todo.gone)
    });
    if shared {
        sync_shared_todos(app, false);
    }
}

fn paint_share(app: &mut App, hdc: HDC, rc: RECT, body_top: i32, scale: f32) {
    let theme = app.theme;
    refresh_lan(app);
    text(hdc, 8, body_top, "按名字查看各台电脑的公告。只能改自己的，复制粘贴都可以。", theme.text_dim, app.font_small);
    let mine = if app.lan_name.is_empty() { "我".to_string() } else { format!("我 · {}", app.lan_name) };
    text(hdc, 8, body_top + (22.0 * scale) as i32, &mine, theme.text, app.font_bold);
    let copy_mine = RECT {
        left: rc.right - (128.0 * scale) as i32,
        top: body_top + (18.0 * scale) as i32,
        right: rc.right - (70.0 * scale) as i32,
        bottom: body_top + (42.0 * scale) as i32,
    };
    let paste = RECT {
        left: rc.right - (64.0 * scale) as i32,
        top: copy_mine.top,
        right: rc.right - 8,
        bottom: copy_mine.bottom,
    };
    button(app, hdc, copy_mine, "复制", theme.panel, theme.text, Hit::CopyShare(String::new()));
    button(app, hdc, paste, "粘贴", theme.tab_on, theme.cyan, Hit::PasteShare);
    let field = share_edit_rect(app.hwnd, scale);
    fill_round(hdc, field, theme.panel, (10.0 * scale) as i32);
    app.hits.push((field, Hit::FocusShare));
    let shown = if unsafe { IsWindowVisible(app.edit_share) } != 0 {
        clip_share_text(&edit_text(app.edit_share))
    } else {
        app.share_text.clone()
    };
    if shown.trim().is_empty() {
        text(hdc, field.left + 8, field.top + 6, "写下要给其他电脑看的公告", theme.text_dim, app.font);
    } else {
        let lines = wrap_lines(hdc, &shown, app.font, field.right - field.left - 16);
        for (index, line) in lines.iter().take(3).enumerate() {
            text(hdc, field.left + 8, field.top + 6 + index as i32 * (18.0 * scale) as i32, line, theme.text, app.font);
        }
    }
    let save = RECT {
        left: 8,
        top: field.bottom + (8.0 * scale) as i32,
        right: 8 + (64.0 * scale) as i32,
        bottom: field.bottom + (34.0 * scale) as i32,
    };
    button(app, hdc, save, "保存", theme.tab_on, theme.cyan, Hit::SaveShare);
    text(hdc, save.right + 8, save.top + 6, "改完点保存，或离开输入框，有变更才会发出去。", theme.text_dim, app.font_small);
    let rows = share_rows(app);
    if rows.is_empty() {
        app.content_h = 0;
        return;
    }
    let list_top = share_list_top(scale);
    let list_bottom = rc.bottom - (8.0 * scale) as i32;
    text(hdc, 8, list_top - (24.0 * scale) as i32, "其他电脑", theme.text, app.font_bold);
    app.content_h = rows.len() as i32 * (78.0 * scale) as i32;
    let scroll = app.scroll;
    let edits = app.edit_share_peers.clone();
    let mut shown_slot = 0usize;
    unsafe {
        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, rc.left, list_top, rc.right, list_bottom);
        for (index, row) in rows.iter().enumerate() {
            let y = list_top + index as i32 * (78.0 * scale) as i32 - scroll;
            let card = RECT { left: 8, top: y, right: rc.right - 8, bottom: y + (70.0 * scale) as i32 };
            let edit_top = card.top + (28.0 * scale) as i32;
            let edit_h = (36.0 * scale) as i32;
            let edit_shown = edit_top >= list_top && edit_top + edit_h <= list_bottom;
            if edit_shown {
                shown_slot += 1;
            }
            if card.bottom <= list_top || card.top >= list_bottom {
                continue;
            }
            fill_round(hdc, card, theme.panel, (10.0 * scale) as i32);
            let title = if row.online { row.name.clone() } else { format!("{} · 未上线", row.name) };
            text(hdc, card.left + 10, card.top + 6, &title, theme.cyan, app.font);
            let copy = RECT {
                left: card.right - (56.0 * scale) as i32,
                top: card.top + 6,
                right: card.right - 8,
                bottom: card.top + (28.0 * scale) as i32,
            };
            if let Some(hit) = clip_to_view(copy, list_top, list_bottom) {
                button(app, hdc, copy, "复制", theme.tab_on, theme.cyan, Hit::CopyShare(row.id.clone()));
                if let Some(last) = app.hits.last_mut() {
                    last.0 = hit;
                }
            }
            let edit = if edit_shown { edits.get(shown_slot - 1).copied() } else { None };
            let edit_visible = edit.map(|hwnd| IsWindowVisible(hwnd) != 0).unwrap_or(false);
            if !edit_visible {
                let lines = wrap_lines(hdc, &row.text, app.font_small, card.right - card.left - 20);
                for (line_i, line) in lines.iter().take(2).enumerate() {
                    text(hdc, card.left + 10, card.top + (30.0 * scale) as i32 + line_i as i32 * (16.0 * scale) as i32, line, theme.text, app.font_small);
                }
            }
        }
        RestoreDC(hdc, saved);
    }
}

fn paint_lan(app: &mut App, hdc: HDC, rc: RECT, body_top: i32, scale: f32) {
    let theme = app.theme;
    refresh_lan(app);
    text(hdc, 8, body_top, "双击在线的电脑，可拖入文件或文件夹。", theme.text_dim, app.font_small);
    text(hdc, 8, body_top + (22.0 * scale) as i32, "我的名字", theme.text, app.font);
    let save = RECT {
        left: rc.right - (60.0 * scale) as i32,
        top: (108.0 * scale) as i32,
        right: rc.right - 8,
        bottom: (136.0 * scale) as i32,
    };
    let field = RECT {
        left: (8.0 * scale) as i32,
        top: (108.0 * scale) as i32,
        right: rc.right - (68.0 * scale) as i32,
        bottom: (136.0 * scale) as i32,
    };
    fill_round(hdc, field, theme.panel, (10.0 * scale) as i32);
    let shown = edit_text(app.edit_lan);
    let label = if shown.is_empty() { app.lan_name.clone() } else { shown };
    text(hdc, field.left + 8, field.top + 6, &label, theme.text, app.font);
    app.hits.push((field, Hit::FocusLan));
    button(app, hdc, save, "保存", theme.tab_on, theme.cyan, Hit::SaveLanName);

    let send = RECT { left: 8, top: (148.0 * scale) as i32, right: 8 + (88.0 * scale) as i32, bottom: (176.0 * scale) as i32 };
    let inbox = RECT { left: send.right + 8, top: send.top, right: send.right + 8 + (88.0 * scale) as i32, bottom: send.bottom };
    button(app, hdc, send, "发送文件", theme.tab_on, theme.cyan, Hit::SendLan);
    button(app, hdc, inbox, "收件箱", theme.panel, theme.text, Hit::OpenInbox);
    text(hdc, 8, (184.0 * scale) as i32, &app.lan_status, theme.text_dim, app.font_small);
    text(hdc, 8, (206.0 * scale) as i32, "局域网电脑", theme.text, app.font_bold);

    let list_top = (230.0 * scale) as i32;
    let list_bottom = rc.bottom - (8.0 * scale) as i32;
    if app.lan_peers.is_empty() {
        text(hdc, 8, list_top, "还没有发现其他已登录的客户端。", theme.text_dim, app.font);
        app.content_h = 0;
        return;
    }
    let peers = app.lan_peers.clone();
    let scroll = app.scroll;
    let row_step = (40.0 * scale) as i32;
    app.content_h = peers.len() as i32 * row_step;
    unsafe {
        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, rc.left, list_top, rc.right, list_bottom);
        for (index, peer) in peers.iter().enumerate() {
            let y = list_top + index as i32 * row_step - scroll;
            let row = RECT { left: 8, top: y, right: rc.right - 8, bottom: y + (34.0 * scale) as i32 };
            let Some(hit) = clip_to_view(row, list_top, list_bottom) else { continue };
            let on = peer.id == app.lan_selected;
            fill_round(hdc, row, if on { theme.tab_on } else { theme.panel }, (10.0 * scale) as i32);
            let mark = if peer.online { "在线" } else { "离线" };
            let mark_color = if peer.online { theme.cyan } else { theme.text_dim };
            text(hdc, row.left + 10, row.top + 8, mark, mark_color, app.font_small);
            let clock = online_age(peer);
            let clock_w = text_width(hdc, &clock, app.font_small);
            text(hdc, row.right - 10 - clock_w, row.top + 8, &clock, theme.text_dim, app.font_small);
            let name_left = row.left + 10 + text_width(hdc, "离线", app.font_small) + 8;
            let name_right = row.right - 16 - clock_w;
            let line = ellipsize(hdc, &format!("{}  ·  {}", peer.name, peer.ip), app.font, (name_right - name_left).max(20));
            text(hdc, name_left, row.top + 8, &line, if on { theme.cyan } else if peer.online { theme.text } else { theme.text_dim }, app.font);
            app.hits.push((hit, Hit::LanPeer(peer.id.clone())));
        }
        RestoreDC(hdc, saved);
    }
}

fn online_age(peer: &lan::Peer) -> String {
    let end = if peer.online { now_secs() } else { peer.seen.max(peer.online_at) };
    let seconds = end.saturating_sub(peer.online_at);
    let days = seconds / 86400;
    let hours = (seconds % 86400) / 3600;
    let minutes = (seconds % 3600) / 60;
    if days > 0 {
        format!("{}天", days)
    } else if hours > 0 {
        format!("{}时", hours)
    } else if minutes > 0 {
        format!("{}分", minutes)
    } else {
        "刚".into()
    }
}

fn paint_todo(app: &mut App, hdc: HDC, rc: RECT, body_top: i32, scale: f32) {
    let theme = app.theme;
    let add = RECT {
        left: rc.right - (60.0 * scale) as i32,
        top: (78.0 * scale) as i32,
        right: rc.right - (8.0 * scale) as i32,
        bottom: (106.0 * scale) as i32,
    };
    let field = RECT {
        left: (8.0 * scale) as i32,
        top: (78.0 * scale) as i32,
        right: rc.right - (68.0 * scale) as i32,
        bottom: (106.0 * scale) as i32,
    };
    fill_round(hdc, field, theme.panel, (10.0 * scale) as i32);
    let todo_text = edit_text(app.edit_todo);
    if todo_text.is_empty() {
        text(hdc, field.left + 8, field.top + 6, "写一条待办", theme.text_dim, app.font);
    } else {
        text(hdc, field.left + 8, field.top + 6, &todo_text, theme.text, app.font);
    }
    app.hits.push((field, Hit::FocusTodo));
    button(app, hdc, add, "添加", theme.tab_on, theme.cyan, Hit::AddTodo);
    let list_top = body_top + (36.0 * scale) as i32;
    let list_bottom = rc.bottom - (8.0 * scale) as i32;
    let mut y = list_top - app.scroll;
    let visible: Vec<Todo> = app.todos.iter().filter(|t| todo_listed(t)).cloned().collect();
    if visible.is_empty() {
        text(hdc, 8, list_top, if app.todos.is_empty() { "暂无待办" } else { "没有未完成的待办" }, theme.text_dim, app.font);
        app.content_h = 40;
        return;
    }
    let start_y = y;
    let saved = unsafe { SaveDC(hdc) };
    unsafe { IntersectClipRect(hdc, rc.left, list_top, rc.right, list_bottom); }
    for (index, todo) in visible.iter().enumerate() {
        let opened = app.expanded.contains(&todo.id);
        let row_h = if opened { (108.0 * scale) as i32 } else { (36.0 * scale) as i32 };
        let row = RECT { left: 6, top: y, right: rc.right - 6, bottom: y + row_h - 4 };
        if row.bottom > list_top && row.top < list_bottom {
            let colors = todo_row_colors(theme.name, index, todo);
            let late = overdue_days(todo);
            fill_round(hdc, row, colors[0], (10.0 * scale) as i32);
            text(hdc, row.left + 8, row.top + 8, &format!("{}", index + 1), colors[1], app.font_bold);
            let late_color = late_text_color(&theme, late, week_reminder(todo), colors[2]);
            let age = open_age(todo);
            let age_w = text_width(hdc, &age, app.font_small);
            text(hdc, row.right - age_w - 10, row.top + 10, &age, late_color, app.font_small);
            let fg = if todo_active(todo) { colors[1] } else { colors[2] };
            let progress = format!("{}%", todo.progress);
            let progress_w = text_width(hdc, &progress, app.font_small);
            text(hdc, row.right - age_w - progress_w - 18, row.top + 10, &progress, colors[2], app.font_small);
            let title = ellipsize(hdc, &todo.text, app.font, row.right - row.left - age_w - progress_w - 62);
            text(hdc, row.left + 32, row.top + 8, &title, fg, app.font);
            if let Some(hit) = clip_to_view(row, list_top, list_bottom) {
                app.hits.push((hit, Hit::TodoRow(todo.id.clone())));
            }
            if opened {
                let mut meta = format!("{} · {} · 进度 {}%", status_label(&todo.status), todo.due, todo.progress);
                if !todo.share_from.is_empty() {
                    meta.push_str(&format!(" · 来自 {}", if todo.share_name.is_empty() { "其他主机" } else { &todo.share_name }));
                } else if todo.shared {
                    let names = share_names(todo);
                    if names.is_empty() {
                        meta.push_str(" · 已共享，还没送到");
                    } else {
                        meta.push_str(&format!(" · 共享给 {names}"));
                    }
                }
                text(hdc, row.left + 8, row.top + (34.0 * scale) as i32, &meta, if week_reminder(todo) { theme.red } else { colors[2] }, app.font_small);
                let py = row.top + (52.0 * scale) as i32;
                let mut px = row.left + 8;
                for value in [0, 25, 50, 75, 100] {
                    let b = RECT { left: px, top: py, right: px + (40.0 * scale) as i32, bottom: py + (22.0 * scale) as i32 };
                    let on = todo.progress == value;
                    button(app, hdc, b, &format!("{value}"), if on { theme.tab_on } else { colors[0] }, if on { theme.cyan } else { colors[2] }, Hit::TodoProgress(todo.id.clone(), value));
                    px += (44.0 * scale) as i32;
                }
                let by = row.top + (78.0 * scale) as i32;
                let mut bx = row.left + 8;
                if todo.status == "open" {
                    for (label, status, color) in [("完成", "done", theme.done), ("终止", "stopped", theme.stop), ("失败", "failed", theme.fail), ("暂停", "paused", theme.cyan)] {
                        let b = RECT { left: bx, top: by, right: bx + (40.0 * scale) as i32, bottom: by + (22.0 * scale) as i32 };
                        button(app, hdc, b, label, colors[0], color, Hit::TodoStatus(todo.id.clone(), status.into()));
                        bx += (44.0 * scale) as i32;
                    }
                } else {
                    let b = RECT { left: bx, top: by, right: bx + (44.0 * scale) as i32, bottom: by + (22.0 * scale) as i32 };
                    button(app, hdc, b, "恢复", colors[0], theme.cyan, Hit::TodoStatus(todo.id.clone(), "open".into()));
                    bx += (48.0 * scale) as i32;
                }
                if todo.share_from.is_empty() {
                    let b = RECT { left: bx, top: by, right: bx + (40.0 * scale) as i32, bottom: by + (22.0 * scale) as i32 };
                    button(app, hdc, b, "共享", colors[0], theme.cyan, Hit::TodoShare(todo.id.clone()));
                    bx += (44.0 * scale) as i32;
                    if todo.shared {
                        let close = RECT { left: bx, top: by, right: bx + (40.0 * scale) as i32, bottom: by + (22.0 * scale) as i32 };
                        button(app, hdc, close, "关闭", colors[0], theme.cyan, Hit::TodoUnshare(todo.id.clone()));
                    }
                }
                let del = RECT { left: row.right - (36.0 * scale) as i32, top: by, right: row.right - 6, bottom: by + (22.0 * scale) as i32 };
                button(app, hdc, del, "删", colors[0], theme.text_dim, Hit::TodoDelete(todo.id.clone()));
            }
        }
        y += row_h;
    }
    unsafe { RestoreDC(hdc, saved); }
    app.content_h = y - start_y + app.scroll;
    app.hits.retain_mut(|(hit, _)| {
        if hit.bottom <= list_top || hit.top >= list_bottom || hit.top >= list_top && hit.bottom <= list_bottom {
            return hit.bottom > hit.top;
        }
        if let Some(clipped) = clip_to_view(*hit, list_top, list_bottom) {
            *hit = clipped;
            true
        } else {
            false
        }
    });
}

fn paint_project(app: &mut App, hdc: HDC, rc: RECT, _body_top: i32, scale: f32) {
    let theme = app.theme;
    text(hdc, 8, (78.0 * scale) as i32, "关注的项目文件夹", theme.text_dim, app.font);
    let refresh = RECT { left: rc.right - (60.0 * scale) as i32, top: (74.0 * scale) as i32, right: rc.right - 8, bottom: (100.0 * scale) as i32 };
    button(app, hdc, refresh, "刷新", theme.tab_on, theme.cyan, Hit::RefreshWatch);
    let browse = RECT { left: rc.right - (132.0 * scale) as i32, top: (108.0 * scale) as i32, right: rc.right - (72.0 * scale) as i32, bottom: (136.0 * scale) as i32 };
    let add = RECT { left: rc.right - (66.0 * scale) as i32, top: (108.0 * scale) as i32, right: rc.right - 8, bottom: (136.0 * scale) as i32 };
    let field = RECT {
        left: (8.0 * scale) as i32,
        top: (108.0 * scale) as i32,
        right: rc.right - (140.0 * scale) as i32,
        bottom: (136.0 * scale) as i32,
    };
    fill_round(hdc, field, theme.panel, (10.0 * scale) as i32);
    let watch_text = edit_text(app.edit_watch);
    if watch_text.is_empty() {
        text(hdc, field.left + 8, field.top + 6, "文件夹路径", theme.text_dim, app.font);
    } else {
        text(hdc, field.left + 8, field.top + 6, &watch_text, theme.text, app.font);
    }
    app.hits.push((field, Hit::FocusWatch));
    button(app, hdc, browse, "浏览", theme.panel, theme.text, Hit::BrowseWatch);
    button(app, hdc, add, "添加", theme.tab_on, theme.cyan, Hit::AddWatch);
    let palette = card_palette(theme.name);
    let list_top = (148.0 * scale) as i32;
    let list_bottom = rc.bottom - (8.0 * scale) as i32;
    let top = list_top - app.scroll;
    if app.watched.is_empty() {
        text(hdc, 8, list_top, "还没有关注的文件夹。粘贴路径或点浏览后添加。", theme.text_dim, app.font);
        app.content_h = 0;
        return;
    }
    let gap = (8.0 * scale) as i32;
    let card_w = rc.right - gap * 2;
    let card_h = (104.0 * scale) as i32;
    let watched = app.watched.clone();
    unsafe {
        let saved = SaveDC(hdc);
        IntersectClipRect(hdc, rc.left, list_top, rc.right, list_bottom);
        for (index, item) in watched.iter().enumerate() {
            let left = gap;
            let y = top + index as i32 * (card_h + gap);
            let card = RECT { left, top: y, right: left + card_w, bottom: y + card_h };
            if card.bottom <= list_top || card.top >= list_bottom {
                continue;
            }
            let colors = palette[index % palette.len()];
            fill_round(hdc, card, colors[0], (12.0 * scale) as i32);
            text(hdc, left + 10, y + 8, &item.name, colors[1], app.font_bold);
            let exists = Path::new(&item.path).is_dir();
            let changed = exists && folder_stamp(&item.path) > *app.watch_seen.get(&item.id).unwrap_or(&0);
            let path_text = if !exists {
                format!("路径不可用：{}", item.path)
            } else if changed {
                format!("有更新  {}", item.path)
            } else {
                item.path.clone()
            };
            let path_show = ellipsize(hdc, &path_text, app.font_small, card_w - 20);
            text(hdc, left + 10, y + 30, &path_show, if exists { colors[2] } else { theme.red }, app.font_small);
            let note = app.notes.get(&item.id).or_else(|| app.notes.get(&item.name));
            let note_text = match note {
                Some((text, status)) if !text.is_empty() || !status.is_empty() => {
                    if status.is_empty() { text.clone() } else { format!("[{}] {}", status, text) }
                }
                _ => "尚无备注".into(),
            };
            let note_show = ellipsize(hdc, &note_text, app.font_small, card_w - 20);
            text(hdc, left + 10, y + 48, &note_show, colors[2], app.font_small);
            let labels = [("打开", Hit::OpenWatch(item.path.clone()), theme.cyan), ("备注", Hit::NoteWatch(item.id.clone(), item.name.clone()), theme.text), ("编辑", Hit::EditWatch(item.id.clone()), theme.text), ("移除", Hit::RemoveWatch(item.id.clone()), theme.red)];
            let bw = (card_w - 28) / 4;
            for (i, (label, hit, fg)) in labels.into_iter().enumerate() {
                let b = RECT {
                    left: left + 8 + i as i32 * (bw + 4),
                    top: y + (70.0 * scale) as i32,
                    right: left + 8 + i as i32 * (bw + 4) + bw,
                    bottom: y + (94.0 * scale) as i32,
                };
                if let Some(clipped) = clip_to_view(b, list_top, list_bottom) {
                    button(app, hdc, b, label, if label == "打开" { theme.tab_on } else { theme.panel }, fg, hit);
                    if let Some(last) = app.hits.last_mut() {
                        last.0 = clipped;
                    }
                }
            }
        }
        RestoreDC(hdc, saved);
    }
    app.content_h = watched.len() as i32 * (card_h + gap);
}

fn paint_calendar(app: &mut App, hdc: HDC, rc: RECT, body_top: i32, scale: f32) {
    let theme = app.theme;
    let prev = RECT { left: 8, top: body_top, right: 8 + (32.0 * scale) as i32, bottom: body_top + (28.0 * scale) as i32 };
    let next = RECT { left: rc.right - 8 - (32.0 * scale) as i32, top: body_top, right: rc.right - 8, bottom: body_top + (28.0 * scale) as i32 };
    button(app, hdc, prev, "‹", theme.tab_on, theme.cyan, Hit::PrevMonth);
    button(app, hdc, next, "›", theme.tab_on, theme.cyan, Hit::NextMonth);
    let title = format!("{}年{}月", app.cal_year, app.cal_month);
    let tw = text_width(hdc, &title, app.font_bold);
    text(hdc, (rc.right - tw) / 2, body_top + 4, &title, theme.text, app.font_bold);
    let grid_top = body_top + (34.0 * scale) as i32;
    let cell_w = (rc.right - 12) / 7;
    for (i, name) in cal::WEEKDAYS.iter().enumerate() {
        let color = if i >= 5 { theme.red } else { theme.text };
        text(hdc, 8 + i as i32 * cell_w + cell_w / 2 - 6, grid_top, name, color, app.font_bold);
    }
    let cells = cal::month_cells(app.cal_year, app.cal_month);
    let cell_h = (52.0 * scale) as i32;
    let today = today();
    for (idx, day) in cells.iter().enumerate() {
        let r = (idx / 7) as i32;
        let c = (idx % 7) as i32;
        let cell = RECT {
            left: 6 + c * cell_w,
            top: grid_top + (22.0 * scale) as i32 + r * cell_h,
            right: 6 + c * cell_w + cell_w - 2,
            bottom: grid_top + (22.0 * scale) as i32 + r * cell_h + cell_h - 2,
        };
        let marks = app.cal.marks(day);
        let in_month = day.m == app.cal_month;
        let is_today = day.y == today.y && day.m == today.m && day.d == today.d;
        let is_selected = day.y == app.selected.y && day.m == app.selected.m && day.d == app.selected.d;
        let mut bg = if in_month { theme.panel } else { theme.offmonth };
        if is_today { bg = theme.today; }
        let mut fg = if in_month { theme.text } else { theme.text_dim };
        let mut sub_fg = if in_month { theme.text_dim } else { theme.offtext };
        let has_todo = app.todos.iter().any(|t| t.due == day.iso() && todo_listed(t));
        if let Some(index) = app.todos.iter().position(|t| t.due == day.iso() && !t.gone) {
            let colors = todo_row_colors(theme.name, index, &app.todos[index]);
            bg = colors[0];
            fg = colors[1];
            sub_fg = colors[2];
        } else if is_selected {
            bg = theme.select;
        }
        if in_range(day, &app.range_from, &app.range_to) && !is_selected {
            bg = theme.select;
        }
        if is_selected { fg = theme.cyan; }
        if marks.rest && in_month && !is_selected { fg = theme.red; }
        if marks.work && in_month && !is_selected { fg = theme.blue; }
        fill_round(hdc, cell, bg, (8.0 * scale) as i32);
        if is_selected {
            fill_round(hdc, RECT { left: cell.left + 2, top: cell.top + 2, right: cell.right - 2, bottom: cell.top + 5 }, theme.cyan, 2);
        } else if is_today {
            fill_round(hdc, RECT { left: cell.left + 3, top: cell.bottom - 4, right: cell.right - 3, bottom: cell.bottom - 2 }, theme.cyan, 2);
        }
        let _ = has_todo;
        text(hdc, cell.left + 4, cell.top + 3, &day.d.to_string(), fg, app.font_bold);
        let sub = if !marks.label.is_empty() { marks.label.clone() } else { marks.lunar.clone() };
        text(hdc, cell.left + 4, cell.top + (20.0 * scale) as i32, &sub, sub_fg, app.font_small);
        let day_todos: Vec<_> = app.todos.iter().filter(|t| t.due == day.iso() && !t.gone).cloned().collect();
        let mut tag = marks.tag.clone();
        if !day_todos.is_empty() {
            let open_n = day_todos.iter().filter(|t| todo_active(t)).count();
            let mark = if open_n == day_todos.len() { format!("{}项", day_todos.len()) } else { format!("记{}", day_todos.len()) };
            tag = if tag.is_empty() { mark } else { format!("{}{}", tag, mark) };
        }
        if day_todos.iter().any(week_reminder) {
            tag.push('催');
        }
        let op_n = app.todos.iter().flat_map(|todo| todo.history.iter()).filter(|event| event.at.starts_with(&day.iso())).count();
        if op_n > 0 {
            let mark = format!("录{}", op_n);
            tag = if tag.is_empty() { mark } else { format!("{}{}", tag, mark) };
        }
        if !tag.is_empty() {
            let mut color = if marks.tag == "休" { theme.red } else { theme.cyan };
            if !day_todos.is_empty() && marks.tag != "休" {
                let statuses: HashSet<_> = day_todos.iter().map(|t| t.status.clone()).collect();
                if statuses.len() == 1 && statuses.contains("done") { color = theme.done; }
                else if statuses.contains("failed") { color = theme.fail; }
                else if statuses.contains("stopped") && !statuses.contains("open") && !statuses.contains("paused") { color = theme.stop; }
            }
            if day_todos.iter().any(week_reminder) { color = theme.red; }
            text(hdc, cell.left + 4, cell.top + (34.0 * scale) as i32, &tag, color, app.font_small);
        }
        app.hits.push((cell, Hit::Day(day.clone())));
    }
    let rows = (cells.len() as i32 + 6) / 7;
    let remind_y = grid_top + (22.0 * scale) as i32 + rows * cell_h + 6;
    text(hdc, 6, remind_y + 4, &format!("{} 提醒", app.selected.iso()), theme.text_dim, app.font_small);
    let remind_field = RECT {
        left: (108.0 * scale) as i32,
        top: remind_y,
        right: rc.right - (68.0 * scale) as i32,
        bottom: remind_y + (28.0 * scale) as i32,
    };
    fill_round(hdc, remind_field, theme.panel, (10.0 * scale) as i32);
    let remind_text = edit_text(app.edit_remind);
    if remind_text.is_empty() {
        text(hdc, remind_field.left + 8, remind_field.top + 5, "提醒内容", theme.text_dim, app.font);
    } else {
        text(hdc, remind_field.left + 8, remind_field.top + 5, &remind_text, theme.text, app.font);
    }
    app.hits.push((remind_field, Hit::FocusRemind));
    let add = RECT { left: rc.right - (60.0 * scale) as i32, top: remind_y, right: rc.right - 8, bottom: remind_y + (28.0 * scale) as i32 };
    button(app, hdc, add, "记下", theme.tab_on, theme.cyan, Hit::AddRemind);
    let export_y = remind_y + (36.0 * scale) as i32;
    let (from, to) = ordered_range(&app.range_from, &app.range_to);
    let range_text = if app.range_pick {
        format!("已选开始 {}，再点结束日期", from.iso())
    } else {
        format!("{} 至 {}", from.iso(), to.iso())
    };
    text(hdc, 6, export_y + 5, &range_text, theme.text_dim, app.font_small);
    let export = RECT { left: rc.right - (84.0 * scale) as i32, top: export_y, right: rc.right - 8, bottom: export_y + (28.0 * scale) as i32 };
    button(app, hdc, export, "导出日报", theme.tab_on, theme.cyan, Hit::ExportReport);
    let detail_top = export_y + (36.0 * scale) as i32;
    fill_round(hdc, RECT { left: 6, top: detail_top, right: rc.right - 6, bottom: rc.bottom - 6 }, theme.panel, (12.0 * scale) as i32);
    let marks = app.cal.marks(&app.selected);
    let mut lines = Vec::new();
    if !marks.holiday_name.is_empty() && marks.tag == "休" {
        lines.push(format!("放假：{}", marks.holiday_name));
    }
    if marks.tag == "班" {
        lines.push(format!("调休上班：{}", if marks.holiday_name.is_empty() { "周末上班" } else { &marks.holiday_name }));
    }
    if !marks.festival.is_empty() {
        lines.push(format!("节日：{}", marks.festival));
    }
    lines.push("当天记录".into());
    let events = day_events(app, &app.selected.iso());
    if events.is_empty() {
        lines.push("当天没有完成、终止、失败、暂停、共享或进度变化。".into());
    } else {
        lines.extend(events);
    }
    lines.push(String::new());
    lines.push("待办与提醒".into());
    let day_todos: Vec<_> = app.todos.iter().filter(|t| t.due == app.selected.iso() && !t.gone).cloned().collect();
    if day_todos.is_empty() {
        lines.push("当天没有待办。双击日期可添加提醒。".into());
    }
    for todo in day_todos {
        let extra = if week_reminder(&todo) { "  超7天" } else { "" };
        lines.push(format!("· [{}] {}  {}{}", status_label(&todo.status), todo.text, open_age(&todo), extra));
    }
    for (i, line) in lines.iter().enumerate() {
        text(hdc, 14, detail_top + 8 + i as i32 * (18.0 * scale) as i32, line, theme.text, app.font_small);
    }
}

fn paint_settings(app: &mut App, hdc: HDC, rc: RECT, body_top: i32, scale: f32) {
    let theme = app.theme;
    text(hdc, 12, body_top, "样式", theme.text, app.font_bold);
    let mut x = 10;
    let y = body_top + (28.0 * scale) as i32;
    for item in THEMES {
        let tw = text_width(hdc, item.name, app.font_small) + 16;
        let cell = RECT { left: x, top: y, right: x + tw, bottom: y + (28.0 * scale) as i32 };
        let on = item.name == theme.name;
        button(app, hdc, cell, item.name, if on { item.tab_on } else { item.panel }, if on { item.cyan } else { item.text }, Hit::Style(item.name.to_string()));
        x += tw + 4;
    }
    text(hdc, 12, y + (36.0 * scale) as i32, "三种样式都是液态玻璃，浅色用深字，深色用浅字。", theme.text_dim, app.font_small);
    text(hdc, 12, y + (64.0 * scale) as i32, "透明度", theme.text, app.font_bold);
    let track = RECT { left: 12, top: y + (92.0 * scale) as i32, right: rc.right - 12, bottom: y + (104.0 * scale) as i32 };
    fill_round(hdc, track, theme.line, 6);
    let ratio = ((app.alpha - 0.55) / 0.45).clamp(0.0, 1.0);
    let knob_x = track.left + ((track.right - track.left) as f64 * ratio) as i32;
    fill_round(hdc, RECT { left: knob_x - 8, top: track.top - 6, right: knob_x + 8, bottom: track.bottom + 6 }, theme.cyan, 8);
    app.slider = track;
    app.hits.push((RECT { left: track.left, top: track.top - 8, right: track.right, bottom: track.bottom + 8 }, Hit::AlphaTrack));
    text(hdc, 12, y + (112.0 * scale) as i32, &format!("当前 {}%", (app.alpha * 100.0).round() as i32), theme.text_dim, app.font_small);
    text(hdc, 12, y + (144.0 * scale) as i32, "休息", theme.text, app.font_bold);
    let row_top = y + (172.0 * scale) as i32;
    let row_bot = y + (200.0 * scale) as i32;
    let minus = RECT { left: 12, top: row_top, right: 12 + (36.0 * scale) as i32, bottom: row_bot };
    button(app, hdc, minus, "－", theme.panel, theme.text, Hit::RestMinus);
    let edit_x = (56.0 * scale) as i32;
    let edit_w = (48.0 * scale) as i32;
    let rest_box = RECT { left: edit_x, top: row_top, right: edit_x + edit_w, bottom: row_bot };
    app.hits.push((rest_box, Hit::FocusRest));
    fill_round(hdc, rest_box, theme.panel, (8.0 * scale) as i32);
    let rest_label = app.rest_minutes.to_string();
    let rest_tw = text_width(hdc, &rest_label, app.font);
    let rest_tx = rest_box.left + ((rest_box.right - rest_box.left) - rest_tw) / 2;
    let rest_ty = rest_box.top + ((rest_box.bottom - rest_box.top) - (16.0 * scale) as i32) / 2;
    text(hdc, rest_tx, rest_ty.max(rest_box.top), &rest_label, theme.text, app.font);
    text(hdc, edit_x + edit_w + (8.0 * scale) as i32, row_top + (4.0 * scale) as i32, "分钟", theme.cyan, app.font);
    let plus_left = edit_x + edit_w + (44.0 * scale) as i32;
    let plus = RECT { left: plus_left, top: row_top, right: plus_left + (36.0 * scale) as i32, bottom: row_bot };
    button(app, hdc, plus, "＋", theme.panel, theme.text, Hit::RestPlus);
    text(hdc, 12, y + (212.0 * scale) as i32, "可输入 1 到 60。到点后会一直提示，点一下窗口结束。默认 10 分钟。", theme.text_dim, app.font_small);
    text(hdc, 12, y + (248.0 * scale) as i32, "开机自启动", theme.text, app.font_bold);
    let off = RECT { left: 12, top: y + (276.0 * scale) as i32, right: 12 + (52.0 * scale) as i32, bottom: y + (304.0 * scale) as i32 };
    let on = RECT { left: off.right + (8.0 * scale) as i32, top: off.top, right: off.right + (8.0 * scale) as i32 + (52.0 * scale) as i32, bottom: off.bottom };
    button(app, hdc, off, "关", if app.autostart { theme.panel } else { theme.tab_on }, if app.autostart { theme.text } else { theme.cyan }, Hit::Autostart(false));
    button(app, hdc, on, "开", if app.autostart { theme.tab_on } else { theme.panel }, if app.autostart { theme.cyan } else { theme.text }, Hit::Autostart(true));
    text(
        hdc,
        12,
        y + (314.0 * scale) as i32,
        if app.autostart { "默认打开。登录 Windows 后会自动启动。" } else { "已关闭。打开后，登录 Windows 时自动启动。" },
        theme.text_dim,
        app.font_small,
    );
    text(hdc, 12, y + (338.0 * scale) as i32, "待办和项目页 60 秒没点击会自动收起。设置会保存。", theme.text_dim, app.font_small);
    let credit = format!("Design by kunka  {APP_VERSION}");
    let credit_w = text_width(hdc, &credit, app.font_small);
    let credit_x = ((rc.right - credit_w) / 2).max(12);
    text(hdc, credit_x, y + (368.0 * scale) as i32, &credit, theme.text_dim, app.font_small);
}

fn hit_at(app: &App, x: i32, y: i32) -> Option<Hit> {
    for (rc, hit) in app.hits.iter().rev() {
        if x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom {
            return Some(hit.clone());
        }
    }
    None
}

fn set_alpha_from_x(app: &mut App, x: i32) {
    let width = (app.slider.right - app.slider.left).max(1) as f64;
    let ratio = ((x - app.slider.left) as f64 / width).clamp(0.0, 1.0);
    app.alpha = (0.55 + ratio * 0.45).clamp(0.55, 1.0);
    apply_shape(app);
    save_state(app);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn handle_hit(app: &mut App, hit: Hit, double: bool) {
    match hit {
        Hit::Collapse => {
            app.collapsed = !app.collapsed;
            apply_collapse(app);
            save_state(app);
            touch(app);
        }
        Hit::Tab(tab) => {
            app.tab = tab;
            app.scroll = 0;
            if tab == Tab::Settings {
                sync_rest_edit(app);
            }
            if tab == Tab::Lan {
                set_edit(app.edit_lan, &app.lan_name);
                refresh_lan(app);
            }
            if tab == Tab::Share {
                set_edit(app.edit_share, &app.share_text.replace('\n', "\r\n"));
                refresh_lan(app);
            }
            fit_window(app);
            place_edits(app);
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::AddTodo => {
            let value = edit_text(app.edit_todo);
            add_todo(app, &value, None);
            set_edit(app.edit_todo, "");
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::TodoRow(id) => {
            if !app.expanded.insert(id.clone()) {
                app.expanded.remove(&id);
            }
            fit_window(app);
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::TodoStatus(id, status) => set_todo_status(app, &id, &status),
        Hit::TodoProgress(id, progress) => set_todo_progress(app, &id, progress),
        Hit::TodoDelete(id) => {
            if confirm(app, "删除待办", "确定删除这条待办？") {
                let now = now_stamp();
                if let Some(todo) = app.todos.iter_mut().find(|t| t.id == id) {
                    if todo.shared || !todo.share_from.is_empty() {
                        todo.gone = true;
                        todo.updated = now;
                    }
                }
                let shared = app.todos.iter().any(|t| t.id == id && (t.shared || !t.share_from.is_empty() || t.gone));
                app.todos.retain(|t| t.id != id || t.gone);
                save_todos(app);
                if shared {
                    sync_shared_todos(app, false);
                }
                fit_window(app);
                unsafe { InvalidateRect(app.hwnd, null(), 1); }
            }
        }
        Hit::TodoShare(id) => share_todo(app, &id),
        Hit::TodoUnshare(id) => close_share(app, &id),
        Hit::RefreshWatch => {
            load_watches_only(app);
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::BrowseWatch => {
            if let Some(path) = browse_folder(app) {
                set_edit(app.edit_watch, &path);
                unsafe { SetFocus(app.edit_watch); }
                place_edits(app);
            }
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::AddWatch => {
            let value = edit_text(app.edit_watch);
            add_watch(app, &value);
            set_edit(app.edit_watch, "");
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::OpenWatch(path) => {
            if Path::new(&path).exists() {
                unsafe {
                    ShellExecuteW(app.hwnd, wide("open").as_ptr(), wide(&path).as_ptr(), null(), null(), SW_SHOWNORMAL);
                }
                if let Some(item) = app.watched.iter().find(|w| w.path == path) {
                    app.watch_seen.insert(item.id.clone(), folder_stamp(&path));
                }
                unsafe { InvalidateRect(app.hwnd, null(), 1); }
            }
        }
        Hit::NoteWatch(id, name) => {
            let current = app.notes.get(&id).cloned().unwrap_or_default();
            if let Some(text) = prompt(app, "项目备注", &current.0) {
                let status = prompt(app, "项目状态", &current.1).unwrap_or(current.1);
                app.notes.insert(id, (text.trim().to_string(), status.trim().to_string()));
                save_notes(app);
                unsafe { InvalidateRect(app.hwnd, null(), 1); }
            }
            let _ = name;
        }
        Hit::EditWatch(id) => {
            if let Some(item) = app.watched.iter().find(|w| w.id == id).cloned() {
                if let Some(name) = prompt(app, "编辑名称", &item.name) {
                    if let Some(path) = prompt(app, "编辑路径", &item.path) {
                        let path = path.trim().trim_matches('"').to_string();
                        if !Path::new(&path).is_dir() {
                            message(app, "无法保存", &format!("路径不存在或不是文件夹：\n{}", path));
                        } else if let Some(slot) = app.watched.iter_mut().find(|w| w.id == id) {
                            slot.name = if name.trim().is_empty() {
                                Path::new(&path).file_name().and_then(|s| s.to_str()).unwrap_or(&path).to_string()
                            } else {
                                name.trim().to_string()
                            };
                            slot.path = path;
                            save_watched(app);
                        }
                    }
                }
            }
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::RemoveWatch(id) => {
            if confirm(app, "移除项目", "确定不再关注这个文件夹？") {
                app.watched.retain(|w| w.id != id);
                app.watch_seen.remove(&id);
                save_watched(app);
                fit_window(app);
                unsafe { InvalidateRect(app.hwnd, null(), 1); }
            }
        }
        Hit::PrevMonth => shift_month(app, -1),
        Hit::NextMonth => shift_month(app, 1),
        Hit::Day(day) => {
            app.selected = day.clone();
            if app.range_pick {
                app.range_to = day.clone();
                app.range_pick = false;
            } else {
                app.range_from = day.clone();
                app.range_to = day.clone();
                app.range_pick = true;
            }
            if double {
                app.tab = Tab::Calendar;
                place_edits(app);
                unsafe { SetFocus(app.edit_remind); }
            } else if day.m != app.cal_month || day.y != app.cal_year {
                app.cal_year = day.y;
                app.cal_month = day.m;
            }
            fit_window(app);
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::ExportReport => export_report(app),
        Hit::AddRemind => {
            let value = edit_text(app.edit_remind);
            add_todo(app, &value, Some(app.selected.iso()));
            set_edit(app.edit_remind, "");
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::Style(name) => set_theme(app, &name),
        Hit::RestMinus => bump_rest(app, -1),
        Hit::RestPlus => bump_rest(app, 1),
        Hit::Autostart(on) => set_autostart(app, on),
        Hit::FocusTodo => unsafe {
            SetFocus(app.edit_todo);
            place_edits(app);
        },
        Hit::FocusWatch => unsafe {
            SetFocus(app.edit_watch);
            place_edits(app);
        },
        Hit::FocusRemind => unsafe {
            SetFocus(app.edit_remind);
            place_edits(app);
        },
        Hit::FocusRest => unsafe {
            SetFocus(app.edit_rest);
            place_edits(app);
        },
        Hit::FocusLan => unsafe {
            SetFocus(app.edit_lan);
            place_edits(app);
        },
        Hit::SaveLanName => save_lan_name(app),
        Hit::FocusShare => unsafe {
            let current = clip_share_text(&edit_text(app.edit_share));
            if current.is_empty() && !app.share_text.is_empty() {
                set_edit(app.edit_share, &app.share_text.replace('\n', "\r\n"));
            }
            SetFocus(app.edit_share);
            place_edits(app);
        },
        Hit::SaveShare => commit_share_edit(app),
        Hit::CopyShare(id) => copy_share(app, &id),
        Hit::PasteShare => paste_share(app),
        Hit::LanPeer(id) => {
            app.lan_selected = id.clone();
            if double {
                let online = app.lan_peers.iter().any(|peer| peer.id == id && peer.online);
                if online {
                    open_send_dialog(app, &id);
                } else if let Some(lan) = app.lan.as_ref() {
                    lan.set_status("对方已离线，请重新选择。".into());
                    refresh_lan(app);
                }
            }
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
        Hit::SendLan => send_lan_file(app, None),
        Hit::OpenInbox => open_inbox(app),
        Hit::AlphaTrack => {}
    }
    touch(app);
}

fn load_watches_only(app: &mut App) {
    let watches = read_json(&data_dir(&app.root).join("watched_projects.json"), Json::Arr(vec![]));
    let mut next = Vec::new();
    if let Some(items) = watches.as_arr() {
        for item in items {
            let path = item.str_or("path", "");
            if path.is_empty() { continue; }
            next.push(Watch {
                id: item.str_or("id", &new_id()),
                name: item.str_or("name", &path),
                path,
            });
        }
    }
    app.watched = next;
}

fn shift_month(app: &mut App, delta: i32) {
    let mut month = app.cal_month as i32 + delta;
    let mut year = app.cal_year;
    if month < 1 { month = 12; year -= 1; }
    if month > 12 { month = 1; year += 1; }
    app.cal_year = year;
    app.cal_month = month as u32;
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "桌面条";

fn exe_command() -> String {
    let exe = std::env::current_exe().unwrap_or_else(|_| exe_dir().join("desktop-bar.exe"));
    format!("\"{}\"", exe.display())
}

fn registry_autostart() -> bool {
    unsafe {
        let mut key: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_QUERY_VALUE, &mut key) != 0 {
            return false;
        }
        let mut kind = 0u32;
        let mut size = 0u32;
        let status = RegQueryValueExW(key, wide(RUN_VALUE).as_ptr(), null(), &mut kind, null_mut(), &mut size);
        RegCloseKey(key);
        status == 0 && kind == REG_SZ && size > 2
    }
}

fn write_autostart(on: bool) -> bool {
    unsafe {
        let mut key: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN_KEY).as_ptr(), 0, KEY_SET_VALUE | KEY_QUERY_VALUE, &mut key) != 0 {
            return false;
        }
        let ok = if on {
            let value = wide(&exe_command());
            let bytes = (value.len() * 2) as u32;
            RegSetValueExW(key, wide(RUN_VALUE).as_ptr(), 0, REG_SZ, value.as_ptr() as *const u8, bytes) == 0
        } else {
            let status = RegDeleteValueW(key, wide(RUN_VALUE).as_ptr());
            status == 0 || status == 2
        };
        RegCloseKey(key);
        ok
    }
}

fn set_autostart(app: &mut App, on: bool) {
    if write_autostart(on) {
        app.autostart = on;
        save_state(app);
    } else {
        message(app, "开机自启动", "无法写入当前用户的启动项。");
        app.autostart = registry_autostart();
    }
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn clamp_rest(value: i32) -> i32 {
    value.clamp(1, 60)
}

fn sync_rest_edit(app: &App) {
    set_edit(app.edit_rest, &app.rest_minutes.to_string());
}

fn apply_rest_edit(app: &mut App) {
    let raw = edit_text(app.edit_rest);
    let parsed = raw.trim().parse::<i32>().unwrap_or(app.rest_minutes);
    app.rest_minutes = clamp_rest(parsed);
    app.rest_due = now_secs() + app.rest_minutes as u64 * 60;
    sync_rest_edit(app);
    save_state(app);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn bump_rest(app: &mut App, delta: i32) {
    app.rest_minutes = clamp_rest(app.rest_minutes + delta);
    app.rest_due = now_secs() + app.rest_minutes as u64 * 60;
    sync_rest_edit(app);
    save_state(app);
    unsafe { InvalidateRect(app.hwnd, null(), 1); }
}

fn start_glow(app: &mut App) {
    if app.glowing { return; }
    app.glowing = true;
    app.glow_step = 0;
    unsafe {
        ShowWindow(app.hwnd, SW_SHOW);
        SetTimer(app.hwnd, TIMER_GLOW, 160, None);
        InvalidateRect(app.hwnd, null(), 1);
    }
}

fn dismiss_glow(app: &mut App) {
    if app.glowing {
        stop_glow(app);
    }
}

fn stop_glow(app: &mut App) {
    app.glowing = false;
    app.rest_due = now_secs() + app.rest_minutes as u64 * 60;
    unsafe {
        KillTimer(app.hwnd, TIMER_GLOW);
        InvalidateRect(app.hwnd, null(), 1);
    }
}

fn run_cmd(app: &mut App, cmd: &str) {
    if let Some(rest) = cmd.strip_prefix("tab:") {
        if let Some(tab) = Tab::parse(rest) {
            app.collapsed = false;
            apply_collapse(app);
            handle_hit(app, Hit::Tab(tab), false);
        }
    } else if cmd == "collapse" {
        app.collapsed = true;
        apply_collapse(app);
        save_state(app);
    } else if cmd == "expand" {
        app.collapsed = false;
        apply_collapse(app);
        save_state(app);
        arm_idle(app);
    } else if cmd == "rest_now" {
        start_glow(app);
    } else if let Some(style) = cmd.strip_prefix("style:") {
        set_theme(app, style);
    } else if let Some(rest) = cmd.strip_prefix("todo_expand:") {
        for todo in &app.todos {
            if todo.id == rest || todo.text == rest {
                app.expanded.insert(todo.id.clone());
            }
        }
        unsafe { InvalidateRect(app.hwnd, null(), 1); }
    } else if let Some(rest) = cmd.strip_prefix("todo_share:") {
        let id = app.todos.iter().find(|todo| todo.id == rest || todo.text == rest).map(|todo| todo.id.clone());
        if let Some(id) = id {
            app.collapsed = false;
            apply_collapse(app);
            app.expanded.insert(id.clone());
            share_todo(app, &id);
        }
    } else if let Some(rest) = cmd.strip_prefix("todo_status:") {
        let mut parts = rest.splitn(2, ':');
        if let (Some(status), Some(target)) = (parts.next(), parts.next()) {
            let id = app.todos.iter().find(|t| t.id == target || t.text == target).map(|t| t.id.clone());
            if let Some(id) = id { set_todo_status(app, &id, status); }
        }
    } else if cmd == "show" {
        unsafe { ShowWindow(app.hwnd, SW_SHOW); }
    } else if cmd == "refresh" {
        unsafe { InvalidateRect(app.hwnd, null(), 1); }
    } else if let Some(name) = cmd.strip_prefix("lan_name:") {
        set_edit(app.edit_lan, name);
        save_lan_name(app);
    } else if let Some(rest) = cmd.strip_prefix("lan_send:") {
        if let Some((peer, path)) = rest.split_once('|') {
            app.lan_selected = peer.to_string();
            send_lan_file(app, Some(PathBuf::from(path)));
        }
    } else if cmd == "lan_refresh" {
        refresh_lan(app);
        unsafe { InvalidateRect(app.hwnd, null(), 1); }
    } else if let Some(rest) = cmd.strip_prefix("lan_dialog:") {
        refresh_lan(app);
        let id = app
            .lan_peers
            .iter()
            .find(|peer| peer.online && (peer.id == rest || peer.name == rest))
            .map(|peer| peer.id.clone());
        if let Some(id) = id {
            open_send_dialog(app, &id);
        }
    }
    write_status(app, &format!("cmd:{}", cmd));
}

fn write_status(app: &App, reason: &str) {
    let (x, y, w, h) = window_pos(app.hwnd);
    let todos = app.todos.iter().map(|t| json::obj(vec![
        ("age", Json::Str(open_age(t))),
        ("closed", Json::Str(t.closed.clone())),
        ("created", Json::Str(t.created.clone())),
        ("due", Json::Str(t.due.clone())),
        ("id", Json::Str(t.id.clone())),
        ("status", Json::Str(t.status.clone())),
    ])).collect();
    let marks = app.cal.marks(&today());
    let value = json::obj(vec![
        ("alpha", Json::Num(app.alpha)),
        ("collapsed", Json::Bool(app.collapsed)),
        ("geometry", Json::Str(format!("{}x{}+{}+{}", w, h, x, y))),
        ("reason", Json::Str(reason.to_string())),
        ("autostart", Json::Bool(app.autostart)),
        ("rest_minutes", Json::Num(app.rest_minutes as f64)),
        ("style", Json::Str(app.theme.name.to_string())),
        ("tab", Json::Str(app.tab.name().to_string())),
        ("theme", Json::Str(app.theme.name.to_string())),
        ("time", Json::Str(now_stamp())),
        ("today_lunar", Json::Str(marks.lunar_full)),
        ("todo_count", Json::Num(app.todos.len() as f64)),
        ("todos", Json::Arr(todos)),
        ("visible", Json::Bool(unsafe { IsWindowVisible(app.hwnd) != 0 })),
    ]);
    let _ = write_json(&data_dir(&app.root).join("last_status.json"), &value);
}

fn local_app_data() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let path = PathBuf::from(local);
        if !path.as_os_str().is_empty() {
            return path;
        }
    }
    user_dir().join("AppData").join("Local")
}

fn user_dir() -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let path = PathBuf::from(profile);
        if !path.as_os_str().is_empty() {
            return path;
        }
    }
    if let (Some(drive), Some(path)) = (std::env::var_os("HOMEDRIVE"), std::env::var_os("HOMEPATH")) {
        let mut root = PathBuf::from(drive);
        root.push(path);
        if !root.as_os_str().is_empty() {
            return root;
        }
    }
    local_app_data_fallback_user()
}

fn local_app_data_fallback_user() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .and_then(|path| path.parent().and_then(|appdata| appdata.parent()).map(|user| user.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn cmd_path() -> PathBuf {
    let dir = local_app_data().join("desktop-bar");
    let _ = fs::create_dir_all(&dir);
    dir.join("ui_cmd.txt")
}

fn poll_cmd(app: &mut App) {
    let path = cmd_path();
    if let Ok(text) = fs::read_to_string(&path) {
        let _ = fs::remove_file(&path);
        let cmd = text.trim_start_matches('\u{feff}').trim();
        if !cmd.is_empty() {
            run_cmd(app, cmd);
        }
    }
}

unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_MOUSEWHEEL && !APP.is_null() {
        return SendMessageW(app().hwnd, msg, wparam, lparam);
    }
    if msg == WM_SETFOCUS {
        EDIT_FOCUSED = true;
    } else if msg == WM_KILLFOCUS {
        EDIT_FOCUSED = false;
        if !APP.is_null() {
            let app = app();
            if hwnd == app.edit_share {
                commit_share_edit(app);
            }
            place_edits(app);
            unsafe { InvalidateRect(app.hwnd, null(), 1); }
        }
    }
    if !APP.is_null() && (msg == WM_KEYDOWN || msg == WM_CHAR || msg == WM_SETFOCUS) {
        touch(app());
    }
    if msg == WM_KEYDOWN && wparam as u16 == VK_RETURN && !APP.is_null() {
        let app = app();
        if hwnd == app.edit_todo {
            handle_hit(app, Hit::AddTodo, false);
        } else if hwnd == app.edit_remind {
            handle_hit(app, Hit::AddRemind, false);
        } else if hwnd == app.edit_watch {
            handle_hit(app, Hit::AddWatch, false);
        } else if hwnd == app.edit_rest {
            apply_rest_edit(app);
        } else if hwnd == app.edit_lan {
            handle_hit(app, Hit::SaveLanName, false);
        } else if hwnd == app.edit_share || app.edit_share_peers.iter().any(|edit| *edit == hwnd) {
            return CallWindowProcW(std::mem::transmute(EDIT_PROC), hwnd, msg, wparam, lparam);
        }
        return 0;
    }
    CallWindowProcW(std::mem::transmute(EDIT_PROC), hwnd, msg, wparam, lparam)
}

fn subclass_edit(hwnd: HWND) {
    unsafe {
        let prev = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, edit_proc as *const () as isize);
        if EDIT_PROC == 0 {
            EDIT_PROC = prev;
        }
    }
}

fn app_icon() -> HICON {
    unsafe {
        let instance = GetModuleHandleW(null());
        let icon = LoadIconW(instance, 1usize as *const u16);
        if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        }
    }
}

fn add_tray(app: &mut App) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = app.hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = TRAY_MSG;
        nid.hIcon = app_icon();
        let tip = wide("桌面条");
        for (i, c) in tip.iter().take(127).enumerate() {
            nid.szTip[i] = *c;
        }
        Shell_NotifyIconW(NIM_ADD, &nid);
        app.tray_added = true;
    }
}

fn remove_tray(app: &App) {
    if !app.tray_added { return; }
    unsafe {
        let mut nid: NOTIFYICONDATAW = zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = app.hwnd;
        nid.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn tray_menu(app: &App) {
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, 1, wide("显示").as_ptr());
        AppendMenuW(menu, MF_STRING, 3, wide("退出").as_ptr());
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        SetForegroundWindow(app.hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, app.hwnd, null());
        DestroyMenu(menu);
        match cmd {
            1 => { ShowWindow(app.hwnd, SW_SHOW); SetWindowPos(app.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE); }
            3 => { PostMessageW(app.hwnd, WM_CLOSE, 0, 0); }
            _ => {}
        }
    }
}

static mut OFFER_TX: Option<Sender<Option<PathBuf>>> = None;
static mut OFFER: Option<lan::Incoming> = None;
static mut OFFER_DIR: Option<PathBuf> = None;
static mut OFFER_HWND: HWND = null_mut();
static mut OFFER_DEADLINE: Option<Instant> = None;
static mut OFFER_PICKING: bool = false;
static mut SEND_HWND: HWND = null_mut();
static mut SEND_PEER: Option<String> = None;
static mut SEND_NAME: Option<String> = None;

fn ask_incoming(offer: lan::Incoming) -> Option<PathBuf> {
    unsafe {
        if OFFER_TX.is_some() {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        OFFER_DIR = Some(offer.inbox.clone());
        OFFER = Some(offer);
        OFFER_TX = Some(tx);
        OFFER_DEADLINE = Some(Instant::now() + std::time::Duration::from_secs(60));
        if APP.is_null() {
            OFFER_TX = None;
            OFFER = None;
            return None;
        }
        PostMessageW(app().hwnd, LAN_OFFER_MSG, 0, 0);
        loop {
            match rx.recv_timeout(std::time::Duration::from_millis(400)) {
                Ok(choice) => break choice,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if OFFER_PICKING {
                        continue;
                    }
                    let expired = OFFER_DEADLINE.map(|end| Instant::now() >= end).unwrap_or(false);
                    if expired {
                        if !OFFER_HWND.is_null() {
                            PostMessageW(OFFER_HWND, LAN_OFFER_CLOSE, 0, 0);
                        } else {
                            PostMessageW(app().hwnd, LAN_OFFER_CLOSE, 0, 0);
                        }
                        break rx.recv_timeout(std::time::Duration::from_secs(2)).unwrap_or(None);
                    }
                }
                Err(_) => break None,
            }
        }
    }
}

fn finish_offer(choice: Option<PathBuf>) {
    unsafe {
        if let Some(tx) = OFFER_TX.take() {
            let _ = tx.send(choice);
        }
        OFFER = None;
        OFFER_DEADLINE = None;
        OFFER_PICKING = false;
        if !OFFER_HWND.is_null() {
            let hwnd = OFFER_HWND;
            OFFER_HWND = null_mut();
            DestroyWindow(hwnd);
        }
    }
}

fn show_offer_dialog(app: &mut App) {
    unsafe {
        if OFFER.is_none() {
            return;
        }
        if !OFFER_HWND.is_null() {
            SetForegroundWindow(OFFER_HWND);
            return;
        }
        let class = wide("DesktopBarLanOffer");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.lpfnWndProc = Some(offer_proc);
        wc.hInstance = instance;
        wc.hIcon = app_icon();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = class.as_ptr();
        wc.hbrBackground = 6 as HBRUSH;
        RegisterClassW(&wc);
        let (x, y, _, _) = window_pos(app.hwnd);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("收到文件").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            (x - 460).max(20),
            y.max(20),
            440,
            280,
            app.hwnd,
            null_mut(),
            instance,
            null(),
        );
        OFFER_HWND = hwnd;
        SetTimer(hwnd, 1, 500, None);
        InvalidateRect(hwnd, null(), 1);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
    }
}

fn open_send_dialog(app: &mut App, peer_id: &str) {
    let Some(peer) = app.lan_peers.iter().find(|peer| peer.id == peer_id && peer.online) else { return };
    unsafe {
        SEND_PEER = Some(peer.id.clone());
        SEND_NAME = Some(peer.name.clone());
        if !SEND_HWND.is_null() {
            SetWindowTextW(SEND_HWND, wide(&format!("发给 {}", peer.name)).as_ptr());
            SetForegroundWindow(SEND_HWND);
            InvalidateRect(SEND_HWND, null(), 1);
            return;
        }
        let class = wide("DesktopBarLanSend");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = zeroed();
        wc.style = CS_DBLCLKS;
        wc.lpfnWndProc = Some(send_proc);
        wc.hInstance = instance;
        wc.hIcon = app_icon();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = class.as_ptr();
        wc.hbrBackground = 6 as HBRUSH;
        RegisterClassW(&wc);
        let (x, y, _, _) = window_pos(app.hwnd);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_ACCEPTFILES,
            class.as_ptr(),
            wide(&format!("发给 {}", peer.name)).as_ptr(),
            WS_POPUP | WS_VISIBLE,
            (x - 460).max(20),
            (y + 40).max(20),
            440,
            280,
            app.hwnd,
            null_mut(),
            instance,
            null(),
        );
        SEND_HWND = hwnd;
        DragAcceptFiles(hwnd, 1);
        SetTimer(hwnd, 1, 400, None);
        InvalidateRect(hwnd, null(), 1);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
    }
}

fn dropped_paths(drop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let count = DragQueryFileW(drop, 0xFFFFFFFF, null_mut(), 0);
        let mut paths = Vec::new();
        for index in 0..count {
            let len = DragQueryFileW(drop, index, null_mut(), 0) as usize;
            let mut buf = vec![0u16; len + 1];
            DragQueryFileW(drop, index, buf.as_mut_ptr(), buf.len() as u32);
            let text = String::from_utf16_lossy(&buf[..len]);
            if !text.is_empty() {
                paths.push(PathBuf::from(text));
            }
        }
        DragFinish(drop);
        paths
    }
}

fn send_dropped(paths: Vec<PathBuf>) {
    unsafe {
        let Some(peer) = SEND_PEER.clone() else { return };
        if APP.is_null() {
            return;
        }
        let app = app();
        if let Some(lan) = app.lan.as_ref() {
            lan.send_paths(&peer, paths);
        }
        refresh_lan(app);
        if !SEND_HWND.is_null() {
            InvalidateRect(SEND_HWND, null(), 1);
        }
        InvalidateRect(app.hwnd, null(), 1);
    }
}

fn paint_dialog_text(hdc: HDC, x: i32, y: i32, text_value: &str) {
    text(hdc, x, y, text_value, popup_theme().text, popup_font(false));
}

fn dialog_button(hdc: HDC, rc: RECT, label: &str) {
    paint_popup_button(hdc, rc, label);
}

fn hit_rect(rc: RECT, x: i32, y: i32) -> bool {
    x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom
}

fn offer_buttons() -> (RECT, RECT, RECT) {
    (
        RECT { left: 16, top: 228, right: 130, bottom: 260 },
        RECT { left: 220, top: 228, right: 310, bottom: 260 },
        RECT { left: 322, top: 228, right: 412, bottom: 260 },
    )
}

fn send_buttons() -> (RECT, RECT, RECT) {
    (
        RECT { left: 16, top: 228, right: 130, bottom: 260 },
        RECT { left: 142, top: 228, right: 280, bottom: 260 },
        RECT { left: 322, top: 228, right: 412, bottom: 260 },
    )
}

static mut POPUP_DRAG: Option<(HWND, i32, i32)> = None;

fn popup_drag_start(hwnd: HWND, y: i32) -> bool {
    if y > 40 {
        return false;
    }
    unsafe {
        let (wx, wy, _, _) = window_pos(hwnd);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        POPUP_DRAG = Some((hwnd, pt.x - wx, pt.y - wy));
        SetCapture(hwnd);
    }
    true
}

fn popup_drag_move(hwnd: HWND) {
    unsafe {
        if let Some((drag_hwnd, dx, dy)) = POPUP_DRAG {
            if drag_hwnd == hwnd {
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                SetWindowPos(hwnd, HWND_TOPMOST, pt.x - dx, pt.y - dy, 0, 0, SWP_NOSIZE);
            }
        }
    }
}

fn popup_drag_end() {
    unsafe {
        if POPUP_DRAG.is_some() {
            POPUP_DRAG = None;
            ReleaseCapture();
        }
    }
}

fn browse_save_dir(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut info: BROWSEINFOW = zeroed();
        info.hwndOwner = owner;
        info.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
        let title = wide("选择文件夹");
        info.lpszTitle = title.as_ptr();
        let pidl = SHBrowseForFolderW(&info);
        if pidl.is_null() {
            return None;
        }
        let mut path = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr());
        CoTaskMemFree(pidl as _);
        if ok == 0 {
            return None;
        }
        let len = path.iter().position(|c| *c == 0).unwrap_or(0);
        Some(PathBuf::from(String::from_utf16_lossy(&path[..len])))
    }
}

unsafe extern "system" fn offer_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            let offer = OFFER.clone();
            let dir = OFFER_DIR.clone().unwrap_or_default();
            present_popup_ui(hwnd, false, |hdc, w, h| {
                paint_popup_shell(hdc, w, h, "收到文件");
                if let Some(offer) = offer {
                    let kind = if offer.folder { "文件夹" } else { "文件" };
                    let left = OFFER_DEADLINE.map(|end| end.saturating_duration_since(Instant::now()).as_secs()).unwrap_or(0);
                    paint_dialog_text(hdc, 16, 54, &format!("{} 要发给你一个{}", offer.from, kind));
                    paint_dialog_text(hdc, 16, 82, &ellipsize_plain(&offer.name, 42));
                    paint_dialog_text(hdc, 16, 110, &format!("{}，{} 个项目", human_size(offer.size), offer.files));
                    paint_dialog_text(hdc, 16, 142, "保存到");
                    paint_dialog_text(hdc, 16, 166, &ellipsize_plain(&dir.to_string_lossy(), 46));
                    text(hdc, 16, 196, &format!("请在 {left} 秒内确认，超时将取消。"), popup_theme().text_dim, popup_font(true));
                }
                let (change, accept, reject) = offer_buttons();
                dialog_button(hdc, change, "更改路径");
                dialog_button(hdc, accept, "接收");
                dialog_button(hdc, reject, "拒绝");
            });
            0
        }
        WM_LBUTTONDOWN => {
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            popup_drag_start(hwnd, y);
            0
        }
        WM_MOUSEMOVE => {
            popup_drag_move(hwnd);
            0
        }
        WM_LBUTTONUP => {
            if unsafe { POPUP_DRAG.is_some() } {
                popup_drag_end();
                InvalidateRect(hwnd, null(), 1);
                return 0;
            }
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let (change, accept, reject) = offer_buttons();
            if hit_rect(change, x, y) {
                OFFER_PICKING = true;
                if let Some(path) = browse_save_dir(hwnd) {
                    OFFER_DIR = Some(path);
                }
                OFFER_PICKING = false;
                OFFER_DEADLINE = Some(Instant::now() + std::time::Duration::from_secs(60));
                InvalidateRect(hwnd, null(), 1);
            } else if hit_rect(accept, x, y) {
                let dir = OFFER_DIR.clone();
                finish_offer(dir);
            } else if hit_rect(reject, x, y) {
                finish_offer(None);
            }
            0
        }
        WM_TIMER => {
            if !OFFER_PICKING {
                if let Some(end) = OFFER_DEADLINE {
                    if Instant::now() >= end {
                        finish_offer(None);
                        return 0;
                    }
                }
            }
            InvalidateRect(hwnd, null(), 1);
            0
        }
        LAN_OFFER_CLOSE | WM_CLOSE => {
            finish_offer(None);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn send_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            let name = SEND_NAME.clone().unwrap_or_default();
            let status = if APP.is_null() {
                String::new()
            } else {
                app().lan.as_ref().map(|lan| lan.snapshot().0).unwrap_or_default()
            };
            present_popup_ui(hwnd, false, |hdc, w, h| {
                paint_popup_shell(hdc, w, h, &format!("发给 {name}"));
                paint_dialog_text(hdc, 16, 58, "把文件或文件夹拖进这个窗口。");
                paint_dialog_text(hdc, 16, 88, "对方确认并选择保存位置后才会开始传送。");
                text(hdc, 16, 128, &ellipsize_plain(&status, 46), popup_theme().text_dim, popup_font(true));
                let (file, folder, close) = send_buttons();
                dialog_button(hdc, file, "选择文件");
                dialog_button(hdc, folder, "选择文件夹");
                dialog_button(hdc, close, "关闭");
            });
            0
        }
        WM_DROPFILES => {
            send_dropped(dropped_paths(wparam as HDROP));
            0
        }
        WM_LBUTTONDOWN => {
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            popup_drag_start(hwnd, y);
            0
        }
        WM_MOUSEMOVE => {
            popup_drag_move(hwnd);
            0
        }
        WM_LBUTTONUP => {
            if unsafe { POPUP_DRAG.is_some() } {
                popup_drag_end();
                InvalidateRect(hwnd, null(), 1);
                return 0;
            }
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let (file, folder, close) = send_buttons();
            if hit_rect(file, x, y) {
                if !APP.is_null() {
                    if let Some(path) = pick_file(hwnd) {
                        send_dropped(vec![path]);
                    }
                }
            } else if hit_rect(folder, x, y) {
                if let Some(path) = browse_save_dir(hwnd) {
                    send_dropped(vec![path]);
                }
            } else if hit_rect(close, x, y) {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_TIMER => {
            InvalidateRect(hwnd, null(), 1);
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            if SEND_HWND == hwnd {
                SEND_HWND = null_mut();
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn ellipsize_plain(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        text.to_string()
    } else {
        let kept: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}

fn human_size(n: u64) -> String {
    if n >= 1024 * 1024 * 1024 {
        format!("{:.1} GB", n as f64 / (1024.0 * 1024.0 * 1024.0))
    } else if n >= 1024 * 1024 {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if APP.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = app();
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = zeroed();
            let _hdc = BeginPaint(hwnd, &mut ps);
            EndPaint(hwnd, &ps);
            present_glass(app, false);
            0
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let hdc = wparam as HDC;
            SetTextColor(hdc, rgb(app.theme.text));
            SetBkColor(hdc, rgb(app.theme.panel));
            if EDIT_BRUSH.is_null() || EDIT_BRUSH_COLOR != app.theme.panel {
                if !EDIT_BRUSH.is_null() {
                    DeleteObject(EDIT_BRUSH);
                }
                EDIT_BRUSH = CreateSolidBrush(rgb(app.theme.panel));
                EDIT_BRUSH_COLOR = app.theme.panel;
            }
            EDIT_BRUSH as LRESULT
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            touch(app);
            if let Some(Hit::AlphaTrack) = hit_at(app, x, y) {
                app.alpha_drag = true;
                SetCapture(hwnd);
                set_alpha_from_x(app, x);
                return 0;
            }
            let scale = dpi_scale(hwnd);
            let header_h = if app.collapsed { 10000 } else { (42.0 * scale) as i32 };
            let header_hit = hit_at(app, x, y);
            if y <= header_h && (header_hit.is_none() || matches!(header_hit, Some(Hit::Collapse))) {
                app.drag = true;
                app.drag_moved = false;
                let (wx, wy, _, _) = window_pos(hwnd);
                let mut pt = POINT { x, y };
                ClientToScreen(hwnd, &mut pt);
                app.press = pt;
                app.drag_dx = pt.x - wx;
                app.drag_dy = pt.y - wy;
                SetCapture(hwnd);
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            if app.alpha_drag {
                set_alpha_from_x(app, x);
            } else if app.drag {
                let mut pt: POINT = zeroed();
                GetCursorPos(&mut pt);
                if (pt.x - app.press.x).abs() > 4 || (pt.y - app.press.y).abs() > 4 {
                    app.drag_moved = true;
                }
                SetWindowPos(hwnd, HWND_TOPMOST, pt.x - app.drag_dx, pt.y - app.drag_dy, 0, 0, SWP_NOSIZE);
                place_edits(app);
            }
            touch(app);
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if app.alpha_drag {
                app.alpha_drag = false;
                ReleaseCapture();
                return 0;
            }
            let was_glowing = app.glowing;
            if app.glowing {
                dismiss_glow(app);
            }
            if app.drag {
                app.drag = false;
                ReleaseCapture();
                if app.drag_moved {
                    present_glass(app, true);
                }
                if !app.drag_moved && app.collapsed {
                    app.collapsed = false;
                    apply_collapse(app);
                    save_state(app);
                    arm_idle(app);
                } else if !app.drag_moved && !was_glowing {
                    app.collapsed = true;
                    apply_collapse(app);
                    save_state(app);
                } else if app.drag_moved {
                    save_state(app);
                    apply_shape(app);
                }
                return 0;
            }
            if let Some(hit) = hit_at(app, x, y) {
                handle_hit(app, hit, false);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            if let Some(hit) = hit_at(app, x, y) {
                handle_hit(app, hit, true);
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as i32;
            let limit = list_scroll_limit(app);
            if limit > 0 {
                app.scroll = (app.scroll - delta / 4).clamp(0, limit);
                place_edits(app);
                InvalidateRect(hwnd, null(), 1);
            } else {
                app.scroll = 0;
            }
            touch(app);
            0
        }
        LAN_OFFER_MSG => {
            show_offer_dialog(app);
            0
        }
        LAN_OFFER_CLOSE => {
            finish_offer(None);
            0
        }
        HOLIDAY_MSG => {
            if wparam == 1 {
                app.cal = CalendarData::load(&data_dir(&app.root).join("holidays"));
                InvalidateRect(hwnd, null(), 1);
            }
            0
        }
        WM_TIMER => {
            match wparam {
                TIMER_IDLE => {
                    KillTimer(hwnd, TIMER_IDLE);
                    if !app.collapsed && !app.glowing && app.tab != Tab::Calendar && app.tab != Tab::Settings && app.tab != Tab::Lan && app.tab != Tab::Share {
                        if typing_now(app) {
                            arm_idle(app);
                        } else {
                            app.collapsed = true;
                            apply_collapse(app);
                            save_state(app);
                        }
                    } else if !app.collapsed {
                        arm_idle(app);
                    }
                }
                TIMER_REST => {
                    if !app.glowing && now_secs() >= app.rest_due {
                        start_glow(app);
                    }
                }
                TIMER_GLOW => {
                    if app.glowing {
                        app.glow_step += 1;
                        if app.glow_step >= 19 {
                            stop_glow(app);
                        } else {
                            InvalidateRect(hwnd, null(), 1);
                        }
                    }
                }
                TIMER_CMD => poll_cmd(app),
                TIMER_TICK => {
                    load_watches_only(app);
                    present_glass(app, false);
                    write_status(app, "refreshed");
                }
                TIMER_SHARE => {
                    if apply_share_book(app) {
                        fit_window(app);
                        unsafe { InvalidateRect(app.hwnd, null(), 1); }
                    }
                }
                TIMER_LAN => {
                    if apply_share_book(app) {
                        fit_window(app);
                        unsafe { InvalidateRect(app.hwnd, null(), 1); }
                    }
                    let before = app.lan_generation;
                    let peers = app.lan_peers.len();
                    refresh_lan(app);
                    finish_share_sync(app);
                    let online: HashSet<String> = app.lan_peers.iter().filter(|peer| peer.online).map(|peer| peer.id.clone()).collect();
                    app.share_linked.retain(|id| online.contains(id));
                    let missing = app.lan_peers.iter().any(|peer| peer.online && !app.share_linked.contains(&peer.id) && share_ready(&peer.id));
                    let push = SHARE_PUSH.swap(false, Ordering::SeqCst);
                    if missing && now_secs() >= app.share_due {
                        sync_share_peers(app, false, 1);
                        if push {
                            SHARE_PUSH.store(true, Ordering::SeqCst);
                        }
                        app.share_due = now_secs() + 8;
                    } else if push && now_secs() >= app.share_due {
                        sync_share_peers(app, false, 2);
                        app.share_due = now_secs() + 4;
                    } else if push {
                        SHARE_PUSH.store(true, Ordering::SeqCst);
                    }
                    if app.lan_generation != before || app.lan_peers.len() != peers {
                        if (app.tab == Tab::Lan || app.tab == Tab::Share) && !app.collapsed {
                            fit_window(app);
                        }
                        unsafe { InvalidateRect(app.hwnd, null(), 1); }
                    } else if app.tab == Tab::Lan && !app.collapsed {
                        unsafe { InvalidateRect(app.hwnd, null(), 1); }
                    }
                    maybe_lan_update(app);
                }
                _ => {}
            }
            0
        }
        TRAY_MSG => {
            let event = lparam as u32;
            if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                tray_menu(app);
            } else if event == WM_LBUTTONDBLCLK || event == WM_LBUTTONUP {
                ShowWindow(hwnd, SW_SHOW);
            }
            0
        }
        WM_COMMAND => {
            let code = ((wparam >> 16) & 0xFFFF) as u32;
            let id = (wparam & 0xFFFF) as i32;
            if code == EN_CHANGE || true {
                let _ = id;
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_RETURN {
                if app.tab == Tab::Todo {
                    handle_hit(app, Hit::AddTodo, false);
                } else if app.tab == Tab::Calendar {
                    handle_hit(app, Hit::AddRemind, false);
                } else if app.tab == Tab::Project {
                    handle_hit(app, Hit::AddWatch, false);
                } else if app.tab == Tab::Lan {
                    handle_hit(app, Hit::SaveLanName, false);
                }
            }
            0
        }
        WM_CLOSE => {
            save_state(app);
            remove_tray(app);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_DPICHANGED => {
            let suggested = &*(lparam as *const RECT);
            SetWindowPos(hwnd, null_mut(), suggested.left, suggested.top, suggested.right - suggested.left, suggested.bottom - suggested.top, SWP_NOZORDER);
            apply_shape(app);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn dir_writable(dir: &Path) -> bool {
    let probe = dir.join(".write-test");
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn copy_tree(from: &Path, to: &Path) {
    let Ok(entries) = fs::read_dir(from) else { return };
    let _ = fs::create_dir_all(to);
    for entry in entries.flatten() {
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if src.is_dir() {
            copy_tree(&src, &dst);
        } else if !dst.exists() {
            let _ = fs::copy(&src, &dst);
        }
    }
}

fn legacy_data_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![exe_dir().join("data")];
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("desktop-bar").join("data"));
    }
    dirs
}

fn migrate_legacy_data(data: &Path) {
    if data.join("todos.json").exists() || data.join("watched_projects.json").exists() || data.join("window.json").exists() {
        return;
    }
    for old in legacy_data_dirs() {
        if old == data {
            continue;
        }
        if old.join("todos.json").exists() || old.join("watched_projects.json").exists() || old.join("window.json").exists() {
            copy_tree(&old, data);
            return;
        }
    }
}

fn app_root() -> PathBuf {
    let root = user_dir().join("desktop-bar");
    let data = root.join("data");
    let _ = fs::create_dir_all(data.join("holidays"));
    migrate_legacy_data(&data);
    if !dir_writable(&data) {
        let fallback = local_app_data().join("desktop-bar");
        let _ = fs::create_dir_all(fallback.join("data").join("holidays"));
        migrate_legacy_data(&fallback.join("data"));
        return fallback;
    }
    root
}

fn update_blocked(app: &App) -> bool {
    unsafe {
        if typing_now(app) || PROMPT_OPEN || OFFER_PICKING || !OFFER_HWND.is_null() || !SEND_HWND.is_null() || !SHARE_PICK.is_null() {
            return true;
        }
    }
    app.lan.as_ref().map(|lan| lan.busy()).unwrap_or(true)
}

fn update_sidecar(exe: &Path, suffix: &str) -> PathBuf {
    let name = exe.file_name().and_then(|name| name.to_str()).unwrap_or("desktop-bar.exe");
    exe.with_file_name(format!("{name}.{suffix}"))
}

enum UpdateDone {
    Ready { path: PathBuf, version: String, size: u64, hash: [u8; 32] },
    Fail,
}

static UPDATE_SLOT: Mutex<Option<UpdateDone>> = Mutex::new(None);

fn maybe_lan_update(app: &mut App) {
    take_update_done(app);
    if app.update_fetching {
        return;
    }
    if let Some(staged) = app.update_staged.clone() {
        if update_blocked(app) {
            return;
        }
        if app.update_hold == 0 {
            let slot = app.lan.as_ref().map(|lan| lan.local_id()).unwrap_or_default();
            app.update_hold = now_secs() + 3 + (slot.bytes().fold(0u64, |sum, byte| sum.wrapping_add(byte as u64)) % 18);
            return;
        }
        if now_secs() < app.update_hold {
            return;
        }
        app.update_staged = None;
        app.update_hold = 0;
        apply_lan_update(app, staged);
        return;
    }
    if now_secs() < app.update_next || update_blocked(app) {
        return;
    }
    let Some(lan) = app.lan.clone() else { return };
    let choices = lan.newer_peers(APP_VERSION);
    if choices.is_empty() {
        return;
    }
    if app.update_hold == 0 {
        let slot = lan.local_id();
        app.update_hold = now_secs() + 2 + (slot.bytes().fold(0u64, |sum, byte| sum.wrapping_add(byte as u64)) % 16);
        return;
    }
    if now_secs() < app.update_hold {
        return;
    }
    let pick = (lan.local_id().bytes().fold(0usize, |sum, byte| sum.wrapping_add(byte as usize))) % choices.len();
    let peer = choices[pick].clone();
    let Ok(exe) = std::env::current_exe() else { return };
    let dest = update_sidecar(&exe, "new");
    app.update_fetching = true;
    app.update_hold = 0;
    if let Some(lan_ui) = app.lan.as_ref() {
        lan_ui.set_status(format!("正在从 {} 取更高版本", peer.name));
    }
    let peer_id = peer.id.clone();
    std::thread::spawn(move || {
        let result = lan.fetch_update(&peer_id, &dest);
        if let Ok(mut slot) = UPDATE_SLOT.lock() {
            *slot = Some(match result {
                Ok((version, size, hash)) => UpdateDone::Ready { path: dest, version, size, hash },
                Err(_) => {
                    let _ = fs::remove_file(&dest);
                    UpdateDone::Fail
                }
            });
        }
    });
}

fn take_update_done(app: &mut App) {
    let done = UPDATE_SLOT.lock().ok().and_then(|mut slot| slot.take());
    let Some(done) = done else { return };
    app.update_fetching = false;
    match done {
        UpdateDone::Ready { path, version, size, hash } => {
            app.update_fails = 0;
            app.update_hold = 0;
            app.update_staged = Some((path, version, size, hash));
        }
        UpdateDone::Fail => {
            app.update_fails = app.update_fails.saturating_add(1).min(6);
            let wait = (20u64 << app.update_fails.min(4)).min(300);
            let jitter = app.lan.as_ref().map(|lan| lan.local_id().bytes().fold(0u64, |sum, byte| sum.wrapping_add(byte as u64)) % 17).unwrap_or(3);
            app.update_next = now_secs() + wait + jitter;
            app.update_hold = 0;
            if let Some(lan) = app.lan.as_ref() {
                lan.set_status("没有取到可用的新程序，继续用现在的版本。".into());
            }
        }
    }
}

fn apply_lan_update(app: &mut App, staged: (PathBuf, String, u64, [u8; 32])) {
    let (path, version, size, hash) = staged;
    if !update::strictly_newer(&version, APP_VERSION) || update::verify_exe(&path, size, &hash).is_err() {
        let _ = fs::remove_file(&path);
        app.update_next = now_secs() + 90;
        return;
    }
    if update_blocked(app) {
        app.update_staged = Some((path, version, size, hash));
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        let _ = fs::remove_file(&path);
        return;
    };
    save_state(app);
    let bak = update_sidecar(&exe, "bak");
    let old = update_sidecar(&exe, "old");
    let _ = fs::remove_file(&old);
    if fs::copy(&exe, &bak).is_err() || fs::rename(&exe, &old).is_err() {
        let _ = fs::remove_file(&path);
        app.update_next = now_secs() + 90;
        return;
    }
    if fs::rename(&path, &exe).is_err() {
        let _ = fs::rename(&old, &exe);
        let _ = fs::remove_file(&path);
        app.update_next = now_secs() + 90;
        return;
    }
    let watch = data_dir(&app.root).join("update_watch");
    let ready = data_dir(&app.root).join("update_ready");
    let _ = fs::remove_file(&ready);
    let _ = fs::write(&watch, version.as_bytes());
    unsafe {
        if !INSTANCE_MUTEX.is_null() {
            CloseHandle(INSTANCE_MUTEX);
            INSTANCE_MUTEX = null_mut();
        }
    }
    let child = std::process::Command::new(&exe).current_dir(exe.parent().unwrap_or(Path::new("."))).spawn();
    let Ok(mut child) = child else {
        restore_previous_exe(&exe, &old, &bak);
        hold_instance_mutex();
        let _ = fs::remove_file(&watch);
        app.update_next = now_secs() + 90;
        if let Some(lan) = app.lan.as_ref() {
            lan.set_status("新程序没能启动，已回到原来的版本。".into());
        }
        return;
    };
    let started = Instant::now();
    let mut ok = false;
    while started.elapsed() < std::time::Duration::from_secs(20) {
        if ready.exists() {
            ok = true;
            break;
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if ok {
        sync_local_exe_copies(&exe);
        let _ = fs::remove_file(&watch);
        let _ = fs::remove_file(&ready);
        let _ = fs::remove_file(&old);
        std::process::exit(0);
    }
    let _ = child.kill();
    let _ = child.wait();
    restore_previous_exe(&exe, &old, &bak);
    hold_instance_mutex();
    let _ = fs::remove_file(&watch);
    let _ = fs::remove_file(&ready);
    app.update_next = now_secs() + 90;
    if let Some(lan) = app.lan.as_ref() {
        lan.set_status("新程序没能启动，已回到原来的版本。".into());
    }
}

fn restore_previous_exe(exe: &Path, old: &Path, bak: &Path) {
    let _ = fs::remove_file(exe);
    if old.exists() {
        let _ = fs::rename(old, exe);
    } else if bak.exists() {
        let _ = fs::copy(bak, exe);
    }
}

fn hold_instance_mutex() {
    unsafe {
        INSTANCE_MUTEX = CreateMutexW(null(), 1, wide("Local\\DesktopBarNative").as_ptr());
    }
}

fn sync_local_exe_copies(exe: &Path) {
    let mut dests = Vec::new();
    dests.push(user_dir().join("Desktop").join("desktop-bar.exe"));
    if let Ok(current) = std::env::current_exe() {
        if let Some(dir) = current.parent() {
            dests.push(dir.join("desktop-bar.exe"));
        }
    }
    for dest in dests {
        if dest != exe && dest.exists() {
            let _ = fs::copy(exe, &dest);
        }
    }
}

fn mark_update_ready() {
    let root = app_root();
    let watch = data_dir(&root).join("update_watch");
    if watch.exists() {
        let _ = fs::write(data_dir(&root).join("update_ready"), APP_VERSION.as_bytes());
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let path = app_root().join("data").join("crash.log");
        let _ = fs::write(path, format!("{}", info));
    }));
    unsafe {
        enable_dpi_awareness();
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mutex = CreateMutexW(null(), 1, wide("Local\\DesktopBarNative").as_ptr());
        INSTANCE_MUTEX = mutex;
        if mutex.is_null() || GetLastError() == 183 {
            let hwnd = FindWindowW(wide(CLASS).as_ptr(), wide("桌面条").as_ptr());
            if !hwnd.is_null() {
                ShowWindow(hwnd, SW_SHOW);
                SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            }
            return;
        }
        let root = app_root();
        let state = read_json(&root.join("data").join("window.json"), json::obj(vec![]));
        let mut boxed = Box::new(App {
            hwnd: null_mut(),
            edit_todo: null_mut(),
            edit_watch: null_mut(),
            edit_remind: null_mut(),
            edit_rest: null_mut(),
            edit_lan: null_mut(),
            edit_share: null_mut(),
            edit_share_peers: Vec::new(),
            font: null_mut(),
            font_small: null_mut(),
            font_bold: null_mut(),
            root,
            todos: vec![],
            watched: vec![],
            notes: HashMap::new(),
            cal: CalendarData::load(Path::new(".")),
            theme: default_theme(),
            alpha: 0.75,
            rest_minutes: 10,
            autostart: true,
            collapsed: true,
            tab: Tab::Todo,
            full_w: 460,
            full_h: 840,
            selected: today(),
            range_from: today(),
            range_to: today(),
            range_pick: false,
            cal_year: today().y,
            cal_month: today().m,
            expanded: HashSet::new(),
            hits: vec![],
            scroll: 0,
            content_h: 0,
            drag: false,
            drag_moved: false,
            drag_dx: 0,
            drag_dy: 0,
            press: POINT { x: 0, y: 0 },
            glowing: false,
            glow_step: 0,
            rest_due: now_secs() + 600,
            alpha_drag: false,
            slider: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            ui_ready: false,
            tray_added: false,
            watch_seen: HashMap::new(),
            share_due: 0,
            share_seen: 0,
            share_text: String::new(),
            share_updated: String::new(),
            share_notes: Vec::new(),
            share_linked: HashSet::new(),
            lan: None,
            lan_name: String::new(),
            lan_peers: Vec::new(),
            lan_selected: String::new(),
            lan_status: String::new(),
            lan_generation: 0,
            update_fetching: false,
            update_next: 0,
            update_fails: 0,
            update_hold: 0,
            update_staged: None,
        });
        load_all(&mut boxed);
        remember_watches(&mut boxed);
        boxed.rest_due = now_secs() + boxed.rest_minutes as u64 * 60;
        APP = Box::into_raw(boxed);

        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let mut wc: WNDCLASSW = zeroed();
        wc.style = CS_DBLCLKS | CS_HREDRAW | CS_VREDRAW;
        wc.lpfnWndProc = Some(wnd_proc);
        wc.hInstance = instance;
        wc.hIcon = app_icon();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);

        let app = app();
        let x = state.get("x").and_then(Json::as_i64).unwrap_or(1436) as i32;
        let y = state.get("y").and_then(Json::as_i64).unwrap_or(36) as i32;
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class.as_ptr(),
            wide("桌面条").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x,
            y,
            app.full_w,
            app.full_h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        app.hwnd = hwnd;
        let icon = app_icon() as isize;
        SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon);
        let scale = dpi_scale(hwnd);
        app.font = make_font((15.0 * scale) as i32, false);
        app.font_small = make_font((12.0 * scale) as i32, false);
        app.font_bold = make_font((16.0 * scale) as i32, true);
        let edit_style = WS_POPUP | ES_AUTOHSCROLL as u32;
        let edit_ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        app.edit_todo = CreateWindowExW(edit_ex, wide("EDIT").as_ptr(), wide("").as_ptr(), edit_style, 0, 0, 10, 10, hwnd, null_mut(), instance, null());
        app.edit_watch = CreateWindowExW(edit_ex, wide("EDIT").as_ptr(), wide("").as_ptr(), edit_style, 0, 0, 10, 10, hwnd, null_mut(), instance, null());
        app.edit_remind = CreateWindowExW(edit_ex, wide("EDIT").as_ptr(), wide("").as_ptr(), edit_style, 0, 0, 10, 10, hwnd, null_mut(), instance, null());
        app.edit_rest = CreateWindowExW(edit_ex, wide("EDIT").as_ptr(), wide("1").as_ptr(), edit_style | ES_NUMBER as u32 | ES_CENTER as u32, 0, 0, 10, 10, hwnd, null_mut(), instance, null());
        app.edit_lan = CreateWindowExW(edit_ex, wide("EDIT").as_ptr(), wide("").as_ptr(), edit_style, 0, 0, 10, 10, hwnd, null_mut(), instance, null());
        let share_style = WS_POPUP | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_WANTRETURN as u32 | WS_VSCROLL;
        app.edit_share = CreateWindowExW(edit_ex, wide("EDIT").as_ptr(), wide("").as_ptr(), share_style, 0, 0, 10, 10, hwnd, null_mut(), instance, null());
        SendMessageW(app.edit_share, 0x00C5, SHARE_TEXT_LIMIT, 0);
        set_edit(app.edit_share, &app.share_text.replace('\n', "\r\n"));
        for edit in [app.edit_todo, app.edit_watch, app.edit_remind, app.edit_rest, app.edit_lan, app.edit_share] {
            SendMessageW(edit, WM_SETFONT, app.font as usize, 1);
            subclass_edit(edit);
        }
        let peer_style = WS_POPUP | ES_MULTILINE as u32 | ES_AUTOVSCROLL as u32 | ES_READONLY as u32 | WS_VSCROLL;
        for _ in 0..8 {
            let edit = CreateWindowExW(edit_ex, wide("EDIT").as_ptr(), wide("").as_ptr(), peer_style, 0, 0, 10, 10, hwnd, null_mut(), instance, null());
            SendMessageW(edit, 0x00CF, 1, 0);
            SendMessageW(edit, WM_SETFONT, app.font_small as usize, 1);
            subclass_edit(edit);
            app.edit_share_peers.push(edit);
        }
        sync_rest_edit(app);
        apply_collapse(app);
        add_tray(app);
        app.ui_ready = true;
        if app.autostart {
            if !write_autostart(true) {
                app.autostart = false;
            }
        } else {
            let _ = write_autostart(false);
            app.autostart = false;
        }
        save_state(app);
        start_holiday_fetch(app);
        start_lan(app);
        write_status(app, "started");
        InvalidateRect(hwnd, null(), 1);
        SetTimer(hwnd, TIMER_REST, 1000, None);
        SetTimer(hwnd, TIMER_CMD, 500, None);
        SetTimer(hwnd, TIMER_TICK, 15000, None);
        SetTimer(hwnd, TIMER_LAN, 1000, None);
        SetTimer(hwnd, TIMER_SHARE, 60000, None);
        app.share_due = 0;
        arm_idle(app);
        UpdateWindow(hwnd);
        mark_update_ready();

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
